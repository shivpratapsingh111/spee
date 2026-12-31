#!/usr/bin/env python3
"""Dictation into a browser and a terminal, the Cancel button, and typing after Spee is killed mid-dictation."""
from desk import *
import http.server, threading

value = ['']


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.send_header('Content-Type', 'text/html'); self.end_headers()
        self.wfile.write(b'<textarea id=t autofocus rows=8 cols=70></textarea><script>t.oninput=()=>fetch("/",{method:"POST",body:t.value})</script>')

    def do_POST(self):
        value[0] = self.rfile.read(int(self.headers['Content-Length'])).decode(); self.send_response(204); self.end_headers()

    def log_message(self, *_):
        pass


web = http.server.HTTPServer(('127.0.0.1', 0), Page)
threading.Thread(target=web.serve_forever, daemon=True).start()
bad = 0


def check(name, ok, note=''):
    global bad
    bad += not ok
    print('ok  ' if ok else 'FAIL', name, note, flush=True)


def whole(s):
    return s.startswith('And so my fellow Americans') and s.endswith('for your country. ')


with Desk() as d:
    d.mic()
    spee = d.run([ROOT + '/target/release/spee', '--background'], 'spee', SPEE_DEBUG='1', SPEE_MODELS=ROOT + '/models')
    wait(lambda: 'ibus' in open(RUN + '/spee.log').read(), 10, 'Spee')
    time.sleep(2)
    d.allow()
    wait(lambda: 'shortcuts:' in open(RUN + '/spee.log').read(), 5, 'the shortcut')

    def dictate():
        d.keys(SUPER, Z)
        time.sleep(0.7)
        d.say('jfk.wav').wait()
        d.keys(SUPER, Z)  # a second tap finishes at once
        time.sleep(0.8)

    # Nothing to type into: the text must end up on the clipboard, with a message.
    dictate()
    d.shot('no-field')
    out = RUN + '/term.txt'
    d.run(['terminator', '-u', '-e', f'cat > {out}'], 'terminal')
    time.sleep(3)
    d.keys(LEFTCTRL, LEFTSHIFT, 47)
    time.sleep(0.4)
    d.keys(ENTER)
    time.sleep(0.3)
    got = open(out).read()
    check('no field: on the clipboard', whole(got.rstrip('\n') + ' '), repr(got))

    dictate()
    d.keys(ENTER)
    time.sleep(0.3)
    got = open(out).read()[len(got):]
    check('terminal', whole(got.rstrip('\n')), repr(got))

    url = f'http://127.0.0.1:{web.server_port}/'
    os.makedirs(RUN + '/ff', exist_ok=True)
    open(RUN + '/ff/user.js', 'w').write('user_pref("datareporting.policy.dataSubmissionEnabled", false);user_pref("browser.aboutwelcome.enabled", false);')
    b = d.run(['firefox-esr', '--no-remote', '--profile', RUN + '/ff', url], 'firefox')
    time.sleep(5)
    dictate()
    check('Firefox', whole(value[0]), repr(value[0]))
    d.end(b)
    value[0] = ''

    d.run(['google-chrome', '--user-data-dir=' + RUN + '/chrome', '--no-first-run', '--no-default-browser-check', '--password-store=basic',
           '--ozone-platform=wayland', url], 'chrome')
    time.sleep(3.5)
    dictate()
    check('Chrome', whole(value[0]), repr(value[0]))

    before = value[0]
    d.keys(SUPER, Z); d.say('jfk.wav'); time.sleep(4)
    d.click(662, 756); time.sleep(0.7)
    check('Cancel button', value[0] == before, repr(value[0][len(before):]))

    d.keys(SUPER, Z); d.say('jfk.wav'); time.sleep(3)
    os.kill(worker(spee), signal.SIGKILL); time.sleep(0.7)
    d.keys(45); time.sleep(0.5)
    check('keyboard works after a crash', value[0].endswith('x'), repr(value[0][len(before):]))
sys.exit(bad > 0)
