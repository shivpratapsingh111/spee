#!/usr/bin/env python3
"""Spee's window: it opens, and takes keys. Once on KDE (session.sh) and once on plain X11 (x11.sh)."""
import os, subprocess, time
if os.environ.get('WAYLAND_DISPLAY'):
    from desk import run, shot
    run(['konsole', '-e', 'bash', '-c', 'while :; do ls -l /usr/bin | head -60; sleep 9; done'], 'behind')
    time.sleep(3)
else:
    shot = lambda n: subprocess.run(['import', '-window', 'root', f'/out/{n}.png'])
env = {**os.environ, 'SPEE_DEBUG': '1', 'SPEE_MODELS': '/s/models'}
s = subprocess.Popen(['/s/target/release/spee'], stderr=open('/out/spee.log', 'a'), env=env)
time.sleep(3)
subprocess.run(['/s/target/release/spee'], env=env)
time.sleep(1.5)
shot('window')
for k in ('Tab', 'Return', 'r', 'u', 's', 'Return'):
    subprocess.run(['xdotool', 'key', k])
    time.sleep(0.3)
shot('languages')
f = os.path.expanduser('~/.local/state/spee/language')
print('ok  ' if os.path.exists(f) and open(f).read() == 'ru' else 'FAIL', 'window: keys choose a language', flush=True)
s.terminate()
s.wait(5)
