"""A compositor that gives programs no keys (labwc here; river, niri and Wayfire are alike): Spee says which command
the user's own key has to start, and the words still appear in the app's field."""
import os, subprocess, sys, time

SPEE, bad = '/s/target/release/spee', 0
ENV = {**os.environ, 'SPEE_DEBUG': '1', 'SPEE_MODELS': '/s/models'}


def sh(c): return subprocess.run(c, shell=True, capture_output=True, text=True, env=ENV).stdout
def read(f): return open(f).read() if os.path.exists(f) else ''
def whole(s): return s.strip().startswith('And so my fellow Americans') and s.strip().endswith('for your country.') and s.count('fellow') == 1


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


keyboard = subprocess.Popen(['wtype', '-s', '100000000'])
s = subprocess.Popen([SPEE], stderr=open('/out/spee.log', 'a'), env=ENV); time.sleep(5)
subprocess.run(['grim', '/out/1-command.png'])
out = sh(f'{SPEE} --status')
check('no keys yet, and Spee names the command for them', 'Give a key to the command spee --toggle' in out, out)
open('/tmp/f.txt', 'w').close()
t = subprocess.Popen(['foot', 'bash', '-c', 'cat > /tmp/f.txt'], env=ENV); time.sleep(2)
# What the user's own key starts.
sh(f'{SPEE} --toggle'); time.sleep(0.4); subprocess.run(['paplay', '-d', 'voice', '/f/jfk.wav']); sh(f'{SPEE} --toggle'); time.sleep(2.5)
sh('wtype -k Return'); time.sleep(0.5)
check('the command dictates, with the words in the field', whole(read('/tmp/f.txt')) and 'live words in the field' in read('/out/spee.log'), repr(read('/tmp/f.txt')))
out = sh(f'{SPEE} --status')
check('from then on Spee knows there is a key', 'set in your desktop' in out, out)
t.terminate(); time.sleep(0.5)
subprocess.run([SPEE], env=ENV); time.sleep(1.5); subprocess.run(['grim', '/out/2-after.png'])
sh(f'{SPEE} --quit')
check('quit', s.wait(5) == 0)
sys.exit(bad > 0)
