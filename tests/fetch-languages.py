#!/usr/bin/env python3
"""Fetches what the language tests need, about 2.5 GB with the unpacked models, into tests/run: models, and three sentences in every
language that is among the public FLEURS recordings (CC BY 4.0, Google)."""
import concurrent.futures as cf, gzip, os, tarfile, urllib.request

RUN = os.path.dirname(os.path.abspath(__file__)) + '/run/'
MODELS = 'https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/'
SPEECH = 'https://huggingface.co/datasets/google/fleurs/resolve/main/data/'


def model(n):
    f = RUN + 'languages/' + n + '.tzf'
    if not os.path.exists(f + '.gz'):
        b = urllib.request.urlopen(MODELS + n + '.tzf.gz', timeout=30).read()
        open(f + '.gz', 'wb').write(b)
    if not os.path.exists(f):
        open(f, 'wb').write(gzip.decompress(open(f + '.gz', 'rb').read()))


def speech(l):
    d = RUN + 'samples/' + l
    if os.path.exists(d + '-2.txt'):
        return
    rows = [r.split('\t') for r in urllib.request.urlopen(SPEECH + l + '/dev.tsv', timeout=30).read().decode().split('\n')]
    said = {r[1]: r[2] for r in rows if len(r) > 4}
    k = 0
    with tarfile.open(fileobj=urllib.request.urlopen(SPEECH + l + '/audio/dev.tar.gz', timeout=30), mode='r|gz') as t:
        for m in t:
            n = os.path.basename(m.name)
            if m.isfile() and n in said and k < 3:
                open(f'{d}-{k}.wav', 'wb').write(t.extractfile(m).read())
                open(f'{d}-{k}.txt', 'w').write(said[n])
                k += 1
            if k == 3:
                return


os.makedirs(RUN + 'languages', exist_ok=True)
os.makedirs(RUN + 'samples', exist_ok=True)
with cf.ThreadPoolExecutor(4) as ex:
    table = [l.rstrip('\n').split('\t') for l in open(os.path.dirname(os.path.abspath(__file__)) + '/../languages.tsv')]
    list(ex.map(model, sorted(r[0] for r in table if len(r) == 3)))
    list(ex.map(speech, [l.split()[0] for l in open(os.path.dirname(os.path.abspath(__file__)) + '/samples.txt')]))
