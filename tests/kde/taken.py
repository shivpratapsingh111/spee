"""KDE, when another program is the input method: the permission to press keys, asked once."""
from desk import *

install()
other = '/usr/share/applications/other.desktop'
subprocess.run(['kwriteconfig6', '--file', 'kwinrc', '--group', 'Wayland', '--key', 'InputMethod', other])
s = spee(); time.sleep(3.5)
value[0] = ''
b = run(CHROMIUM + [URL], 'chromium'); time.sleep(5)
dictate('taken'); time.sleep(1); shot('ask')
check('first time: nothing lost', 'pasted false' in log())
if len(sys.argv) > 1: time.sleep(1)
keys(ENTER); time.sleep(1.5); shot('answered')
check('permission saved', os.path.exists(os.path.expanduser('~/.local/state/spee/paste-permission')))
dictate(); time.sleep(0.5); shot('pasted')
check('then: pasted silently', whole(value[0]), repr(value[0]))
s.terminate(); s.wait(5); time.sleep(0.4)
check('the other program keeps its setting', setting() == other, setting())
print('\n'.join('     ' + l for l in log().splitlines() if any(w in l for w in ('kde', 'permission', 'after', 'pasted'))))
sys.exit(bad > 0)
