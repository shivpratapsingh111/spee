"""Installing by script, updating itself, refusing wrong updates, going back, restarting after a crash. Plain X11."""
import functools, http.server, os, signal, subprocess, sys, threading, time

U, HOME = '/s/tests/run/update/', os.path.expanduser('~')
ROOT, bad, serving = HOME + '/.local/share/spee', 0, ['0.1.0']


class H(http.server.SimpleHTTPRequestHandler):
    def translate_path(self, p): return U + serving[0] + p
    def log_message(self, *_): pass


threading.Thread(target=http.server.ThreadingHTTPServer(('127.0.0.1', 8099), H).serve_forever, daemon=True).start()


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


def wait(f, s=12):
    t = time.time()
    while time.time() - t < s:
        if f(): return True
        time.sleep(0.1)
    return False


def pids(): return [int(p) for p in subprocess.run(['pgrep', '-x', 'spee'], capture_output=True, text=True).stdout.split()]
def current(): return os.path.basename(os.path.realpath(ROOT + '/current'))
def running(): return {os.path.realpath(f'/proc/{p}/exe').split('/')[-2] for p in pids()}
def start(): return subprocess.Popen([ROOT + '/current/spee', '--background'], stderr=open('/out/spee.log', 'a'), env={**os.environ, 'SPEE_DEBUG': '1'})
def log(): return open('/out/spee.log').read()


def dictate():
    open('/tmp/x.txt', 'w').close()
    x = subprocess.Popen(['xterm', '-e', 'bash', '-c', 'cat > /tmp/x.txt']); time.sleep(1.5)
    key = lambda k: subprocess.run(['xdotool', 'key', k])
    key('super+z'); time.sleep(0.4); subprocess.run(['paplay', '-d', 'voice', '/f/jfk.wav']); key('super+z'); time.sleep(1.5); key('Return'); time.sleep(0.4)
    x.terminate()
    return open('/tmp/x.txt').read()


r = subprocess.run(['sh', '/s/install.sh'], env={**os.environ, 'SPEE_FROM': 'http://127.0.0.1:8099'}, capture_output=True, text=True)
check('one line installs and starts it', 'installed and running' in r.stdout and wait(lambda: len(pids()) == 2), r.stdout[-70:] + r.stderr[-200:])
time.sleep(1.5)
t = dictate()
check('then one press dictates', 'fellow Americans' in t and t.strip().endswith('country.'), repr(t))

a = pids()
os.kill(max(a), signal.SIGKILL)
check('a crash: starts again by itself', wait(lambda: len(pids()) == 2 and max(a) not in pids()), (a, pids()))
time.sleep(1.5)
subprocess.run([HOME + '/.local/bin/spee', '--quit'])
check('quit ends both processes', wait(lambda: not pids(), 4))

for wrong, why in (('forged', 'signed with another key'), ('replayed', 'an old version passed off as new')):
    serving[0] = wrong
    s = start(); n = log().count('update: Err')
    check(f'refused: {why}', wait(lambda: log().count('update: Err') > n) and current() == '0.1.0' and os.listdir(ROOT + '/versions') == ['0.1.0'], log().splitlines()[-1])
    s.terminate(); s.wait(5)

serving[0] = '0.1.1'
s = start()
check('updates itself and restarts', wait(lambda: current() == '0.1.1' and running() == {'0.1.0', '0.1.1'}), (current(), running()))
s.terminate(); s.wait(5)

serving[0] = '0.1.2'
s = start()
check('a version that does not start: goes back', wait(lambda: 'updated to 0.1.2' in log() and current() == '0.1.1' and len(pids()) == 2, 20), (current(), running()))
s.terminate(); s.wait(5)
s = start(); threading.Thread(target=s.wait, daemon=True).start(); n = log().count('did not start before')
check('and is not installed again', wait(lambda: log().count('did not start before') > n) and current() == '0.1.1')
time.sleep(0.5)
subprocess.run([HOME + '/.local/bin/spee', '--uninstall'])
left = [f for f in (ROOT, HOME + '/.local/bin/spee', HOME + '/.config/autostart/org.spee.Spee.desktop', HOME + '/.local/share/applications/org.spee.Spee.desktop', HOME + '/.local/state/spee') if os.path.lexists(f)]
check('uninstall: stopped, nothing left', not left and wait(lambda: not pids(), 4), left)
sys.exit(bad > 0)
