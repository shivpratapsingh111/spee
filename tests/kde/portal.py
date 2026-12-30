"""KDE: the desktop's shortcut service is replaced (front), all of it ends and is started on demand (activated), or a login
finds the shortcut already there (loginact). The shortcut must work each time."""
from desk import *
import glob
v = sys.argv[1]  # front, activated, both, login, loginact
KDE = glob.glob('/usr/lib/*/libexec/xdg-desktop-portal-kde')[0]; FRONT = ['/usr/libexec/xdg-desktop-portal', '-r']
pids = lambda full: [int(p) for p in os.listdir('/proc') if p.isdigit() and full in (open(f'/proc/{p}/cmdline').read().split('\0')[0] if os.path.exists(f'/proc/{p}/cmdline') else '')]
def kill(name):
    for p in pids(name):
        if open(f'/proc/{p}/cmdline').read().split('\0')[0].endswith(name): os.kill(p, 15)
def press(t):
    n = log().count('input method true after'); keys(META, Z); time.sleep(1); check(f'shortcut {v}: {t}', log().count('input method true after') > n)
    keys(META, LEFTSHIFT, Z); time.sleep(.6)
install()
s = spee(); time.sleep(3.5)
if v.startswith('login'):  # stop Spee, start the portals anew, start Spee
    s.terminate(); s.wait(5)
kill('xdg-desktop-portal')
if v != 'front': kill('xdg-desktop-portal-kde')
time.sleep(1)
if v in ('login', 'both'): run([KDE], 'kde2'); time.sleep(1.5)
if v != 'loginact': run(FRONT, 'portal2'); time.sleep(2)
if v.startswith('login'): s = spee()
time.sleep(9); press('after')
if not v.startswith('login'):
    s.terminate(); s.wait(5); time.sleep(.5); s = spee(); time.sleep(4); press('after Spee restarted')
k = run(['konsole', '-e', 'bash', '-c', 'cat > /tmp/c.txt'], 'konsole'); time.sleep(3)
dictate(); keys(ENTER); time.sleep(0.5)
check(f'shortcut {v}: dictation', whole(open('/tmp/c.txt').read()))
s.terminate(); s.wait(5)
sys.exit(bad > 0)
