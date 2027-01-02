"""Sway: Spee adds its keys to the running compositor, words appear in the app's own field, older X11 apps get them
pasted, and the keys can be changed in the window, on the command line, and survive a reload."""
import os, subprocess, sys, time

SPEE, bad = '/s/target/release/spee', 0
ENV = {**os.environ, 'SPEE_DEBUG': '1', 'SPEE_MODELS': '/s/models'}
KEYS = os.path.expanduser('~/.local/state/spee/shortcut')


def sh(c): return subprocess.run(c, shell=True, capture_output=True, text=True, env=ENV).stdout
def shot(n): subprocess.run(['grim', f'/out/{n}.png'])
def read(f): return open(f).read() if os.path.exists(f) else ''
def log(): return read('/out/spee.log')
def heard(): return log().count('first sound')
def say(): return subprocess.Popen(['paplay', '-d', 'voice', '/f/jfk.wav'])
def whole(s): return s.strip().startswith('And so my fellow Americans') and s.strip().endswith('for your country.') and s.count('fellow') == 1


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


def key(k):
    """Super+Shift+x, as a keyboard would send it."""
    *mods, k = k.split('+')
    names = {'Super': 'logo', 'Shift': 'shift', 'Ctrl': 'ctrl', 'Alt': 'alt'}
    sh(' '.join(['wtype'] + [f'-M {names[m]}' for m in mods] + [f'-k {k}'] + [f'-m {names[m]}' for m in reversed(mods)])); time.sleep(0.4)


def start(*a):
    s = subprocess.Popen([SPEE, *a], stderr=open('/out/spee.log', 'a'), env=ENV); time.sleep(3)
    return s


def terminal(f):
    open(f, 'w').close()
    t = subprocess.Popen(['foot', 'bash', '-c', f'cat > {f}'], env=ENV); time.sleep(1.5)
    return t


def dictate(name, go, f='/tmp/f.txt'):
    """Into a terminal of Sway's own kind, started and ended with these keys."""
    t = terminal(f); n = log().count('live words in the field')
    key(go); time.sleep(0.2); say().wait(); key(go); time.sleep(2.5); key('Return'); time.sleep(0.4)
    check(name, whole(read(f)) and log().count('live words in the field') == n + 1, repr(read(f)))
    t.terminate(); time.sleep(0.5)


# Before any key is pressed: the test's keyboard brings a keymap of its own, which X11 apps would then have too.
s = start('--background')
check('Spee says what it does here', 'added to Sway by Spee' in sh(f'{SPEE} --status'), sh(f'{SPEE} --status'))
sh(f'{SPEE} --toggle'); time.sleep(0.4); say().wait(); sh(f'{SPEE} --toggle'); time.sleep(2.5)
check('no text field: the text is on the clipboard of Wayland apps', whole(sh('timeout 2 wl-paste')), repr(sh('timeout 2 wl-paste')))
x = subprocess.Popen(['xterm', '-e', 'bash', '-c', 'cat > /tmp/x.txt'], env=ENV); time.sleep(2)
sh(f'{SPEE} --toggle'); time.sleep(0.4); say().wait(); sh(f'{SPEE} --toggle'); time.sleep(3); sh('xdotool key Return'); time.sleep(0.5)
check('an X11 app: pasted', whole(read('/tmp/x.txt')), repr(read('/tmp/x.txt')))
x.terminate(); time.sleep(0.5)

keyboard = subprocess.Popen(['wtype', '-s', '100000000'])
time.sleep(0.5)
dictate('tap: words in the terminal while speaking', 'Super+z')
t = terminal('/tmp/h.txt')
hold = subprocess.Popen('wtype -M logo -P z -s 12000 -p z -m logo', shell=True); time.sleep(0.4); say().wait(); hold.wait(); time.sleep(2.5); key('Return')
check('hold: ends when the key goes up', whole(read('/tmp/h.txt')), repr(read('/tmp/h.txt')))
key('Super+z'); time.sleep(0.2); p = say(); time.sleep(4); key('Super+Shift+z'); p.kill(); time.sleep(1); key('Return')
check('cancel inserts nothing', read('/tmp/h.txt').count('fellow') == 1, repr(read('/tmp/h.txt')))
t.terminate(); time.sleep(0.5)
open('/tmp/m.txt', 'w').close()
m = subprocess.Popen(['mousepad', '/tmp/m.txt'], env=ENV); time.sleep(3)
n = log().count('inserted,'); key('Super+z'); time.sleep(0.2); p = say(); time.sleep(5); shot('1-editor'); p.wait(); key('Super+z'); time.sleep(2.5); shot('2-editor-done')
check('a GTK editor: words in its own field', log().count('inserted,') == n + 1)
m.terminate(); time.sleep(0.5)

sh('swaymsg reload'); time.sleep(1.5)
dictate('the keys are back after Sway reads its settings again', 'Super+z')

# Other keys. The window's own way to choose them is tested on other desktops: this test's keyboard and mouse do not
# reach it. What it does with the keys is the same as here.
subprocess.run([SPEE], env=ENV); time.sleep(1.5); shot('3-window')
check('the window opens', 'org.spee.Spee' in sh('swaymsg -t get_tree'))
out = sh(f'{SPEE} --shortcut Ctrl+Alt+d')
check('other keys from the command line', 'now Ctrl+Alt+D' in out and read(KEYS) == '12 100\n', out + read(KEYS))
n = heard(); key('Super+z'); time.sleep(1)
check('the old keys are free again', heard() == n)
dictate('dictation with those', 'Ctrl+Alt+d')
s.terminate(); s.wait(5)
s = start('--background')
dictate('and after a new start', 'Ctrl+Alt+d')
sh(f'{SPEE} --quit')
check('quit ends Spee and gives the keys back to Sway', s.wait(5) == 0 and log().count('unbindsym') >= 6, log().count('unbindsym'))
print('\n'.join('     ' + l for l in log().splitlines() if any(w in l for w in ('after finishing', 'wl-copy'))))
sys.exit(bad > 0)
