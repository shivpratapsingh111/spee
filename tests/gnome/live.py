#!/usr/bin/env python3
"""Live words must be in the focused field, whatever the focus did. A terminal program like Claude Code's prompt, several
times because focus flickers are random; then a switch to another window in the middle of a dictation."""
from desk import *
import re

bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


with Desk() as d:
    d.mic()
    d.run([ROOT + '/target/release/spee'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
    log = lambda: open(RUN + '/spee.log').read()
    time.sleep(4)
    d.click(843, 308)
    wait(lambda: 'shortcuts:' in log(), 5, 'the shortcut')
    f = RUN + '/note.txt'
    open(f, 'w').write('')
    d.run(['gnome-text-editor', '-s', f], 'editor')
    time.sleep(2.5)
    out = RUN + '/tui.txt'
    d.run(['terminator', '-u', '-e', f'python3 {ROOT}/tests/gnome/tui.py hide {out}'], 'terminal')
    time.sleep(3)
    for i in range(4):
        n = log().count('live words in the field')
        d.keys(SUPER, Z)
        time.sleep(0.4)
        d.say('jfk.wav')
        time.sleep(3.2)
        d.shot(f'live-{i}')
        flicker = log().rsplit('input method', 1)[1].count('focus false')
        check(f'live words, dictation {i + 1}', log().count('live words in the field') > n, f'({flicker} focus flickers)')
        d.keys(SUPER, LEFTSHIFT, Z)
        time.sleep(0.4)
        subprocess.run(['docker', 'exec', 'spee-pulse', 'pkill', 'paplay'], capture_output=True)
    # Switch to the editor while speaking: the words move there.
    d.keys(SUPER, Z)
    time.sleep(0.4)
    p = d.say('jfk.wav')
    time.sleep(4)
    d.keys(LEFTALT, TAB, hold=0.15)
    time.sleep(1.2)
    d.shot('live-switched')
    p.wait()
    d.keys(SUPER, Z)
    time.sleep(0.9)
    d.keys(LEFTCTRL, 31)
    time.sleep(0.7)
    check('switching windows: all words in the new one', open(f).read().count('fellow Americans') == 1, repr(open(f).read()))
    check('switching windows: nothing left behind', not os.path.exists(out) or 'fellow' not in open(out).read())
    print('\n'.join(re.findall(r'.*(?:first sound|input method|focus).*', log())))
sys.exit(bad > 0)
