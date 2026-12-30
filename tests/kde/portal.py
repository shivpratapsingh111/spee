"""KDE: the desktop's shortcut service ends and comes back, as in an update of the system."""
from desk import *

install()
s = spee(); time.sleep(3.5)
k = run(['konsole', '-e', 'bash', '-c', 'cat > /tmp/c.txt'], 'konsole'); time.sleep(3)
subprocess.run(['pkill', '-x', 'xdg-desktop-por']); time.sleep(1)
run(['/usr/libexec/xdg-desktop-portal', '-r'], 'portal'); time.sleep(6)
dictate(); keys(ENTER); time.sleep(0.5)
got = open('/tmp/c.txt').read()
check('the shortcut works again after the portal restarted', whole(got), repr(got))
s.terminate(); s.wait(5)
print('\n'.join('     ' + l for l in log().splitlines() if 'shortcut' in l or 'portal' in l))
sys.exit(bad > 0)
