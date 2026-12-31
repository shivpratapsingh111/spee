#!/usr/bin/env python3
"""Spee's window: its pages, the switches, and fetching, choosing, using and removing a language. The downloads come from a
small server in this test. Pass a part's name to run only that part. Needs tests/fetch-languages.py, except `look`."""
from desk import *
import http.server, threading

ESC, DELETE, DOWN = 1, 111, 108
KEYS = dict(zip('qwertyuiop', range(16, 26))) | dict(zip('asdfghjkl', range(30, 39))) | dict(zip('zxcvbnm', range(44, 51)))
FROM = ROOT + '/tests/run/languages'
bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', 'settings:', name, '' if ok else note, flush=True)


class Web(http.server.BaseHTTPRequestHandler):
    how = 'fast'

    def do_GET(self):
        b = open(FROM + self.path, 'rb').read()
        how = Web.how
        if how == 'gone':
            return self.send_error(404)
        if how == 'wrong':
            b = b[:-1] + bytes([b[-1] ^ 1])
        self.send_response(200); self.send_header('Content-Length', str(len(b))); self.end_headers()
        try:
            if how == 'cut':
                return self.wfile.write(b[:len(b) // 2])
            for i in range(0, len(b), 1 << 20):
                self.wfile.write(b[i:i + (1 << 20)])
                time.sleep(0.4 if how == 'slow' else 0)
        except OSError:
            pass

    def log_message(self, *_):
        pass


web = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Web)
threading.Thread(target=web.serve_forever, daemon=True).start()


def same(a, b):
    """Whether it is nearly the same text."""
    import difflib
    a, b = ([c for c in s.lower() if c.isalnum()] for s in (a, b))
    return difflib.SequenceMatcher(None, a, b, False).ratio() > 0.85


class Test:
    def __init__(self, d, **extra):
        self.d, self.extra = d, extra
        d.mic()
        self.start()
        time.sleep(3.5)
        d.allow()

    def restart(self):
        self.d.end(self.p)
        self.start()
        time.sleep(2.5)

    def dictate(self, l, seconds):
        '''Speaks one of the samples into the text editor, and returns what arrived.'''
        shutil.copy(f'{ROOT}/tests/run/samples/{l}-0.wav', RUN + '/pulse/say.wav')
        f = RUN + f'/{l}.txt'
        open(f, 'w').write('')
        e = self.d.run(['gnome-text-editor', '-s', f], 'editor')
        time.sleep(2.5)
        self.d.keys(SUPER, Z)
        time.sleep(0.4)
        p = self.d.say('../p/say.wav')
        time.sleep(seconds)
        self.d.shot('dictating-' + l)
        p.wait(40)
        time.sleep(0.3)
        self.d.keys(SUPER, Z)
        time.sleep(1.5)
        self.d.keys(LEFTCTRL, S)
        time.sleep(0.6)
        self.d.shot('dictated-' + l)
        self.d.end(e)
        return open(f).read().removesuffix('\n')

    def start(self):
        self.p = self.d.run([ROOT + '/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models',
                            SPEE_LANGUAGES_FROM=f'http://127.0.0.1:{web.server_port}', **self.extra)

    def log(self):
        return open(RUN + '/spee.log').read()

    def open(self):
        subprocess.run([ROOT + '/target/release/spee'], env=self.d.env, timeout=5)
        time.sleep(0.8)

    def keys(self, *codes):
        for c in codes:
            self.d.keys(*(c if isinstance(c, tuple) else (c,)))
            time.sleep(0.15)

    def write(self, s):
        self.keys(*[KEYS[c] for c in s])

    def chosen(self):
        f = RUN + '/home/.local/state/spee/language'
        return open(f).read().removesuffix('\n') if os.path.exists(f) else ''


def part_look(d):
    t = Test(d)
    d.run(['gnome-text-editor', '-s', ROOT + '/README.md'], 'editor')
    time.sleep(3)
    t.open()
    d.overview(True)
    time.sleep(1)
    d.shot('overview')
    d.overview(False)
    time.sleep(1)
    d.shot('main-light')
    t.keys(TAB)
    d.shot('main-ring')
    t.keys(ENTER)
    time.sleep(0.3)
    d.shot('languages-light')
    t.write("hin")
    d.shot("languages-font")
    t.keys(ESC)
    t.write("ar")
    d.shot('languages-search')
    t.keys(ESC, ESC)
    subprocess.run(['gsettings', 'set', 'org.gnome.desktop.interface', 'color-scheme', 'prefer-dark'], env=d.env)
    time.sleep(1.2)
    d.shot('main-dark')
    t.keys(ENTER)
    time.sleep(0.3)
    d.shot('languages-dark')
    subprocess.run(['gsettings', 'set', 'org.gnome.desktop.a11y.interface', 'high-contrast', 'true'], env=d.env)
    time.sleep(1.2)
    d.shot('languages-contrast')
    f = RUN + '/home/.config/autostart/org.spee.Spee.desktop'
    t.keys(ESC, TAB, TAB, ENTER)
    time.sleep(0.3)
    on = os.path.exists(f) and 'Hidden' not in open(f).read() and 'target/release/spee --background' in open(f).read()
    t.keys(ENTER)
    time.sleep(0.3)
    check('starting at login can be switched on and off', on and 'Hidden=true' in open(f).read(), on)
    d.shot('main-contrast')



def part_languages(d):
    """Every way a download can go."""
    t = Test(d)
    here = RUN + '/home/.local/share/spee/languages'
    files = lambda: sorted(os.listdir(here)) if os.path.isdir(here) else []
    t.open()
    t.keys(ENTER)
    t.write('spanish')
    for how, name in (('gone', 'a missing file'), ('wrong', 'a changed file'), ('cut', 'a cut connection')):
        Web.how = how
        t.keys(ENTER)
        time.sleep(1.5)
        d.shot('download-' + how)
        check(f'{name} leaves nothing behind and English stays', files() == [] and t.chosen() == '' and 'Err(' in t.log(), files())
    Web.how = 'slow'
    t.keys(ENTER)
    time.sleep(2.5)
    d.shot('download-slow')
    check('the download goes on in the background', len(files()) == 1, files())
    t.keys(ESC, ESC)
    d.shot('main-download')
    t.keys(ESC)
    time.sleep(12)
    check('it finishes with the window closed, and is chosen', files() == ['en-es-it-pt.tzf'] and t.chosen() == 'es', (files(), t.chosen()))
    Web.how = 'fast'
    said = lambda l: open(f'{ROOT}/tests/run/samples/{l}-0.txt').read()
    got = t.dictate('es_419', 5)
    check('Spanish is written', same(got, said('es_419')) and got.endswith(' '), repr(got))
    t.restart()
    t.open()
    d.shot('main-text')
    t.keys(ENTER)
    t.write('english')
    t.keys(ENTER, ESC)
    t.write('spanish')
    d.shot('remove')
    t.keys(DELETE)
    time.sleep(0.4)
    check('another language can be chosen, and the model removed', files() == [] and t.chosen() == 'en', (files(), t.chosen()))
    Web.how = 'slow'
    t.keys(ENTER)
    time.sleep(1.5)
    d.end(t.p)
    t.start()
    time.sleep(2)
    check('a download that was cut off is tidied up', files() == [], files())
    # A damaged model is noticed, and can be fetched again.
    os.makedirs(here, exist_ok=True)
    open(here + '/en-es-it-pt.tzf', 'wb').write(open(FROM + '/en-es-it-pt.tzf', 'rb').read()[:3000000])
    open(RUN + '/home/.local/state/spee/language', 'w').write('es')
    t.restart()
    d.keys(SUPER, Z)
    time.sleep(1.5)
    d.shot('damaged')
    check('a damaged model is taken away', files() == [], files())


def part_scripts(d):
    """Languages written from right to left, without spaces, and with joined letters."""
    here = RUN + '/home/.local/share/spee/languages'
    os.makedirs(here)
    os.makedirs(RUN + '/home/.local/state/spee')
    t = None
    for l, code, file in (('ar_eg', 'ar', 'ar'), ('cmn_hans_cn', 'zh-Hans', 'zh'), ('hi_in', 'hi', 'hi-mr-ur')):
        shutil.copy(f'{FROM}/{file}.tzf', here)
        open(RUN + '/home/.local/state/spee/language', 'w').write(code)
        if t:
            t.restart()
        else:
            t = Test(d)
        got, said = t.dictate(l, 6), open(f'{ROOT}/tests/run/samples/{l}-0.txt').read()
        # Without a text field the words are on Spee's own strip.
        d.keys(SUPER, Z)
        time.sleep(0.4)
        d.say('../p/say.wav')
        time.sleep(6)
        d.shot('strip-' + code)
        d.hush()
        d.keys(SUPER, LEFTSHIFT, Z)
        time.sleep(0.5)
        check(f'{code} is written', same(got, said) and got.endswith(' ') == (code != 'zh-Hans'), repr(got))



def part_mouse(d):
    """The window is 420 wide and in the middle of the 1280 by 800 screen, below the 32 of GNOME's bar."""
    subprocess.run(['gsettings', 'set', 'org.gnome.desktop.interface', 'enable-animations', 'true'], env=d.env)
    t = Test(d)
    t.open()
    f = RUN + '/home/.config/autostart/org.spee.Spee.desktop'
    time.sleep(0.6)
    d.shot('mouse-0')
    import cairo
    def edges(n):
        """Left and top of the window: its light glass on the dark desktop."""
        i = cairo.ImageSurface.create_from_png(f'{RUN}/{n}.png'); b, w = i.get_data(), i.get_stride()
        light = lambda x, y: min(b[y * w + x * 4:y * w + x * 4 + 3]) > 200
        y = next(y for y in range(40, 700) if sum(light(x, y) for x in range(1280)) > 300)
        return next(x for x in range(1280) if light(x, y + 60)), y
    x, y = edges('mouse-0')
    d.click(x + 350, y + 214)
    time.sleep(0.4)
    check('a click on the switch', os.path.exists(f), (x, y))
    d.click(x + 100, y + 125)
    time.sleep(0.4)
    d.shot('mouse-list')
    x, y = edges('mouse-list')
    d.click(x + 100, y + 208)
    time.sleep(0.6)
    d.shot('mouse-russian')
    check('a click on a language', t.chosen() == 'ru', t.chosen())
    d.click(x + 25, y + 25)
    time.sleep(0.4)
    d.shot('mouse-1')
    x, y = edges('mouse-1')
    d.move(-5000, 5000)
    d.move(x + 100, y + 25 - 799)
    time.sleep(0.3)
    b = lambda on: d.input('NotifyPointerButton', GLib.Variant('(ib)', (272, on)))
    b(True)
    time.sleep(0.3)
    for _ in range(10):
        d.move(-15, 10)
        time.sleep(0.03)
    b(False)
    time.sleep(0.4)
    d.shot('mouse-2')
    x2, y2 = edges('mouse-2')
    check('the window can be dragged by its head', x2 < x - 100 and y2 > y + 60, (x, y, x2, y2))
    d.click(x2 + 395, y2 + 25)
    time.sleep(0.5)
    d.shot('mouse-3')
    try:
        edges('mouse-3')
        gone = False
    except StopIteration:
        gone = True
    check('the cross closes it', gone and t.p.poll() is None)



def part_cross(d):
    """The cross on the strip: it stays under the mouse when the strip grows at a pause, and only a click on it cancels."""
    t = Test(d)
    time.sleep(5)
    f = RUN + '/note.txt'
    open(f, 'w').write('')
    d.run(['gnome-text-editor', '-s', f], 'editor')
    time.sleep(3)
    button = lambda on: d.input('NotifyPointerButton', GLib.Variant('(ib)', (272, on)))
    over = lambda: d.move(-5000, 5000) or d.move(667, -52)

    def speak():
        d.keys(SUPER, Z)
        time.sleep(0.4)
        d.say('jfk.wav')
        time.sleep(2.2)
        d.hush()
        over()

    speak()
    d.shot('cross')
    time.sleep(1.2)
    d.shot('cross-pause')
    button(True)
    time.sleep(0.1)
    d.shot('cross-held')
    d.move(-300, -100)
    button(False)
    time.sleep(3.5)
    d.keys(LEFTCTRL, S)
    time.sleep(0.6)
    check('letting go elsewhere does not cancel', 'my fellow' in open(f).read(), open(f).read())
    open(f, 'w').write('')
    n = t.log().count('inserted')
    speak()
    time.sleep(1.2)
    button(True)
    button(False)
    time.sleep(4)
    check('a click on the cross cancels, also after the strip grew', t.log().count('inserted') == n)


def part_keys(d):
    """Another shortcut, chosen in the window. GNOME asks once more; saying no keeps the old one."""
    X, C = KEYS['x'], KEYS['c']
    t = Test(d)
    f = RUN + '/home/.local/state/spee/shortcut'
    saved = lambda: open(f).read().strip() if os.path.exists(f) else ''
    heard = lambda: t.log().count('first sound')

    def works(k, name):
        n = heard()
        d.keys(SUPER, k)
        time.sleep(1.2)
        d.keys(SUPER, LEFTSHIFT, k)
        time.sleep(0.8)
        return check(name, heard() == n + 1)

    t.open()
    t.keys(TAB, TAB, ENTER)
    d.shot('keys-listening')
    t.keys((SUPER, X))
    time.sleep(1.5)
    d.shot('keys-asked')
    d.click(843, 308)
    time.sleep(1.5)
    d.shot('keys-set')
    check('other keys are kept', saved() == '64 120', saved())
    works(X, 'the new keys start a dictation')
    n = heard()
    d.keys(SUPER, Z)
    time.sleep(1)
    check('the old ones do not', heard() == n)
    t.open()
    t.keys(TAB, TAB, ENTER, (SUPER, C))
    time.sleep(1.5)
    d.shot('keys-asked-again')
    t.keys(ESC)
    time.sleep(2)
    d.shot('keys-refused')
    check('saying no changes nothing', saved() == '64 120', saved())
    works(X, 'and the keys from before still work')
    t.restart()
    works(X, 'also after a new start, without a question')


def part_start(d):
    """Quit, and at once started again from the app menu: the window comes each time, and soon."""
    t = Test(d)
    for i in range(4):
        old, n = t.p, t.log().count('after the start')
        subprocess.run([ROOT + '/target/release/spee', '--quit'], env=d.env, timeout=5)
        began = time.time()
        t.p = d.run([ROOT + '/target/release/spee'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
        while t.log().count('after the start') == n and time.time() - began < 10:
            time.sleep(0.01)
        took = time.time() - began
        old.wait(5)
        check('quit and started again', took < 2, f'{took:.2f} s')
        time.sleep(1)
    d.shot('start')


PARTS = {'start': part_start, 'keys': part_keys, 'cross': part_cross, 'mouse': part_mouse, 'look': part_look, 'languages': part_languages, 'scripts': part_scripts}
for n in (sys.argv[1:] or PARTS) if __name__ == "__main__" else ():
    with Desk() as d:
        PARTS[n](d)
if __name__ == "__main__":
    sys.exit(bad > 0)
