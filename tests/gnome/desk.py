"""A hidden GNOME session with its own home, session bus and PulseAudio microphone.
It never touches the desktop, the settings or the microphone of whoever runs it.
Everything it starts is stopped again, by process id."""
import json, os, shutil, signal, subprocess, sys, time
import gi
from gi.repository import Gio, GLib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# Every test process gets its own session, so tests can run side by side.
RUN = ROOT + '/tests/run/' + os.environ.get('SPEE_RUN', 'one')
PULSE = 'spee-pulse-' + os.environ.get('SPEE_RUN', 'one')
LEFTCTRL, LEFTSHIFT, LEFTALT, SUPER, Z, TAB, ENTER, S = 29, 42, 56, 125, 44, 15, 28, 31

START = '''
gsettings set org.gnome.shell welcome-dialog-last-shown-version 99
gsettings set org.gnome.desktop.interface enable-animations false
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.desktop.notifications show-banners false
env > "$XDG_RUNTIME_DIR/env"
exec gnome-shell --headless --virtual-monitor 1280x800 --wayland-display wl-spee
'''


def worker(p):
    """Spee's first process only looks after the second one, which does the work."""
    return int(subprocess.run(['pgrep', '-P', str(p.pid)], capture_output=True, text=True).stdout.split()[0])


class Desk:
    def hush(self):
        subprocess.run(['docker', 'exec', PULSE, 'pkill', 'paplay'], capture_output=True)

    def __init__(self, keep_home=False):
        self.procs = []
        if not keep_home:
            shutil.rmtree(RUN, ignore_errors=True)
        home, run = RUN + '/home', RUN + '/rt'
        shutil.rmtree(run, ignore_errors=True)
        apps = home + '/.local/share/applications'
        os.makedirs(apps, exist_ok=True)
        os.makedirs(run, 0o700)
        os.makedirs(RUN + '/pulse', exist_ok=True)
        with open(apps + '/org.spee.Spee.desktop', 'w') as f:
            f.write(f'[Desktop Entry]\nType=Application\nName=Spee\nExec={ROOT}/target/release/spee\nIcon=org.spee.Spee\n')
        subprocess.run([ROOT + '/tools/icons.sh', home + '/.local/share/icons'], check=True)
        self.env = dict(PATH='/usr/bin:/bin', LANG='en_US.UTF-8', LC_ALL='en_US.UTF-8', HOME=home, XDG_RUNTIME_DIR=run, XDG_SESSION_TYPE='wayland',
                        XDG_CURRENT_DESKTOP='GNOME', DBUS_SYSTEM_BUS_ADDRESS=f'unix:path={run}/sysbus')
        self.run(['dbus-daemon', '--session', '--nofork', f'--address=unix:path={run}/sysbus'], 'sysbus')
        self.shell = self.run(['dbus-run-session', '--', 'bash', '-c', START], 'shell')
        wait(lambda: os.path.exists(run + '/wl-spee') and os.path.exists(run + '/env'), 20, 'GNOME')
        e = dict(l.split('=', 1) for l in open(run + '/env').read().splitlines() if '=' in l)
        self.env.update(DBUS_SESSION_BUS_ADDRESS=e['DBUS_SESSION_BUS_ADDRESS'], WAYLAND_DISPLAY='wl-spee', GTK_USE_PORTAL='0',
                        PULSE_SERVER=f'unix:{RUN}/pulse/s')
        shown = [l for l in open(RUN + '/shell.log') if 'X11 display' in l]
        auth = [f for f in os.listdir(run) if f.startswith('.mutter-Xwaylandauth')]
        if shown and auth:
            self.env.update(DISPLAY=shown[0].split('X11 display ')[1].split()[0].rstrip(','), XAUTHORITY=run + '/' + auth[0])
        flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
        self.bus = Gio.DBusConnection.new_for_address_sync(e['DBUS_SESSION_BUS_ADDRESS'], flags, None, None)
        # The screenshot service answers only to known names.
        self.media = Gio.bus_own_name_on_connection(self.bus, 'org.gnome.SettingsDaemon.MediaKeys', 0, None, None)
        wait(lambda: self.has('org.gnome.Shell.Screenshot'), 20, 'GNOME Shell')
        r = 'org.gnome.Mutter.RemoteDesktop'
        self.rd = self.call(r, '/org/gnome/Mutter/RemoteDesktop', r, 'CreateSession')[0]
        self.call(r, self.rd, r + '.Session', 'Start')
        wait(lambda: os.path.isdir(home + '/.config/ibus/bus') and os.listdir(home + '/.config/ibus/bus'), 10, 'IBus')
        time.sleep(1)
        self.overview(False)
        # The virtual mouse and keyboard swallow their first use.
        self.click(640, 400)
        self.keys(LEFTSHIFT)

    def run(self, cmd, log, **extra):
        out = open(f'{RUN}/{log}.log', 'a')
        p = subprocess.Popen(cmd, env={**self.env, **extra}, stdout=out, stderr=out, start_new_session=True, cwd=RUN)
        self.procs.append(p)
        return p

    def end(self, p):
        try:
            os.killpg(p.pid, signal.SIGTERM)
            p.wait(5)
        except (ProcessLookupError, subprocess.TimeoutExpired):
            pass

    def close(self):
        for p in reversed(self.procs):
            self.end(p)
        subprocess.run(['docker', 'rm', '-f', PULSE], capture_output=True)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def call(self, n, p, i, m, a=None):
        return self.bus.call_sync(n, p, i, m, a, None, 0, 8000, None).unpack()

    def has(self, n):
        return self.call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'NameHasOwner', GLib.Variant('(s)', (n,)))[0]

    def input(self, m, a):
        self.call('org.gnome.Mutter.RemoteDesktop', self.rd, 'org.gnome.Mutter.RemoteDesktop.Session', m, a)

    def key(self, code, down):
        self.input('NotifyKeyboardKeycode', GLib.Variant('(ub)', (code, down)))

    def keys(self, *codes, hold=0.06):
        for c in codes:
            self.key(c, True)
        time.sleep(hold)
        for c in reversed(codes):
            self.key(c, False)

    def move(self, dx, dy):
        self.input('NotifyPointerMotionRelative', GLib.Variant('(dd)', (dx, dy)))

    def click(self, x, y):
        self.move(-5000, 5000)
        self.move(x, y - 799)
        time.sleep(0.3)
        for d in (True, False):
            self.input('NotifyPointerButton', GLib.Variant('(ib)', (272, d)))
            time.sleep(0.1)

    def allow(self):
        """Accepts the shortcut. A slow start can open the overview over the dialog, so it tries again."""
        for _ in range(8):
            self.overview(False)
            self.click(843, 308)
            time.sleep(1)
            if 'shortcuts:' in open(RUN + '/spee.log').read():
                return
        raise SystemExit('timed out waiting for the shortcut')

    def overview(self, on):
        self.call('org.gnome.Shell', '/org/gnome/Shell', 'org.freedesktop.DBus.Properties', 'Set',
                  GLib.Variant('(ssv)', ('org.gnome.Shell', 'OverviewActive', GLib.Variant('b', on))))

    def shot(self, name):
        p = f'{RUN}/{name}.png'
        self.call('org.gnome.Shell.Screenshot', '/org/gnome/Shell/Screenshot', 'org.gnome.Shell.Screenshot', 'Screenshot',
                  GLib.Variant('(bbs)', (False, False, p)))
        return p

    # The microphone: a silent virtual sink whose monitor is the default source.
    def mic(self):
        subprocess.run(['docker', 'rm', '-f', PULSE], capture_output=True)
        if subprocess.run(['docker', 'image', 'inspect', 'spee-pulse'], capture_output=True).returncode:
            subprocess.run(['docker', 'build', '-q', '-t', 'spee-pulse', ROOT + '/tests/gnome'], check=True)
        subprocess.run(['docker', 'run', '-d', '--rm', '--name', PULSE, '-v', RUN + '/pulse:/p', '-v', ROOT + '/tests/fixtures:/f:ro',
                        'spee-pulse', 'pulseaudio', '-n', '--exit-idle-time=-1', '--disable-shm=1',
                        '-L', 'module-native-protocol-unix auth-anonymous=1 socket=/p/s',
                        '-L', 'module-null-sink sink_name=voice rate=48000'], check=True, capture_output=True)
        wait(lambda: self.pactl('set-default-source', 'voice.monitor').returncode == 0, 10, 'PulseAudio')
        # An idle virtual sink wakes up only every two seconds, unlike a microphone. A second listener keeps it awake.
        subprocess.run(['docker', 'exec', '-d', '-e', 'PULSE_SERVER=unix:/p/s', PULSE, 'sh', '-c',
                        'parec -d voice.monitor --latency-msec=20 > /dev/null'], check=True)

    def pactl(self, *a):
        return subprocess.run(['docker', 'exec', '-e', 'PULSE_SERVER=unix:/p/s', PULSE, 'pactl', *a], capture_output=True, text=True)

    def say(self, f):
        """Speaks a recording into the microphone, without waiting for it to end."""
        return subprocess.Popen(['docker', 'exec', '-e', 'PULSE_SERVER=unix:/p/s', PULSE, 'paplay', '-d', 'voice', '/f/' + f])


def wait(f, s, what):
    end = time.time() + s * float(os.environ.get('SPEE_PACE', 1))
    while time.time() < end:
        try:
            if f():
                return
        except GLib.Error:
            pass
        time.sleep(0.1)
    raise SystemExit(f'timed out waiting for {what}')
