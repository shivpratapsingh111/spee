"""The same plain X11 desktop, with IBus running: words in the field."""
import os, subprocess, time
os.environ.update(GTK_IM_MODULE='ibus', QT_IM_MODULE='ibus', XMODIFIERS='@im=ibus')
i = subprocess.Popen(['ibus-daemon', '--xim', '--panel=disable'], stdout=open('/out/ibus.log', 'w'), stderr=subprocess.STDOUT)
time.sleep(1.5)
src = open('/t/plain.py').read()
# While the shortcut is held, X11 takes the focus from the app, so there the caption shows the words.
exec(src.replace("sys.exit(bad > 0)", "check('tapped: live words in the field', 'live words' in read('/out/spee.log'))\nsys.exit(bad > 0)"))
