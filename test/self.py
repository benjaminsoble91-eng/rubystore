from certlib import *
import struct
def binary(p):
    b = open(p, 'rb').read(); n = struct.unpack('<I', b[16:20])[0]; o = 32; r = {'dylibs': [], 'weak': []}
    for _ in range(n):
        c, s = struct.unpack('<II', b[o:o + 8])
        if c in (0xc, 0x80000018, 0x8000001f): r['weak' if c == 0x80000018 else 'dylibs'].append(b[o + struct.unpack('<I', b[o + 8:o + 12])[0]:o + s].split(b'\0')[0].decode())
        if c == 0x32: r['build'] = struct.unpack('<IIII', b[o + 8:o + 24])
        if c == 0x1d: r['sig'] = struct.unpack('<II', b[o + 8:o + 16])
        o += s
    segs = b.find(b'__text'); r['cmds_end'] = o; r['first_section'] = min(struct.unpack('<I', b[i + 48:i + 52])[0] for i in [k for k in range(32, o) if b[k:k + 7] == b'__text\0']); return r
@test
def package():
    d = tempfile.mkdtemp(); subprocess.run(['unzip', '-q', f'{WEB}/RubyStore-real.ipa', '-d', d], check=True); a = f'{d}/Payload/RubyStore.app'; b = binary(a + '/RubyStore'); print('      ', b); i = plistlib.load(open(a + '/Info.plist', 'rb'))
    for k in [i['CFBundleIcons']['CFBundlePrimaryIcon']] + list(i['CFBundleIcons']['CFBundleAlternateIcons'].values()): assert os.path.exists(f"{a}/{k['CFBundleIconFiles'][0]}@3x.png"), k
@test
def signs_itself_with_a_certificate(): setup(); s = add('Northwind', 'sesame'); l = app('RubyStore-real'); k, f = signed(l, s); assert k['status'] == 'done' and f['bundle'] == 'com.mymculture.rubystore.8WQ4LM2R7Z', k; print('      ', f['libs'].keys(), f['ents'])
@test
def two_dylibs_inside_are_signed_too():
    setup(); s = add('Dev'); l = app('RubyStore-real'); k, f = signed(l, s); assert k['status'] == 'done'; b = binary(f['dir'] + '/support/RubyHook.dylib'); assert 'sig' in b, b
run()
