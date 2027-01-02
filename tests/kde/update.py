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

# From the window, with automatic updates switched off: the user looks, and then asks for it.
key = lambda *k: (subprocess.run(['xdotool', 'key', *k]), time.sleep(0.5))
shown = lambda: 'org.spee.Spee' in subprocess.run(['xwininfo', '-root', '-tree'], capture_output=True, text=True).stdout
spee = lambda *a: subprocess.run([HOME + '/.local/bin/spee', *a], capture_output=True, text=True)
serving[0] = '0.1.1'
open(ROOT + '/no-updates', 'w').close()
s = subprocess.Popen([ROOT + '/current/spee'], stderr=open('/out/spee.log', 'a'), env={**os.environ, 'SPEE_DEBUG': '1'}); time.sleep(3)
check('switched off: does not look by itself', 'newest version' not in log() and current() == '0.1.0')
subprocess.run(['import', '-window', 'root', '/out/1-version.png'])
key('Tab', 'Tab', 'Tab', 'Tab', 'Tab', 'Return')
check('the window finds the newer version', wait(lambda: 'newest version: Ok(Some("0.1.1"))' in log()), log().splitlines()[-1])
time.sleep(0.5); subprocess.run(['import', '-window', 'root', '/out/2-newer.png'])
key('Return')
check('and installs it when asked', wait(lambda: current() == '0.1.1' and '0.1.1' in running(), 20), (current(), running()))
check('the window is back, in the new version', wait(shown, 5) and 'Spee 0.1.1 is running' in spee('--status').stdout, spee('--status').stdout)
time.sleep(1); subprocess.run(['import', '-window', 'root', '/out/3-latest.png'])
out = spee('--update').stdout
check('the command line says it is the latest', '0.1.1 is the latest' in out, out)
check('help and unknown words start nothing', 'spee --toggle' in spee('--help').stdout and spee('frobnicate').returncode == 2 and spee('--frobnicate').returncode == 2)
s.terminate(); s.wait(5)
# Back to the old one, for the update that comes by itself.
os.remove(ROOT + '/no-updates'); os.remove(ROOT + '/current'); os.symlink('versions/0.1.0', ROOT + '/current')
out = spee('--update').stdout
check('the command line updates too', 'Updating Spee 0.1.0 to 0.1.1' in out and current() == '0.1.1', out)
os.remove(ROOT + '/current'); os.symlink('versions/0.1.0', ROOT + '/current')

s = start()
check('updates itself and restarts', wait(lambda: current() == '0.1.1' and running() == {'0.1.0', '0.1.1'}), (current(), running()))
s.terminate(); s.wait(5)

serving[0] = '0.1.2'
s = start()
check('a version that does not start: goes back', wait(lambda: 'updated to 0.1.2' in log() and current() == '0.1.1' and len(pids()) == 2, 20), (current(), running()))
s.terminate(); s.wait(5)
s = start(); threading.Thread(target=s.wait, daemon=True).start(); n = log().count('did not start before')
check('and is not installed again', wait(lambda: log().count('did not start before') > n) and current() == '0.1.1')
s.terminate(); s.wait(5)
# Logging out takes the screen away first. That is no fault of the new version, which must stay.
s = start(); time.sleep(3)
subprocess.run(['pkill', '-9', 'Xvfb'])
check('logout: Spee ends', wait(lambda: s.poll() == 0 and not pids(), 16), (s.poll(), pids()))
check('and the new version stays', current() == '0.1.1' and open(ROOT + '/bad').read() == '0.1.2', (current(), open(ROOT + '/bad').read()))
time.sleep(0.5)
subprocess.run([HOME + '/.local/bin/spee', '--uninstall'])
left = [f for f in (ROOT, HOME + '/.local/bin/spee', HOME + '/.config/autostart/org.spee.Spee.desktop', HOME + '/.local/share/applications/org.spee.Spee.desktop', HOME + '/.local/state/spee') if os.path.lexists(f)]
check('uninstall: stopped, nothing left', not left and wait(lambda: not pids(), 4), left)
sys.exit(bad > 0)
