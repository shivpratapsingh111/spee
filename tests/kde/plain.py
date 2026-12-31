"""A plain X11 desktop without portal and without IBus: key grab, caption, pasting."""
import os, subprocess, sys, time

bad = 0


def x(*a): subprocess.run(['xdotool', *a], check=True)


def shot(n): subprocess.run(['import', '-window', 'root', f'/out/{n}.png'])


def run(cmd, log, **env):
    f = open(f'/out/{log}.log', 'a')
    return subprocess.Popen(cmd, stdout=f, stderr=f, env={**os.environ, **env})


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


def whole(s): return s.strip().startswith('And so my fellow Americans') and s.strip().endswith('for your country.') and s.count('fellow') == 1


def done(n):
    """Waits until the n-th text has arrived."""
    t = time.time()
    while read('/out/spee.log').count('after finishing') < n and time.time() - t < 8 * float(os.environ.get('SPEE_PACE', 1)): time.sleep(0.05)
    time.sleep(0.4)


def say(): return subprocess.Popen(['paplay', '-d', 'voice', '/f/jfk.wav'])


def read(f): return open(f).read() if os.path.exists(f) else 'NOTHING'


if __name__ == '__main__':
    s = run(['/s/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS='/s/models')
    time.sleep(3)
    shot('welcome')
    xt = run(['xterm', '-e', 'bash', '-c', 'cat > /tmp/x.txt'], 'xterm'); time.sleep(1.5)
    x('key', 'super+z'); time.sleep(0.4); p = say(); time.sleep(5); shot('xterm'); p.wait(); x('key', 'super+z'); done(1)
    x('key', 'Return'); time.sleep(0.5)
    check('tap: xterm', whole(read('/tmp/x.txt')), repr(read('/tmp/x.txt')))
    xt.terminate(); time.sleep(0.5)
    open('/tmp/m.txt', 'w').close()
    m = run(['mousepad', '/tmp/m.txt'], 'mousepad'); time.sleep(2.5)
    x('keydown', 'super', 'keydown', 'z'); time.sleep(0.4); p = say(); time.sleep(5); shot('mousepad'); p.wait(); x('keyup', 'z', 'keyup', 'super'); done(2)
    x('key', 'ctrl+s'); time.sleep(0.8)
    check('hold: mousepad', whole(read('/tmp/m.txt')), repr(read('/tmp/m.txt')))
    x('key', 'super+z'); time.sleep(0.4); p = say(); time.sleep(4); x('key', 'super+shift+z'); time.sleep(0.8); p.kill()
    x('key', 'ctrl+s'); time.sleep(0.8)
    check('cancel inserts nothing', read('/tmp/m.txt').count('fellow') == 1)
    # Cancel while the engine is still busy with the end, then start again at once.
    # On a fast one the first text is already on its way and arrives too.
    x('key', 'super+z'); time.sleep(0.4); p = say(); p.wait(); n = read('/out/spee.log').count('after finishing')
    x('key', 'super+z', 'super+shift+z'); time.sleep(0.1); x('key', 'super+z'); time.sleep(1.5)
    p = say(); p.wait(); x('key', 'super+z'); time.sleep(3.5); x('key', 'ctrl+s'); time.sleep(0.8)
    got = read('/tmp/m.txt')
    check('cancel, then a new one at once: nothing lost', got.count('fellow') >= 2 and got.strip().endswith('for your country.') and got.count('And so') == got.count('for your country'), (got.count('fellow'), got[-60:]))
    m.terminate()
    s.terminate(); s.wait(5)
    check('stops when asked', s.returncode == 0, s.returncode)
    print('\n'.join('     ' + l for l in read('/out/spee.log').splitlines() if any(w in l for w in ('shortcut', 'input method', 'after', 'pasted'))))
    sys.exit(bad > 0)
