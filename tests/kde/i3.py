"""i3, where Super+Z already belongs to another program: Spee says so, and the user picks other keys in its window."""
import os, subprocess, sys, time
from plain import x, shot, run, check, whole, read, say

HOME = os.path.expanduser('~/.local/state/spee/shortcut')


def click(px, py): x('mousemove', str(px), str(py)); time.sleep(0.2); x('click', '1'); time.sleep(0.4)


def start():
    s = run(['/s/target/release/spee'], 'spee', SPEE_DEBUG='1', SPEE_MODELS='/s/models')
    time.sleep(4)
    return s


def dictate(name, *go):
    """Into a terminal, started and ended with these keys."""
    f = '/tmp/x.txt'
    open(f, 'w').close()
    t = run(['xterm', '-e', 'bash', '-c', f'cat > {f}'], 'xterm'); time.sleep(1.5)
    x(*go); time.sleep(0.4); say().wait(); x(*go); time.sleep(2); x('key', 'Return'); time.sleep(0.4)
    check(name, whole(read(f)), repr(read(f)))
    t.terminate(); time.sleep(0.5)


if __name__ == '__main__':
    open('/tmp/i3', 'w').write('font pango:monospace 8\nbindsym Mod4+z exec touch /tmp/theirs\nbindsym Mod4+Shift+x exec true\n')
    wm = run(['i3', '-c', '/tmp/i3'], 'wm'); time.sleep(1.5)
    s = start()
    shot('1-taken')
    x('key', 'super+z'); time.sleep(0.6)
    check('the other program keeps its keys', os.path.exists('/tmp/theirs'))
    x('key', 'Tab', 'Return'); time.sleep(0.4); shot('2-listening')
    os.remove('/tmp/theirs')
    x('key', 'super+z'); time.sleep(0.5); shot('3-still-taken')
    check('keys pressed for Spee do not reach the other program', not os.path.exists('/tmp/theirs'))
    x('key', 'a'); time.sleep(0.4); shot('4-plain')
    check('neither is accepted', not os.path.exists(HOME))
    x('key', 'super+x'); time.sleep(0.5); shot('5-chosen')
    check('Super+X is accepted', read(HOME) == '64 120\n', read(HOME))
    x('key', 'Escape'); time.sleep(0.5)
    dictate('dictation with the new keys', 'key', 'super+x')
    s.terminate(); s.wait(5)
    s = start()
    shot('6-again')
    dictate('and after a new start', 'key', 'super+x')
    # Without the shortcut first, then with it: the old keys are free again, F9 works alone.
    run(['/s/target/release/spee'], 'second').wait(); time.sleep(1.2)
    x('key', 'Tab', 'Tab', 'Tab', 'Return'); time.sleep(0.4); shot('7-row')
    x('key', 'F9'); time.sleep(0.5); shot('8-f9'); x('key', 'Escape'); time.sleep(0.4)
    check('F9 is accepted', read(HOME) == '0 65478\n', read(HOME))
    n = read('/out/spee.log').count('first sound'); x('key', 'super+x'); time.sleep(1)
    check('the old keys are free again', read('/out/spee.log').count('first sound') == n)
    dictate('dictation with F9', 'key', 'F9')
    s.terminate(); s.wait(5)
    import plain
    sys.exit(plain.bad > 0)
