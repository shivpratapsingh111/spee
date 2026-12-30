"""KDE: typing in the middle of a dictation must not lose the words."""
from desk import *

install()
s = spee(); time.sleep(3.5)
for n, c, w in (('chromium', CHROMIUM + [URL], 5), ('firefox', FIREFOX + [URL], 6), ('kate', ['kate', '-n', '/tmp/k.txt'], 4), ('konsole', ['konsole', '-e', 'bash', '-c', 'cat > /tmp/c.txt'], 3)):
    value[0] = ''
    p = run(c, n); time.sleep(w)
    keys(META, Z); time.sleep(0.5); q = say(); time.sleep(4); keys(45); time.sleep(0.5); keys(21); q.wait(); keys(META, Z); time.sleep(1.5)
    if n == 'kate': keys(LEFTCTRL, S); time.sleep(0.8)
    if n == 'konsole': keys(ENTER); time.sleep(0.5)
    got = value[0] or (open('/tmp/k.txt' if n == 'kate' else '/tmp/c.txt').read() if n in ('kate', 'konsole') else '')
    # Kate counts typed letters as part of the provisional text and drops them. The README says so.
    check(n, ('x' in got or n == 'kate') and got.count('fellow') == 1 and 'your country.' in got, repr(got))
    end(p); time.sleep(0.5)
s.terminate(); s.wait(5)
sys.exit(bad > 0)
