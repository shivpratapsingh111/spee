#!/usr/bin/env python3
"""Live words inside the real Sublime Text, through Spee's add-on. Skipped where Sublime Text is not installed.
Pass a part's name to run only that part.
Each session watches many files, and most computers allow 128 watchers: run at most two parts side by side."""
from desk import *

APP = '/opt/sublime_text/sublime_text'
ESC, HOME, END, F, A, LEFT = 1, 102, 107, 33, 30, 105
WHOLE = 'And so, my fellow Americans, ask not what your country can do for you. Ask what you can do for your country.'
bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', 'sublime:', name, '' if ok else note, flush=True)


def plain(s):
    return ''.join(c for c in s.lower() if c.isalpha() or c.isspace()).split()

# Backwards through the window's controls: the first shows the focus, then Quit, the version, then Sublime Text.
BACK = (LEFTSHIFT, TAB)


class Test:
    def __init__(self, d, text='before \nafter\n', at=':1:8'):
        self.d, self.note = d, RUN + '/note.txt'
        open(self.note, 'w').write(text)
        self.packages = RUN + '/home/.config/sublime-text/Packages'
        d.mic()
        d.run([ROOT + '/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
        time.sleep(3.5)
        d.allow()
        d.run([APP, '-n', self.note + at], 'sublime')
        wait(lambda: os.path.isdir(self.packages), 15, 'Sublime Text')
        time.sleep(3)

    def log(self):
        return open(RUN + '/spee.log').read()

    def window(self, *keys):
        """Opens Spee's window, presses keys and closes it."""
        subprocess.run([ROOT + '/target/release/spee'], env=self.d.env, timeout=5)
        time.sleep(1)
        for k in keys:
            self.d.keys(*k)
            time.sleep(0.3)
        self.d.shot('window')
        self.d.keys(ESC)
        time.sleep(1)

    def add(self):
        self.window(BACK, BACK, BACK, BACK, (ENTER,))
        wait(lambda: os.path.exists(RUN + '/rt/spee-sublime'), 10, 'the add-on')

    def begin(self, seconds):
        self.d.keys(SUPER, Z)
        time.sleep(0.4)
        self.p = self.d.say('jfk.wav')
        time.sleep(seconds)

    def finish(self):
        self.p.wait()
        n = self.log().count(' after finishing')
        self.d.keys(SUPER, Z)
        wait(lambda: self.log().count(' after finishing') > n, 15, 'the text')
        time.sleep(0.4)

    def saved(self):
        self.d.keys(LEFTCTRL, S)
        time.sleep(0.6)
        # Copies without a licence ask for one after some saves.
        self.d.keys(ESC)
        time.sleep(0.3)
        return open(self.note).read()


def part_button(d):
    t = Test(d)
    there = lambda: os.path.exists(RUN + '/rt/spee-sublime')
    subprocess.run([ROOT + '/target/release/spee'], env=d.env, timeout=5)
    time.sleep(1)
    for _ in range(4):
        d.keys(*BACK)
        time.sleep(0.2)
    seen = []
    for on in [True, False] * 8:
        d.keys(ENTER)
        time.sleep(1.2)
        seen.append(there() == on)
    check('adding and removing it eight times', all(seen), seen)


def part_basic(d):
    t = Test(d)
    t.add()
    check('the button adds the add-on, without a restart', sorted(os.listdir(t.packages + '/Spee')) == ['.python-version', 'Spee.py'])
    t.begin(5)
    d.shot('live')
    live = t.saved()
    check('words are in the text while speaking', live.startswith('before And so') and live.endswith('\nafter\n'), repr(live))
    check('no caption', 'does not show the words' not in t.log())
    t.finish()
    got = t.saved()
    check('the final text is right', got.startswith('before And so') and plain(got) == plain('before ' + WHOLE + ' after'), repr(got))
    d.keys(LEFTCTRL, Z)
    check('one undo takes it all back', t.saved() == 'before \nafter\n', repr(t.saved()))
    d.keys(LEFTCTRL, A)
    n = t.log().count('live words in the text')
    t.begin(4)
    check('live words replace selected text', t.log().count('live words in the text') > n)
    d.keys(SUPER, LEFTSHIFT, Z)
    time.sleep(0.6)
    d.hush()
    check('cancel brings back the selected text', t.saved() == 'before \nafter\n', repr(t.saved()))
    t.window(BACK, BACK, BACK, BACK, (ENTER,))
    check('the button removes the add-on', not os.path.exists(t.packages + '/Spee') and not os.path.exists(RUN + '/rt/spee-sublime'))


def part_edits(d):
    t = Test(d)
    t.add()
    t.begin(5)
    d.keys(LEFTCTRL, END)
    d.keys(Z)
    t.finish()
    got = t.saved()
    check('typing elsewhere while speaking', plain(got) == plain('before ' + WHOLE + ' after z') and got.endswith('after\nz'), repr(got))
    d.keys(LEFTCTRL, A)
    d.keys(14)
    t.begin(5)
    d.keys(LEFT)
    d.keys(LEFT)
    d.keys(Z)
    t.finish()
    got = t.saved()
    words = plain(got)
    check('typing inside the live words keeps both', 'z' in got and len(words) >= 21 and words[-4:] == ['do', 'for', 'your', 'country'], repr(got))


def part_moves(d):
    t = Test(d)
    t.add()
    t.begin(4)
    d.keys(LEFTCTRL, F)
    time.sleep(2)
    d.shot('find')
    d.keys(ESC)
    t.finish()
    got = t.saved()
    check('and back into the file', plain(got) == plain('before ' + WHOLE + ' after'), repr(got))
    other = RUN + '/other.txt'
    open(other, 'w').close()
    t.begin(4)
    d.run(['gnome-text-editor', '-s', other], 'editor')
    t.finish()
    d.keys(LEFTCTRL, S)
    time.sleep(0.8)
    check('another app: the words move there', plain(open(other).read()) == plain(WHOLE), repr(open(other).read()))
    d.keys(LEFTALT, TAB)
    time.sleep(1)
    check('another app: nothing is left behind', t.saved() == got, repr(t.saved()))


def part_frozen(d):
    t = Test(d)
    t.add()
    pid = subprocess.run(['pgrep', '-f', APP + '.*' + t.note], capture_output=True, text=True).stdout.split()
    t.begin(4)
    for p in pid:
        os.kill(int(p), signal.SIGSTOP)
    time.sleep(3)
    for p in pid:
        os.kill(int(p), signal.SIGCONT)
    t.finish()
    time.sleep(1)
    got = t.saved()
    check('Sublime Text hangs for 3 s: the text arrives once', plain(got) == plain('before ' + WHOLE + ' after'), repr(got))
    t.begin(4)
    os.kill(worker(d.procs[-2]), signal.SIGKILL)
    time.sleep(1)
    d.hush()
    left = t.saved()
    check('Spee crashes: the words so far stay', len(left) > len(got) + 10, repr(left))


PARTS = {'button': part_button, 'basic': part_basic, 'edits': part_edits, 'moves': part_moves, 'frozen': part_frozen}
if not os.path.exists(APP):
    print('Sublime Text is not installed: skipped')
    sys.exit()
for n in sys.argv[1:] or PARTS:
    with Desk() as d:
        PARTS[n](d)
sys.exit(bad > 0)
