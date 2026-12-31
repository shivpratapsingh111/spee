"""Suspend and screen lock in the middle of a dictation. The system's side is played by the test."""
import sys, threading
from desk import *

bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


XML = '''<node><interface name="org.freedesktop.login1.Manager"><method name="Inhibit"><arg type="s" direction="in"/><arg type="s" direction="in"/>
<arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="h" direction="out"/></method></interface></node>'''
ends = []


def inhibit(c, sender, path, iface, method, args, call):
    r, w = os.pipe()
    ends.append(r)
    fds = Gio.UnixFDList.new()
    fds.append(w)
    os.close(w)
    call.return_value_with_unix_fd_list(GLib.Variant('(h)', (0,)), fds)


def released():
    """Whether Spee has let go of its request to delay suspend."""
    import select
    return bool(select.select([ends[-1]], [], [], 0)[0])


with Desk() as d:
    d.mic()
    flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
    sysbus = Gio.DBusConnection.new_for_address_sync(d.env['DBUS_SYSTEM_BUS_ADDRESS'], flags, None, None)
    sysbus.register_object('/org/freedesktop/login1', Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], inhibit, None, None)
    Gio.bus_own_name_on_connection(sysbus, 'org.freedesktop.login1', 0, None, None)
    loop = GLib.MainLoop()
    threading.Thread(target=loop.run, daemon=True).start()
    sleep = lambda on: sysbus.emit_signal(None, '/org/freedesktop/login1', 'org.freedesktop.login1.Manager', 'PrepareForSleep', GLib.Variant('(b)', (on,)))
    lock = lambda on: d.bus.emit_signal(None, '/org/gnome/ScreenSaver', 'org.gnome.ScreenSaver', 'ActiveChanged', GLib.Variant('(b)', (on,)))
    clip = lambda: subprocess.run(['env', 'GDK_BACKEND=x11', 'python3', ROOT + '/tests/gnome/owner.py', 'print', 'text'], env=d.env, capture_output=True, text=True, timeout=8).stdout.strip()
    s = d.run([ROOT + '/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
    time.sleep(3)
    d.allow()
    time.sleep(0.5)

    d.keys(SUPER, Z)
    time.sleep(0.5)
    d.say('jfk.wav')
    time.sleep(4)
    lock(True)
    time.sleep(12)
    d.shot('locked')
    lock(False)
    time.sleep(0.5)
    d.shot('back')
    log = open(RUN + '/spee.log').read()
    check('lock: finished, on the clipboard', 'away: true' in log and clip().strip("'").startswith('And so my fellow'), repr(clip()))
    d.hush()

    open(RUN + '/note.txt', 'w').close()
    d.run(['gnome-text-editor', '-s', RUN + '/note.txt'], 'editor')
    time.sleep(2.5)
    d.keys(SUPER, Z)
    time.sleep(0.5)
    d.say('jfk.wav')
    time.sleep(4)
    check('suspend waits during a dictation', len(ends) == 2 and not released(), len(ends))
    t = time.time()
    sleep(True)
    while not released() and time.time() - t < 5:
        time.sleep(0.01)
    check('suspend: finished quickly', released(), f'{(time.time() - t) * 1e3:.0f} ms')
    d.hush()
    sleep(False)
    time.sleep(0.5)
    d.keys(LEFTCTRL, S)
    time.sleep(0.8)
    got = open(RUN + '/note.txt').read()
    check('suspend: text inserted', got.startswith('And so my fellow'), repr(got))
sys.exit(bad > 0)
