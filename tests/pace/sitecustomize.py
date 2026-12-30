"""Loaded by Python in every desktop test. The tests wait for apps with fixed times that suit a normal computer. On a slow
one (or one whose processor is held back) the waits grow with it, but not while the recording plays: that has its own pace."""
import os, subprocess, time

_sleep, _popen = time.sleep, subprocess.Popen.__init__
_playing = []


def _pace():
    t = time.process_time()
    for _ in range(1_000_000): pass
    # About 0.02 s on a normal computer.
    return min(4.0, max(1.0, (time.process_time() - t) / 0.03))


PACE = float(os.environ.get('SPEE_PACE') or _pace())
os.environ['SPEE_PACE'] = f'{PACE:.1f}'


def _start(self, args, *a, **k):
    _popen(self, args, *a, **k)
    if 'paplay' in args and 'pkill' not in args: _playing.append(self)


def _wait(s):
    playing = any(p.poll() is None for p in _playing)
    _sleep(s if playing or s < 0.5 or s > 6 else s * PACE)


subprocess.Popen.__init__, time.sleep = _start, _wait
