from lib import *
import zipfile, plistlib, re, urllib.parse, datetime, tempfile
sys.path.insert(0, '/home/claude/ruby/fake'); _a = sys.argv; sys.argv = _a[:1]; import verify, make; sys.argv = _a
UDID = make.UDID
def setup(**k): apple(reset=True, fault=k); restart()
def add(name, pw=None):
    pick(f'{WEB}/{name}.p12', f'{WEB}/{name}.mobileprovision'); r = call('pick', kind='cert')
    if r.get('locked'): r = call('cert.unlock', token=r['locked'], password=pw)
    return r['signer']
def stream(b):
    """Reads the archive front to back without its index, as iOS does while downloading. Every entry must say its size first and be readable by all."""
    import struct, zlib, io
    o = n = 0; seen = {}
    while b[o:o + 4] == b'PK\x03\x04':
        ver, fl, me, t, d, crc, cs, us, nl, el = struct.unpack_from('<HHHHHIIIHH', b, o + 4); name = b[o + 30:o + 30 + nl].decode(); o += 30 + nl + el; assert not fl & 8, f'{name}: size only after the data'; raw = b[o:o + cs]; o += cs; raw = zlib.decompress(raw, -15) if me == 8 else raw; assert len(raw) == us and zlib.crc32(raw) == crc, name; seen[name] = raw; n += 1
    assert b[o:o + 4] == b'PK\x01\x02', f'lost at byte {o} after {n} entries'; z = zipfile.ZipFile(io.BytesIO(b)); assert {i.filename: z.read(i) for i in z.infolist()} == seen
    for i in z.infolist(): m = i.external_attr >> 16; assert m & 0o444 == 0o444 and (m >> 12) in (4, 8, 10), (i.filename, oct(m))
def fetch(entry):
    """Downloads the app RubyStore serves for an install, in two halves, as iOS's installer does."""
    man = urllib.parse.unquote(entry['with']['url'].split('&url=')[1]); m = plistlib.loads(urllib.request.urlopen(F + '/' + man.split('://')[1]).read())['items'][0]; u = m['assets'][0]['url']; assert u.startswith('http://127.0.0.1:'), u
    n = int(urllib.request.urlopen(urllib.request.Request(u, method='HEAD')).headers['Content-Length']); a = urllib.request.urlopen(urllib.request.Request(u, headers={'Range': f'bytes=0-{n // 2 - 1}'})); assert a.status == 206 and a.headers['Content-Range'] == f'bytes 0-{n // 2 - 1}/{n}'; x = a.read(); y = urllib.request.urlopen(urllib.request.Request(u, headers={'Range': f'bytes={n // 2}-'})).read(); assert len(x + y) == n
    stream(x + y); d = tempfile.mkdtemp(prefix='ruby-ota-'); open(d + '/a.ipa', 'wb').write(x + y); subprocess.run(['unzip', '-q', d + '/a.ipa', '-d', d], check=True); return m['metadata'], f'{d}/Payload/' + os.listdir(d + '/Payload')[0]
def signed(lib, signer, **o):
    """Runs an install with a certificate up to iOS's download, checks the app strictly, returns the job and the facts."""
    native(); j = call('install', lib=lib, signer=signer, opts=o)['job']; got = []
    until(lambda x: got.extend(e for e in native()['native'] if e['what'] == 'open.url') or got or next((k for k in x['jobs'] if k['id'] == j and k['status'] == 'failed'), None), 40, 'the installer'); k = next((k for k in state()['jobs'] if k['id'] == j), None)
    if not got: return k, None
    m, d = fetch(got[0]); f = verify.app(d, UDID, '27.3.1'); assert m['bundle-identifier'] == f['bundle'], (m, f['bundle']); f['dir'] = d; return job(j), f
def app(name): pick(f'{WEB}/{name}.ipa'); return call('pick', kind='app')['added'][0]

