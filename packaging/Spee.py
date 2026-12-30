"""Spee's add-on for Sublime Text: shows dictated words in the text while you speak.

Spee puts this file here when you press "Add to Sublime Text" in its window, and removes it with the same button.
It only listens on a socket in your own session's private folder. It never uses the network.
"""
import os
import socket
import threading

import sublime
import sublime_plugin

KEY = 'spee'
PATH = os.path.join(os.environ.get('XDG_RUNTIME_DIR', '/nowhere'), 'spee-sublime')
focus = None  # The text box with the focus, if Sublime Text has it.
server = None


class SpeeFocus(sublime_plugin.EventListener):
    def on_activated(self, view):
        global focus
        focus = view

    def on_deactivated(self, view):
        global focus
        if focus == view:
            focus = None


class SpeeWriteCommand(sublime_plugin.TextCommand):
    """Changes only the part of `text` that differs from the words already there."""

    def run(self, edit, text, space=False):
        v = self.view
        r = v.get_regions(KEY)[0]
        if space and r.b and not v.substr(r.b - 1).isspace():
            r = sublime.Region(r.b + v.insert(edit, r.b, ' '))
        old, same = v.substr(r), 0
        while same < min(len(old), len(text)) and old[same] == text[same]:
            same += 1
        s = v.sel()
        follow = len(s) == 1 and s[0].begin() in (r.a, r.b) and s[0].end() == r.b
        v.replace(edit, sublime.Region(r.a + same, r.b), text[same:])
        end = r.a + len(text)
        if follow:
            s.clear()
            s.add(end)
            v.show(end)
        style = sublime.DRAW_NO_FILL | sublime.DRAW_NO_OUTLINE | sublime.DRAW_SOLID_UNDERLINE
        v.add_regions(KEY, [sublime.Region(r.a, end)], 'text', '', style)


class Dictation:
    """Runs on Sublime Text's main thread. Answers y: the words are here, n: they belong elsewhere, k: the words so far
    were changed by the user and now stay as they are, so send only what follows them."""

    def __init__(self):
        self.view = None
        self.over = False

    def begin(self, view):
        self.view = view
        r = view.sel()[0]
        self.was = self.now = view.substr(r)  # Selected text comes back if the words go away.
        self.count, self.alone = view.change_count(), True
        view.run_command('mark_undo_groups_for_gluing')
        view.add_regions(KEY, [sublime.Region(r.begin(), r.end())])

    def write(self, text, space=False):
        self.alone = self.alone and self.view.change_count() == self.count
        self.view.run_command('spee_write', {'text': text, 'space': space})
        self.now, self.count = text, self.view.change_count()

    def end(self):
        if self.view and self.view.is_valid():
            self.view.erase_regions(KEY)
            if self.alone and self.view.change_count() == self.count:
                self.view.run_command('glue_marked_undo_groups')  # One undo for the whole dictation.
        self.view = None

    def handle(self, kind, text):
        if self.over:
            return 'n'
        v = self.view
        if v and v.is_valid():
            r = v.get_regions(KEY)
            if not r or v.substr(r[0]) != self.now:
                at = r[0].end() if r else v.sel()[0].end() if len(v.sel()) else v.size()
                v.add_regions(KEY, [sublime.Region(at, at)])
                self.was = self.now = ''
                self.alone = False
                self.write('', True)
                return 'k'
            if not text or v != focus:
                self.write(self.was)
                self.end()
        else:
            self.view = None
        if not text or focus is None:
            return 'n'
        if not self.view:
            if focus.is_read_only() or len(focus.sel()) != 1:
                return 'n'
            self.begin(focus)
        self.write(text)
        if kind == 'F':
            self.end()
        return 'y'

    def close(self):
        """Spee is gone. The words stay."""
        self.end()
        self.over = True


def talk(c):
    d, data = Dictation(), b''
    gone = [False]

    def answer(kind, text):
        if kind == 'X':  # Sublime Text was too slow and Spee has put the text in by other means.
            return d.handle('L', '')
        if gone[0]:
            return
        try:
            c.sendall(d.handle(kind, text).encode())
        except OSError:
            pass
        except Exception:
            c.close()
            raise

    while True:
        try:
            more = c.recv(65536)
        except OSError:
            more = b''
        if not more:
            break
        data += more
        while b'\0' in data:
            m, data = data.split(b'\0', 1)
            m = m.decode('utf-8', 'replace')
            if m[:1] == 'X':
                gone[0] = True
            sublime.set_timeout(lambda m=m: answer(m[:1], m[1:]))
    sublime.set_timeout(d.close)


def listen(s):
    while True:
        try:
            c, _ = s.accept()
        except OSError:
            return
        threading.Thread(target=talk, args=(c,), daemon=True).start()


def plugin_loaded():
    global server
    try:
        os.unlink(PATH)
    except OSError:
        pass
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    server.bind(PATH)
    server.listen(2)
    threading.Thread(target=listen, args=(server,), daemon=True).start()


def plugin_unloaded():
    if server:
        try:
            os.unlink(PATH)
            server.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        server.close()
