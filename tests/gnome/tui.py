#!/usr/bin/env python3
# Like Claude Code's prompt: raw mode, hides the real cursor and draws its own.
import sys,tty,termios,os
o=termios.tcgetattr(0); tty.setraw(0); s=''; hide=sys.argv[1]=='hide'
def draw(): os.write(1,('\x1b[?25l' if hide else '\x1b[?25h').encode()+b'\x1b[2J\x1b[10;1H'+b'-'*60+b'\x1b[12;1H'+b'-'*60+b'\x1b[11;1H> '+s.encode()+(b'\x1b[7m \x1b[0m\x1b[D' if hide else b''))
draw()
while True:
    c=os.read(0,4096).decode(errors='replace')
    if '\x03' in c: break
    s+=c.replace('\r','|'); draw(); open(sys.argv[2],'w').write(s)
termios.tcsetattr(0,termios.TCSADRAIN,o)
