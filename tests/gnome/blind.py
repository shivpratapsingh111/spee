#!/usr/bin/env python3
"""An app that ignores provisional words without saying so, as Sublime Text does. The words must be in the caption instead,
and an app that shows them must not get a caption."""
from desk import *

APP = '''
import sys, gi
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, Gdk
w = Gtk.Window(title='blind'); a = Gtk.DrawingArea(can_focus=True); w.add(a); w.set_default_size(600, 300)
im = Gtk.IMMulticontext(); im.set_use_preedit(False)
r = Gdk.Rectangle(); r.x = r.y = 40; r.width = 2; r.height = 20
def ready(*_):
    im.set_client_window(a.get_window()); im.focus_in(); im.set_cursor_location(r)
a.connect('realize', lambda *_: im.set_client_window(a.get_window()))
w.connect('focus-in-event', ready); w.connect('focus-out-event', lambda *_: im.focus_out())
w.connect('key-press-event', lambda _, e: im.filter_keypress(e))
im.connect('commit', lambda _, s: open(sys.argv[1], 'a').write(s))
w.show_all(); a.grab_focus(); Gtk.main()
'''
bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


with Desk() as d:
    d.mic()
    d.run([ROOT + '/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
    log = lambda: open(RUN + '/spee.log').read()
    time.sleep(4)
    d.allow()
    out, note = RUN + '/blind.txt', RUN + '/note.txt'
    open(out, 'w').close()
    open(note, 'w').close()

    def dictate(shot):
        n = log().count('inserted,')
        d.keys(SUPER, Z)
        time.sleep(0.5)
        p = d.say('jfk.wav')
        time.sleep(6)
        d.shot(shot)
        p.wait()
        d.keys(SUPER, Z)
        wait(lambda: log().count('inserted,') > n, 15, 'the text')
        time.sleep(0.5)

    app = d.run(['python3', '-c', APP, out], 'blind')
    time.sleep(4)
    dictate('blind')
    got = open(out).read()
    check('an app that ignores live words: noticed', 'the app does not show the words' in log())
    check('an app that ignores live words: all text arrives', got.startswith('And so') and got.endswith('for your country. '), repr(got))
    d.end(app)
    d.run(['gnome-text-editor', '-s', note], 'editor')
    time.sleep(5)
    dictate('sighted')
    d.keys(LEFTCTRL, S)
    time.sleep(1)
    last = log().rsplit('input method true', 1)[1]
    check('the next app shows them itself again', 'cursor' in last and 'the app does not show' not in last)
    check('the next app: all text arrives', open(note).read().strip().endswith('for your country.'), repr(open(note).read()))
sys.exit(bad > 0)
