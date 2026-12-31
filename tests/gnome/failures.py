#!/usr/bin/env python3
"""Everything that can go wrong in milestone 2: no field, old X11 apps, a full clipboard, declined shortcuts, muted and
disconnected microphones, and the Last text window. Pass a part's name to run only that part."""
from desk import *
bad = 0
TEXT = 'And so my fellow Americans'


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


def x11(d, *a):
    return ['env', 'GDK_BACKEND=x11', 'python3', ROOT + '/tests/gnome/owner.py', *a]


def clip(d, what='text'):
    r = subprocess.run(x11(d, 'print', what), env=d.env, capture_output=True, text=True, timeout=8)
    return r.stdout.strip()


def start(d, how=('--background',)):
    d.mic()
    s = d.run([ROOT + '/target/release/spee', *how], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
    time.sleep(3.5)
    return s


def log():
    return open(RUN + '/spee.log').read()


def dictate(d, shot=None, stop=True):
    d.keys(SUPER, Z)
    time.sleep(0.4)
    d.say('jfk.wav')
    time.sleep(4)
    if shot:
        d.shot(shot)
    d.hush()
    if stop:
        d.keys(SUPER, Z)
        time.sleep(1.8)


def part_paste(d):
    start(d)
    d.shot('welcome-prompt')
    d.allow()
    time.sleep(1.5)
    d.shot('welcome')
    dictate(d, 'caption')
    d.shot('not-inserted')
    check('no field: caption, then the clipboard', TEXT in clip(d), clip(d))
    for what in ('OLD TEXT', 'picture'):
        o = d.run(x11(d, 'own', what), 'own')
        time.sleep(1.5)
        out = RUN + '/xterm.txt'
        t = d.run(['xterm', '-e', f'cat > {out}'], 'xterm')
        time.sleep(1.5)
        dictate(d, 'xterm')
        d.keys(ENTER)
        time.sleep(0.4)
        got = open(out).read()
        check('xterm without input method: pasted', TEXT in got, repr(got))
        time.sleep(0.3)
        c = clip(d, what)
        check(f'old clipboard is back ({what})', c == ('picture 1000x1000' if what == 'picture' else repr(what)), c)
        d.end(t)
        d.end(o)


def part_window(d):
    s = start(d, ())
    d.click(445, 308)  # Cancel
    time.sleep(1.5)
    d.shot('no-shortcut')
    check('declined shortcut is explained', 'shortcuts: None' in log())
    d.keys(ENTER)  # Set shortcut
    time.sleep(2)
    d.allow()
    time.sleep(1.5)
    check('the button asks again', 'shortcuts: Some' in log())
    again = lambda: subprocess.run([ROOT + '/target/release/spee'], env=d.env, timeout=5)
    again()
    time.sleep(0.8)
    d.shot('no-text')
    d.keys(1)
    dictate(d, stop=False)
    d.keys(SUPER, LEFTSHIFT, Z)
    time.sleep(0.5)
    again()
    time.sleep(0.8)
    d.shot('last-text')
    d.keys(ENTER)  # Copy
    time.sleep(0.4)
    d.shot('copied')
    d.keys(1)
    time.sleep(0.3)
    check('cancelled words can be copied from the window', TEXT in clip(d), clip(d))
    again()
    time.sleep(0.8)
    for _ in range(2):  # The first shows the focus, the second goes back round to Quit.
        d.keys(LEFTSHIFT, TAB)
        time.sleep(0.1)
    d.keys(ENTER)  # Quit
    time.sleep(0.6)
    check('Quit ends Spee', s.poll() is not None)


def part_mic(d):
    start(d)
    d.allow()
    time.sleep(1.5)
    f = RUN + '/note.txt'
    open(f, 'w').write('')
    d.run(['gnome-text-editor', '-s', f], 'editor')
    time.sleep(2.5)
    text = lambda: (d.keys(LEFTCTRL, 31), time.sleep(0.6), open(f).read())[2]
    d.pactl('set-source-mute', 'voice.monitor', '1')
    d.keys(SUPER, Z)
    time.sleep(1.2)
    d.shot('muted')
    d.pactl('set-source-mute', 'voice.monitor', '0')
    time.sleep(0.6)
    d.shot('unmuted')
    d.say('jfk.wav')
    time.sleep(4)
    d.pactl('unload-module', 'module-null-sink')
    time.sleep(3.5)
    d.shot('mic-lost')
    check('microphone lost: words so far inserted', TEXT in text(), repr(text()))
    check('microphone lost: explained', 'microphone gone' in log())
    d.keys(SUPER, Z)
    time.sleep(7.2)
    d.shot('no-mic')


PARTS = {'paste': part_paste, 'window': part_window, 'mic': part_mic}
for n in sys.argv[1:] or PARTS:
    with Desk() as d:
        PARTS[n](d)
        for l in log().splitlines():
            if any(w in l for w in ('gone', 'paste', 'clipboard', 'strip', 'window:')):
                print('   ', l)
sys.exit(bad > 0)
