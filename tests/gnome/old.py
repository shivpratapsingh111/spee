"""GNOME before 48 has no shortcut portal: Spee adds two custom shortcuts, tap only."""
import sys
from desk import *

LIST = ['org.gnome.settings-daemon.plugins.media-keys', 'custom-keybindings']
bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


with Desk() as d:
    d.mic()
    own = lambda: subprocess.run(['gsettings', 'get', *LIST], env=d.env, capture_output=True, text=True).stdout.strip()
    subprocess.run(['gsettings', 'set', *LIST, "['/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/custom0/']"], env=d.env)
    # A portal that knows nothing.
    Gio.bus_own_name_on_connection(d.bus, 'org.freedesktop.portal.Desktop', Gio.BusNameOwnerFlags.REPLACE, None, None)
    Gio.bus_unown_name(d.media)
    time.sleep(0.5)
    d.run(['/usr/libexec/gsd-media-keys'], 'media')
    time.sleep(2)
    s = d.run([ROOT + '/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
    time.sleep(3)
    check('two shortcuts added, the own one kept', own().count('/custom0/') == 1 and own().count('/spee') == 2, own())
    open(RUN + '/note.txt', 'w').close()
    d.run(['gnome-text-editor', '-s', RUN + '/note.txt'], 'editor')
    time.sleep(2.5)
    read = lambda: (d.keys(LEFTCTRL, S), time.sleep(0.8), open(RUN + '/note.txt').read())[2]
    d.keys(SUPER, Z)
    time.sleep(0.5)
    d.say('jfk.wav').wait()
    d.keys(SUPER, Z)
    time.sleep(1.5)
    got = read()
    check('tap, tap: inserted', got.count('fellow') == 1 and got.strip().endswith('country.'), repr(got))
    d.keys(SUPER, Z)
    time.sleep(0.5)
    p = d.say('jfk.wav')
    time.sleep(3)
    d.keys(SUPER, LEFTSHIFT, Z)
    time.sleep(0.8)
    d.hush()
    check('cancel inserts nothing', read() == got)
    subprocess.run([ROOT + '/target/release/spee'], env=d.env, timeout=5)
    time.sleep(1)
    # Past the button that copies the last text, and the languages.
    for k in (TAB, TAB, TAB, ENTER):
        d.keys(k)
        time.sleep(0.15)
    d.keys(SUPER, 45)
    time.sleep(1.5)
    at = LIST[0] + '.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spee/'
    now = subprocess.run(['gsettings', 'get', at, 'binding'], env=d.env, capture_output=True, text=True).stdout.strip()
    check('other keys, chosen in the window', now == "'<Super>x'" and own().count('/spee') == 2, now)
    n = open(RUN + '/spee.log').read().count('first sound')
    d.keys(SUPER, 45)
    time.sleep(1.2)
    check('they start a dictation', open(RUN + '/spee.log').read().count('first sound') == n + 1)
    d.keys(SUPER, LEFTSHIFT, 45)
    time.sleep(0.8)
    s.terminate()
    s.wait(5)
    check('removed again when Spee stops', own().count('/custom0/') == 1 and '/spee' not in own(), own())
sys.exit(bad > 0)
