"""KDE, the hard cases: no field, X11 apps, password fields, switching windows, a crash."""
from desk import *

install()
# A stand-in for KDE not noticing: the first two changes are written without telling it.
os.makedirs('/tmp/bin'); open('/tmp/bin/kwriteconfig6', 'w').write('''#!/bin/bash
echo x >> /tmp/n; [ $(wc -l < /tmp/n) -le 2 ] && set -- "${@/--notify/--}" && a=() && for i in "$@"; do [ "$i" = -- ] || a+=("$i"); done && exec /usr/bin/kwriteconfig6 "${a[@]}"
exec /usr/bin/kwriteconfig6 "$@"
''')
os.chmod('/tmp/bin/kwriteconfig6', 0o755)
s = spee(); time.sleep(3.5)
clip = lambda: subprocess.run(['timeout', '3', 'python3', '-c', '''
import gi; gi.require_version("Gtk","3.0"); gi.require_version("Gdk","3.0")
from gi.repository import Gtk,Gdk; print(Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_text() or "")'''], env={**os.environ, 'GDK_BACKEND': 'x11'}, capture_output=True, text=True).stdout

dictate('no-field'); shot('no-field-after')
check('no field: on the clipboard', whole(clip()), repr(clip()))

x = run(['xterm', '-e', 'bash', '-c', 'cat > /tmp/x.txt'], 'xterm'); time.sleep(2)
dictate('xterm'); keys(ENTER); time.sleep(0.5)
got = open('/tmp/x.txt').read()
check('X11 terminal: pasted', whole(got), repr(got))
end(x)

b = run(CHROMIUM + [URL + 'secret'], 'chromium'); time.sleep(4.5)
value[0] = ''
keys(META, Z); time.sleep(0.5); p = say(); time.sleep(2.5); shot('password'); p.kill(); time.sleep(0.5)
check('password field: nothing typed', value[0] == '', repr(value[0]))
end(b); time.sleep(0.5)

k1 = run(['konsole', '--separate', '-e', 'bash', '-c', 'cat > /tmp/a.txt'], 'konsole'); time.sleep(2)
keys(META, Z); time.sleep(0.5); p = say(); time.sleep(4)
k2 = run(['konsole', '--separate', '-e', 'bash', '-c', 'cat > /tmp/b.txt'], 'konsole'); time.sleep(3); shot('switched')
p.wait(); keys(META, Z); time.sleep(1.5); keys(ENTER); time.sleep(0.5)
a, b = open('/tmp/a.txt').read(), open('/tmp/b.txt').read()
check('switching windows: all in the new one', whole(b) and a == '', repr((a, b)))

os.kill(worker(s), signal.SIGKILL); time.sleep(0.3)
keys(45); keys(ENTER); time.sleep(0.5)
check('keyboard works after a crash', open('/tmp/b.txt').read().endswith('x\n'))
time.sleep(3)
dictate(); keys(ENTER); time.sleep(0.5)
got = open('/tmp/b.txt').read()
check('works again by itself after a crash', got.count('fellow') == 2, repr(got[-60:]))
# KDE missing the setting looks like this: the helper is gone and nobody starts it.
subprocess.run(['pkill', '-f', 'input-method']); subprocess.run(['kwriteconfig6', '--file', 'kwinrc', '--group', 'Wayland', '--key', 'InputMethod', '--delete', '', '--notify'])
time.sleep(0.3); s.terminate(); s.wait(5)
subprocess.run(['kwriteconfig6', '--file', 'kwinrc', '--group', 'Wayland', '--key', 'InputMethod', os.path.expanduser('~/.local/share/applications/org.spee.InputMethod.desktop')])
s = run(['/s/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS='/s/models', PATH='/tmp/bin:' + os.environ['PATH'])
time.sleep(6)
check('KDE missed the setting: asked again', 'asking again' in log() and log().rfind('connected') > log().rfind('asking again'))
s.terminate(); s.wait(5); time.sleep(0.4)
check('the KDE setting is back', setting() == '', setting())
sys.exit(bad > 0)
