"""KDE on Wayland: words in the field, the strip, the setting, the shortcut."""
from desk import *

install()
s = spee()
time.sleep(4)
check('the KDE setting is on', 'InputMethod' in setting(), setting())
check('KDE started the helper', 'input method Ok' in log())
for n, c, w in (('firefox', FIREFOX + [URL], 6), ('chromium', CHROMIUM + [URL], 5)):
    value[0] = ''
    b = run(c, n); time.sleep(w)
    dictate(n)
    check(n, whole(value[0]), repr(value[0]))
    if n == 'chromium':
        before = value[0]
        keys(META, Z); time.sleep(0.4); say(); time.sleep(4); keys(45); time.sleep(0.8); shot('typing')
        keys(META, LEFTSHIFT, Z); subprocess.run(['pkill', 'paplay']); time.sleep(0.6)
        print('     typing while dictating gives', repr(value[0][len(before):]))
    end(b)
for n, c, w in (('kate', ['kate', '-n', '/tmp/k.txt'], 4), ('konsole', ['konsole', '-e', 'bash', '-c', 'cat > /tmp/c.txt'], 3)):
    p = run(c, n); time.sleep(w)
    dictate(n)
    keys(LEFTCTRL, S) if n == 'kate' else keys(ENTER)
    time.sleep(0.8)
    f = '/tmp/k.txt' if n == 'kate' else '/tmp/c.txt'
    got = open(f).read() if os.path.exists(f) else 'NOTHING'
    check(n, whole(got), repr(got))
    end(p)
s.terminate(); s.wait(5)
time.sleep(0.5)
check('the KDE setting is back', setting() == '', setting())
print('\n'.join('     ' + l for l in log().splitlines() if any(w in l for w in ('kde', 'shortcuts', 'strip', 'after', 'pasted'))))
sys.exit(bad > 0)
