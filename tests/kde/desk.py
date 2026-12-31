"""Drives the hidden KDE session: keys, mouse, screenshots, speech. Runs inside the container."""
import http.server, os, signal, struct, subprocess, sys, threading, time, zlib
from gi.repository import Gio, GLib

LEFTCTRL, LEFTSHIFT, LEFTALT, META, Z, TAB, ENTER, S = 29, 42, 56, 125, 44, 15, 28, 31
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
fake = subprocess.Popen(['/tmp/fake'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
assert fake.stdout.readline().strip() == 'ok'
bad = 0


def send(t):
    fake.stdin.write(t + '\n'); fake.stdin.flush(); fake.stdout.readline()


def key(c, down): send('k %d %d' % (c, down))


def keys(*codes, hold=0.06):
    for c in codes: key(c, 1)
    time.sleep(hold)
    for c in reversed(codes): key(c, 0)


def click(x, y):
    send('p %d %d' % (x, y)); time.sleep(0.2); send('b 1'); time.sleep(0.08); send('b 0')


def shot(name):
    r, w = os.pipe(); fds = Gio.UnixFDList.new(); i = fds.append(w); os.close(w); buf = []

    def read():
        while x := os.read(r, 1 << 20): buf.append(x)
    t = threading.Thread(target=read); t.start()
    v, _ = bus.call_with_unix_fd_list_sync('org.kde.KWin', '/org/kde/KWin/ScreenShot2', 'org.kde.KWin.ScreenShot2', 'CaptureWorkspace',
                                           GLib.Variant('(a{sv}h)', ({'include-cursor': GLib.Variant('b', False)}, i)), None, 0, 8000, fds, None)
    for f in fds.steal_fds(): os.close(f)
    t.join(4); m = v.unpack()[0]; d = b''.join(buf); W, H, st = m['width'], m['height'], m['stride']; o = bytearray()
    for y in range(H):
        l = d[y * st:y * st + W * 4]; row = bytearray(W * 3); row[0::3] = l[2::4]; row[1::3] = l[1::4]; row[2::3] = l[0::4]; o += b'\0' + row
    ch = lambda k, b: struct.pack('>I', len(b)) + k + b + struct.pack('>I', zlib.crc32(k + b))
    open(f'/out/{name}.png', 'wb').write(b'\x89PNG\r\n\x1a\n' + ch(b'IHDR', struct.pack('>IIBBBBB', W, H, 8, 2, 0, 0, 0)) + ch(b'IDAT', zlib.compress(bytes(o), 3)) + ch(b'IEND', b''))


def run(cmd, log, **env):
    f = open(f'/out/{log}.log', 'a')
    return subprocess.Popen(cmd, stdout=f, stderr=f, start_new_session=True, env={**os.environ, **env})


def end(p):
    try: os.killpg(p.pid, signal.SIGTERM); p.wait(4)
    except (ProcessLookupError, subprocess.TimeoutExpired): pass


def worker(p):
    """Spee's first process only looks after the second one, which does the work."""
    return int(subprocess.run(['pgrep', '-P', str(p.pid)], capture_output=True, text=True).stdout.split()[0])


def say(): return subprocess.Popen(['paplay', '-d', 'voice', '/f/jfk.wav'])


def dictate(shoot=None, stop=True):
    """The whole recording, finished with a second tap."""
    keys(META, Z); time.sleep(0.5); p = say(); time.sleep(5)
    if shoot: shot(shoot)
    p.wait()
    if stop: keys(META, Z); time.sleep(1.5)


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


def whole(s): return s.strip().startswith('And so my fellow Americans') and s.strip().endswith('for your country.') and s.count('fellow') == 1


value = ['']


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.send_header('Content-Type', 'text/html'); self.end_headers()
        kind = 'type=password' if 'secret' in self.path else ''
        body = f'<input id=t autofocus {kind}>' if kind else '<textarea id=t autofocus rows=8 cols=70></textarea>'
        self.wfile.write((body + '<script>t.oninput=()=>fetch("/",{method:"POST",body:t.value})</script>').encode())

    def do_POST(self):
        value[0] = self.rfile.read(int(self.headers['Content-Length'])).decode(); self.send_response(204); self.end_headers()

    def log_message(self, *_): pass


web = http.server.HTTPServer(('127.0.0.1', 0), Page)
threading.Thread(target=web.serve_forever, daemon=True).start()
URL = f'http://127.0.0.1:{web.server_port}/'
CHROMIUM = ['chromium', '--no-sandbox', '--user-data-dir=/tmp/chromium', '--password-store=basic', '--no-first-run', '--no-default-browser-check', '--ozone-platform=wayland']
os.makedirs('/tmp/ff', exist_ok=True)
open('/tmp/ff/user.js', 'w').write('user_pref("datareporting.policy.dataSubmissionEnabled", false);user_pref("browser.aboutwelcome.enabled", false);')
FIREFOX = ['firefox-esr', '--no-remote', '--profile', '/tmp/ff']


def install():
    """What the packages install, for this user."""
    d = os.path.expanduser('~/.local/share/applications'); os.makedirs(d, exist_ok=True)
    open(d + '/org.spee.Spee.desktop', 'w').write('[Desktop Entry]\nType=Application\nName=Spee\nExec=/s/target/release/spee\nIcon=org.spee.Spee\n')
    open(d + '/org.spee.InputMethod.desktop', 'w').write('[Desktop Entry]\nType=Application\nName=Spee\nExec=/s/target/release/spee --input-method\nX-KDE-Wayland-VirtualKeyboard=true\nNoDisplay=true\n')


def spee(): return run(['/s/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS='/s/models')


def log(): return open('/out/spee.log').read()


def setting(): return subprocess.run(['kreadconfig6', '--file', 'kwinrc', '--group', 'Wayland', '--key', 'InputMethod'], capture_output=True, text=True).stdout.strip()
