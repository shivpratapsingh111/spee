#!/usr/bin/env python3
"""Milestone 1: shortcut, speech, text in the app. Runs the release build in the hidden GNOME session."""
from desk import *

FIXTURE, SECONDS = 'jfk.wav', 11
EXPECT = 'and so my fellow americans ask not what your country can do for you ask what you can do for your country'


def plain(s):
    return ' '.join(''.join(c for c in s.lower() if c.isalpha() or c == ' ').split())


def saved(d, path):
    d.keys(LEFTCTRL, 31)
    time.sleep(0.7)
    return open(path).read()


bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


with Desk() as d:
    d.mic()
    spee = d.run([ROOT + '/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
    log = lambda: open(RUN + '/spee.log').read()
    wait(lambda: 'ibus' in log(), 10, 'Spee')
    time.sleep(2)
    d.allow()  # Add
    wait(lambda: 'shortcuts:' in log(), 5, 'the shortcut')

    f = RUN + '/note.txt'
    open(f, 'w').write('')
    d.run(['gnome-text-editor', '-s', f], 'editor')
    time.sleep(3)

    # Tap, speak, and let silence end it.
    d.keys(SUPER, Z)
    time.sleep(0.4)
    d.shot('1-listening')
    p = d.say(FIXTURE)
    time.sleep(6)
    d.shot('2-live')
    p.wait()
    time.sleep(1.4)
    d.shot('3-countdown')
    time.sleep(4.5)
    d.shot('4-done')
    a = saved(d, f)
    check('tap, silence ends it', plain(a) == EXPECT, repr(a))

    # Hold, speak, release.
    d.key(SUPER, True); d.key(Z, True)
    time.sleep(0.6)
    p = d.say(FIXTURE)
    time.sleep(3)
    d.shot('5-held')
    p.wait()
    d.key(Z, False); d.key(SUPER, False)
    time.sleep(1.2)
    b = saved(d, f)
    check('hold and release', plain(b) == f'{EXPECT} {EXPECT}', repr(b[len(a):]))

    # Cancel leaves the document alone.
    d.keys(SUPER, Z)
    d.say(FIXTURE)
    time.sleep(5)
    d.keys(SUPER, LEFTSHIFT, Z)
    time.sleep(1)
    check('cancel inserts nothing', saved(d, f) == b)
    d.shot('6-cancelled')

    check('Spee still runs', spee.poll() is None)
    status = open(f'/proc/{worker(spee)}/status').read()
    print('memory', [' '.join(l.split()) for l in status.splitlines() if l.startswith(('VmRSS', 'RssAnon', 'RssFile'))])
    print(log())
    import re
    ms = sorted(int(n) for n in re.findall(r'strip (\d+) ms', open(RUN + '/spee.log').read()))
    check('strip within 100 ms of the press', ms and ms[-1] <= 100, ms)
sys.exit(bad > 0)
