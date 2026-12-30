"""Checks an unpacked app the way iOS does before it installs it. Written from Apple's formats, not from RubyStore's
signer, so the two cannot share a mistake. Raises Refused with the kind of words installd uses."""
import os, tempfile, struct, hashlib, plistlib, datetime, stat, re
from asn1crypto import cms, x509 as ax
from cryptography import x509
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding

class Refused(Exception):
    def __init__(self, kind, why): super().__init__(f'{kind}: {why}'); self.kind, self.why = kind, why
def bad(why, kind='ApplicationVerificationFailed'): raise Refused(kind, why)
be = lambda b, o: struct.unpack_from('>I', b, o)[0]; le = lambda b, o: struct.unpack_from('<I', b, o)[0]; le64 = lambda b, o: struct.unpack_from('<Q', b, o)[0]

def der_value(b, p):
    """The DER form of entitlements back to Python values."""
    tag = b[p]; n = b[p + 1]; p += 2
    if n & 0x80: k = n & 0x7f; n = int.from_bytes(b[p:p + k], 'big'); p += k
    e = p + n; c = b[p:e]
    if tag == 1: return c != b'\0', e
    if tag == 2: return int.from_bytes(c, 'big', signed=True), e
    if tag == 0x0c: return c.decode(), e
    if tag == 4: return bytes(c), e
    if tag == 0x30:
        out = []
        while p < e: v, p = der_value(b, p); out.append(v)
        return out, e
    if tag in (0x31, 0xb0):
        out = {}; last = None
        while p < e:
            pair, p = der_value(b, p); assert len(pair) == 2, 'pair'; assert last is None or pair[0].encode() > last.encode(), 'keys not sorted'; last = pair[0]; out[pair[0]] = pair[1]
        return out, e
    raise AssertionError(f'tag {tag:#x}')
def ents_der(b):
    assert b[0] == 0x70, 'wrapper'; n = b[1]; p = 2
    if n & 0x80: k = n & 0x7f; p += k
    v, p = der_value(b, p); assert v == 1, 'version'; d, p = der_value(b, p); assert p == len(b), 'trailing'; return d

def is_macho(p):
    with open(p, 'rb') as f: h = f.read(8)
    return len(h) == 8 and (le(h, 0) in (0xfeedface, 0xfeedfacf) or (be(h, 0) in (0xcafebabe, 0xcafebabf) and 0 < be(h, 4) < 20))

def macho(path, leaf_ok, info=None, res=None):
    """One program: its signature covers every byte, by a certificate that is allowed. Returns what it says."""
    n = os.path.basename(path); b = open(path, 'rb').read()
    if be(b, 0) == 0xcafebabe:   # one signature per version, all from the same signer
        k = be(b, 4); out = None; end = 0
        for i in range(k):
            ct, sub, off, ln, al = struct.unpack_from('>5I', b, 8 + 20 * i); assert ct == 0x100000c and off % 0x4000 == 0 and al == 14 and off >= end, f'{n}: slice {i} placement'; end = off + ln
            assert struct.unpack_from('<I', b, off + 8)[0] & 0xffffff == sub & 0xffffff, f'{n}: slice {i} kind'; t = tempfile.mktemp(); open(t, 'wb').write(b[off:off + ln]); r = macho(t, leaf_ok, info, res); os.unlink(t); out = out or dict(r, path=path, slices=[]); assert (r['ident'], r['ents'], r['dylibs']) == (out['ident'], out['ents'], out['dylibs']), f'{n}: versions differ'; out['slices'].append(sub)
        assert end == len(b), f'{n}: trailing data'; return out
    if le(b, 0) != 0xfeedfacf: bad(f'{n}: not 64-bit')
    p = 32; sig = linked = None; dylibs = []; seg_end = 0; enc = 0; build = None
    for _ in range(le(b, 16)):
        c, s = le(b, p), le(b, p + 4); assert s >= 8 and s % 8 == 0 or c == 0x1d, f'{n}: load command size'
        if c == 0x1d: sig = (le(b, p + 8), le(b, p + 12))
        if c == 0x19:
            name = b[p + 8:p + 24].rstrip(b'\0'); vm, vs, fo, fs = le64(b, p + 24), le64(b, p + 32), le64(b, p + 40), le64(b, p + 48)
            if name == b'__LINKEDIT': linked = (fo, fs, vs)
            if fs > ((vs + 0x3fff) & ~0x3fff): bad(f'{n}: segment {name} bigger in the file than in memory')
            seg_end = max(seg_end, fo + fs)
        if c & 0x7fffffff in (0xc, 0x18, 0x1f): o = p + le(b, p + 8); dylibs.append(b[o:b.index(b'\0', o)].decode())
        if c in (0x21, 0x2c): enc = le(b, p + 16)
        if c == 0x32: build = (le(b, p + 8), le(b, p + 12), le(b, p + 16))
        p += s
    assert p == 32 + le(b, 20), f'{n}: sizeofcmds'
    if enc: bad(f'{n}: encrypted')
    if not sig: bad(f'{n}: 0xe800801c (No code signature found.)')
    if sig[0] + sig[1] != len(b) or linked[0] + linked[1] != len(b): bad(f'{n}: signature is not the end of the file')
    s = b[sig[0]:]; assert be(s, 0) == 0xfade0cc0, 'superblob'; blobs = {be(s, 12 + 8 * i): s[be(s, 16 + 8 * i):be(s, 16 + 8 * i) + be(s, be(s, 16 + 8 * i) + 4)] for i in range(be(s, 8))}
    cd = blobs[0]; assert be(cd, 0) == 0xfade0c02 and be(cd, 8) >= 0x20400, 'code directory'
    hoff, ioff, ns, nc, limit = be(cd, 16), be(cd, 20), be(cd, 24), be(cd, 28), be(cd, 32); assert (cd[36], cd[37], cd[39]) == (32, 2, 12), 'hash kind'
    if limit != sig[0]: bad(f'{n}: code limit'); 
    if nc != (limit + 4095) // 4096: bad(f'{n}: page count')
    for i in range(nc):
        if hashlib.sha256(b[i * 4096:min((i + 1) * 4096, limit)]).digest() != cd[hoff + 32 * i:hoff + 32 * i + 32]: bad(f'{n}: page {i} does not match (A signed resource has been added, modified, or deleted.)')
    slot = lambda k: cd[hoff - 32 * k:hoff - 32 * k + 32] if k <= ns else bytes(32); z = bytes(32); H = lambda x: hashlib.sha256(x).digest()
    assert slot(1) == (H(info) if info else z), f'{n}: Info.plist hash'; assert slot(2) == H(blobs[2]), f'{n}: requirements hash'; assert slot(3) == (H(res) if res else z), f'{n}: resources hash'
    ents = None
    if 5 in blobs:
        assert slot(5) == H(blobs[5]) and slot(7) == H(blobs[7]), f'{n}: entitlements hash'; ents = plistlib.loads(blobs[5][8:]); assert be(blobs[7], 0) == 0xfade7172; d = ents_der(blobs[7][8:])
        if d != ents: bad(f'{n}: the two forms of its entitlements differ: {d} / {ents}')
    else: assert slot(5) == z and slot(7) == z
    ident = cd[ioff:cd.index(b'\0', ioff)].decode(); toff = be(cd, 48); team = cd[toff:cd.index(b'\0', toff)].decode(); flags = struct.unpack_from('>Q', cd, 80)[0]
    if le(b, 12) == 2: assert flags & 1, f'{n}: main binary flag'; assert bool(flags & 0x10) == bool(ents and ents.get('get-task-allow')), f'{n}: get-task-allow flag'
    # who signed it
    sd = cms.ContentInfo.load(blobs[0x10000][8:])['content']; si = sd['signer_infos'][0]; at = {a['type'].dotted: a['values'] for a in si['signed_attrs']}
    if at['1.2.840.113549.1.9.4'][0].native != H(cd): bad(f'{n}: signature digest')
    cds = plistlib.loads(at['1.2.840.113635.100.9.1'][0].native if isinstance(at['1.2.840.113635.100.9.1'][0].native, bytes) else at['1.2.840.113635.100.9.1'][0].parsed.native); assert cds['cdhashes'] == [H(cd)[:20]], f'{n}: cdhashes'
    sn = si['sid'].chosen['serial_number'].native; certs = [c.chosen for c in sd['certificates']]; leaf = next(c for c in certs if c.serial_number == sn); der = leaf.dump()
    x509.load_der_x509_certificate(der).public_key().verify(si['signature'].native, si['signed_attrs'].untag().dump(), padding.PKCS1v15(), hashes.SHA256())
    if leaf.subject.native.get('organizational_unit_name') != team: bad(f'{n}: team')
    if len(certs) < 3: bad(f'{n}: certificate chain is incomplete')
    if not leaf_ok(der): bad(f'{n}: signed by a certificate its profile does not list (0xe8008015 A valid provisioning profile for this executable was not found.)')
    return {'ident': ident, 'team': team, 'ents': ents or {}, 'dylibs': dylibs, 'type': le(b, 12), 'build': build, 'cert': der, 'path': path}

def profile(p):
    if not os.path.exists(p): bad('0xe8008015 (A valid provisioning profile for this executable was not found.)')
    b = open(p, 'rb').read(); return plistlib.loads(b[b.index(b'<?xml'):b.index(b'</plist>') + 8])
def allowed(have, want):
    if isinstance(have, list) and isinstance(want, list): return all(any(allowed(h, w) for h in have) for w in want)
    if have == '*' : return True
    if isinstance(have, str) and isinstance(want, list): return all(allowed(have, w) for w in want)
    if isinstance(have, str) and isinstance(want, str): return have == want or (have.endswith('*') and want.startswith(have[:-1]))
    return have == want

def seal(d, exe):
    """_CodeSignature/CodeResources lists exactly what is there."""
    r = plistlib.load(open(f'{d}/_CodeSignature/CodeResources', 'rb')); f2 = dict(r['files2']); f1 = dict(r['files'])
    if any(k.startswith('^[^/]+$') for k in r['rules2']): bad('macOS style seal')
    for root, dirs, files in os.walk(d):
        for f in files + [x for x in dirs if os.path.islink(f'{root}/{x}')]:
            p = f'{root}/{f}'; rel = os.path.relpath(p, d)
            if rel == exe or rel.startswith('_CodeSignature/') or f == '.DS_Store': continue
            e = f2.pop(rel, None)
            if rel in ('Info.plist', 'PkgInfo'): assert e is None, f'{rel} must not be listed'; continue
            if e is None: bad(f'{rel} is not in the seal (A signed resource has been added, modified, or deleted.)')
            if os.path.islink(p): assert e.get('symlink') == os.readlink(p), rel; continue
            b = open(p, 'rb').read()
            if e['hash2'] != hashlib.sha256(b).digest(): bad(f'{rel} changed (A signed resource has been added, modified, or deleted.)')
            v = f1.get(rel); v = v['hash'] if isinstance(v, dict) else v; assert v == hashlib.sha1(b).digest(), f'{rel} (old hash)'
    if f2: bad(f'sealed but missing: {list(f2)[:3]}')

def app(d, udid, os_ver, now=None, parent=None):
    """The whole app. Returns its facts."""
    now = now or datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None); ib = open(f'{d}/Info.plist', 'rb').read(); info = plistlib.loads(ib); exe = info['CFBundleExecutable']; bid = info['CFBundleIdentifier']; prof = profile(f'{d}/embedded.mobileprovision')
    if not re.fullmatch(r'[A-Za-z0-9.\-]+', bid): bad(f'bundle ID {bid!r}', 'MissingBundleIdentifier')
    v = lambda s: [int(x) for x in str(s).split('.')]
    if v(info.get('MinimumOSVersion', '1.0')) > v(os_ver): bad(f"{bid} requires a newer version of iOS", 'DeviceOSVersionTooLow')
    if prof['ExpirationDate'] < now: bad('0xe8008011 (This provisioning profile has expired.)')
    if not prof.get('ProvisionsAllDevices') and udid not in prof.get('ProvisionedDevices', []): bad('0xe8008012 (This provisioning profile cannot be installed on this device.)')
    ok = lambda der: der in prof['DeveloperCertificates']; res = open(f'{d}/_CodeSignature/CodeResources', 'rb').read(); m = macho(f'{d}/{exe}', ok, ib, res); assert m['ident'] == bid, f"ident {m['ident']} / {bid}"; seal(d, exe)
    pe = prof['Entitlements']; e = m['ents']
    for k, x in e.items():
        if k not in pe: bad(f'0xe8008016 (The executable was signed with invalid entitlements.) {k}')
        if not allowed(pe[k], x): bad(f'0xe8008016 (The executable was signed with invalid entitlements.) {k}={x}')
        if '*' in str(x) and k != 'keychain-access-groups': bad(f'0xe8008016 wildcard left in {k}')
    ai = e.get('application-identifier', ''); 
    if not ai or ai.endswith('*'): bad('application-identifier')
    if parent and not bid.startswith(parent + '.'): bad(f'{bid} is not prefixed by {parent}', 'AppexBundleIDNotPrefixed')
    out = {'bundle': bid, 'name': info.get('CFBundleDisplayName') or info.get('CFBundleName') or exe, 'version': info.get('CFBundleShortVersionString', ''), 'info': info, 'ents': e, 'prof': prof, 'main': m, 'appex': [], 'libs': {}}
    if 'UISupportedDevices' in info: bad('UISupportedDevices left in')
    for root, dirs, files in os.walk(d):
        for x in list(dirs):
            p = f'{root}/{x}'
            if x.endswith('.appex'): out['appex'].append(app(p, udid, os_ver, now, bid)); dirs.remove(x)
            elif x.endswith('.framework') and os.path.exists(f'{p}/Info.plist'):
                fb = open(f'{p}/Info.plist', 'rb').read(); fi = plistlib.loads(fb); fx = fi.get('CFBundleExecutable')
                if fx and os.path.exists(f'{p}/{fx}') and is_macho(f'{p}/{fx}'): out['libs'][x] = macho(f'{p}/{fx}', ok, fb, open(f'{p}/_CodeSignature/CodeResources', 'rb').read()); seal(p, fx); assert not out['libs'][x]['ents'], 'framework with entitlements'
        for f in files:
            p = f'{root}/{f}'
            if os.path.islink(p) or os.path.relpath(p, d) == exe or '.framework/' in os.path.relpath(p, d): continue
            if is_macho(p): out['libs'][f] = macho(p, ok); assert not out['libs'][f]['ents']
    # everything the program links must really be there
    for lib in [m] + list(out['libs'].values()):
        for dl in lib['dylibs']:
            if dl.startswith('@executable_path/'): t = os.path.normpath(f'{d}/{dl[17:]}')
            elif dl.startswith('@rpath/'): t = f'{d}/Frameworks/{dl[7:]}'
            elif dl.startswith(('/usr/lib/', '/System/')): continue
            else: bad(f"{os.path.basename(lib['path'])} links {dl}")
            if not os.path.exists(t): bad(f"{os.path.basename(lib['path'])} links {dl}, which is missing")
    return out
