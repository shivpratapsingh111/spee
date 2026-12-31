"""KDE: another shortcut, chosen in Spee's window."""
from desk import *

FILE = os.path.expanduser('~/.local/state/spee/shortcut')
saved = lambda: open(FILE).read().strip() if os.path.exists(FILE) else ''
heard = lambda: log().count('first sound')
x = lambda *k: (subprocess.run(['xdotool', 'key', *k]), time.sleep(0.4))
KEY_X, SHIFT = 45, 42


def works(name, k):
    n = heard(); keys(META, k); time.sleep(1.2); keys(META, SHIFT, k); time.sleep(0.8)
    check(name, heard() == n + 1, (n, heard()))


install()
s = spee(); time.sleep(3.5)
works('the usual keys', Z)
run(['/s/target/release/spee'], 'second').wait(); time.sleep(1.2)
x('Tab', 'Tab', 'Return'); shot('listening')
keys(META, KEY_X); time.sleep(2); shot('chosen')
check('other keys are kept', saved() == '64 120', saved())
keys(1); time.sleep(0.5)
works('the new keys start a dictation', KEY_X)
n = heard(); keys(META, Z); time.sleep(1)
check('the old ones do not', heard() == n)
s.terminate(); s.wait(5); s = spee(); time.sleep(3.5)
works('after a new start', KEY_X)
s.terminate(); s.wait(5)
print('\n'.join('     ' + l for l in log().splitlines() if 'shortcut' in l or 'keys ' in l))
sys.exit(bad > 0)
