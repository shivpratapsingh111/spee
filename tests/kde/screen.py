"""The X server dies and comes back: Spee starts again by itself."""
import os, subprocess, sys, time
s = subprocess.Popen(['/s/target/release/spee', '--background'], stderr=open('/out/spee.log', 'a'), env={**os.environ, 'SPEE_DEBUG': '1', 'SPEE_MODELS': '/s/models'}); time.sleep(2.5)
subprocess.run(['pkill', '-9', 'Xvfb']); time.sleep(1)
subprocess.Popen(['Xvfb', ':7', '-screen', '0', '1280x800x24'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); time.sleep(3)
subprocess.Popen(['xfwm4'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); time.sleep(1)
subprocess.Popen(['xterm', '-e', 'bash', '-c', 'cat > /tmp/x.txt']); time.sleep(1.5)
key = lambda k: subprocess.run(['xdotool', 'key', k])
key('super+z'); time.sleep(0.4); subprocess.run(['paplay', '-d', 'voice', '/f/jfk.wav']); key('super+z'); time.sleep(1.5); key('Return'); time.sleep(0.4)
got = open('/tmp/x.txt').read(); ok = got.strip().endswith('for your country.')
print('ok  ' if ok else 'FAIL', 'the screen server ended: Spee is back', repr(got)); s.terminate(); s.wait(5); sys.exit(not ok)
