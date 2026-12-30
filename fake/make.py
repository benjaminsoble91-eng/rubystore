"""Sample apps, tweaks, certificates and a source to test with. Everything is made here; nothing is anyone's real app."""
import os, sys, plistlib, zipfile, struct, zlib, subprocess, shutil, datetime, io, tarfile, gzip, lzma, json
from cryptography import x509
from cryptography.x509.oid import NameOID, AuthorityInformationAccessOID
from cryptography.hazmat.primitives import hashes, serialization as se
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.hazmat.primitives.serialization import pkcs12
import re
H = os.path.dirname(os.path.abspath(__file__)); A = f'{H}/apps'; O = sys.argv[1] if len(sys.argv) > 1 else '/tmp/ruby/web'; SIGN = '/home/claude/work/sigtest/newtest'
os.makedirs(O, exist_ok=True); UDID = '00008150-001A2B3C4D5E801E'; TEAM = 'K7P2XQ94TD'; NOW = datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None, microsecond=0)
def png(w, rgb, crushed=False):
    r, g, b = rgb; row = (bytes([b, g, r, 255]) if crushed else bytes([r, g, b, 255])) * w; raw = b''.join(b'\0' + row for _ in range(w)); ch = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    if crushed: c = zlib.compressobj(9, zlib.DEFLATED, -15); z = c.compress(raw) + c.flush(); return b'\x89PNG\r\n\x1a\n' + ch(b'CgBI', b'\x50\0\x20\x02') + ch(b'IHDR', struct.pack('>IIBBBBB', w, w, 8, 6, 0, 0, 0)) + ch(b'IDAT', z) + ch(b'IEND', b'')
    return b'\x89PNG\r\n\x1a\n' + ch(b'IHDR', struct.pack('>IIBBBBB', w, w, 8, 6, 0, 0, 0)) + ch(b'IDAT', zlib.compress(raw)) + ch(b'IEND', b'')
def tree(d, files):
    for n, v in files.items(): p = f'{d}/{n}'; os.makedirs(os.path.dirname(p), exist_ok=True); open(p, 'wb').write(v if isinstance(v, bytes) else plistlib.dumps(v, fmt=plistlib.FMT_BINARY)); os.chmod(p, 0o755 if v[:4] == b'\xcf\xfa\xed\xfe' else 0o644) if isinstance(v, bytes) else None
F = lambda n: open(f'{A}/{n}', 'rb').read()
def app(name, bundle, ver, ents, rgb, exts=(), kit=True, min_os='14.0', watch=False, extra=None, big=0, out=None, encrypted=False):
    w = f'/tmp/ruby/mk/{name}'; shutil.rmtree(w, ignore_errors=True); d = f'{w}/Payload/{name}.app'; exe = name.replace(' ', '')
    info = {'CFBundleIdentifier': bundle, 'CFBundleExecutable': exe, 'CFBundleName': name, 'CFBundleDisplayName': name, 'CFBundleShortVersionString': ver, 'CFBundleVersion': '100', 'MinimumOSVersion': min_os, 'CFBundlePackageType': 'APPL', 'UIDeviceFamily': [1, 2], 'UISupportedDevices': ['iPhone15,2'], 'CFBundleIcons': {'CFBundlePrimaryIcon': {'CFBundleIconFiles': ['AppIcon60x60'], 'CFBundleIconName': 'AppIcon'}}, 'CFBundleURLTypes': [{'CFBundleURLName': 'x', 'CFBundleURLSchemes': [exe.lower()]}], 'UILaunchScreen': {}}
    info.update(extra or {}); files = {'Info.plist': info, exe: F('main'), 'PkgInfo': b'APPL????', 'AppIcon60x60@2x.png': png(120, rgb, True), 'AppIcon60x60@3x.png': png(180, rgb, True), 'Assets/data.json': b'{"hello": 1}', 'en.lproj/InfoPlist.strings': {'CFBundleDisplayName': name + ' EN', 'NSCameraUsageDescription': 'x'}, 'de.lproj/InfoPlist.strings': f'"CFBundleDisplayName" = "{name} DE";\n"Other" = "y";\n'.encode('utf-16'), 'SC_Info/x.sinf': b'junk'}
    if kit: files['Frameworks/Kit.framework/Kit'] = F('kit'); files['Frameworks/Kit.framework/Info.plist'] = {'CFBundleExecutable': 'Kit', 'CFBundleIdentifier': bundle + '.kit', 'CFBundlePackageType': 'FMWK', 'MinimumOSVersion': min_os}
    if big: files['big.bin'] = os.urandom(big)
    for e in exts: files[f'PlugIns/{e}.appex/{e}'] = F('ext'); files[f'PlugIns/{e}.appex/Info.plist'] = {'CFBundleExecutable': e, 'CFBundleIdentifier': f'{bundle}.{e}', 'CFBundlePackageType': 'XPC!', 'CFBundleShortVersionString': ver, 'CFBundleVersion': '100', 'MinimumOSVersion': min_os, 'NSExtension': {'NSExtensionPointIdentifier': 'com.apple.widgetkit-extension'}}
    if watch: files['Watch/W.app/W'] = F('ext'); files['Watch/W.app/Info.plist'] = {'CFBundleExecutable': 'W', 'CFBundleIdentifier': bundle + '.watch', 'WKCompanionAppBundleIdentifier': bundle, 'MinimumOSVersion': '9.0'}
    tree(d, files); os.chmod(f'{d}/{exe}', 0o755); os.symlink('data.json', f'{d}/Assets/link.json'); open('/tmp/ruby/e.plist', 'wb').write(plistlib.dumps(ents)); subprocess.run([SIGN, d, f'{A}/cert.der', f'{A}/key.pem', '/tmp/ruby/e.plist'], check=True, stdout=subprocess.DEVNULL)
    if encrypted: enc(f'{d}/{exe}')
    p = f'{O}/{out or name.replace(" ", "-") + "-" + ver}.ipa'
    if os.path.exists(p): os.remove(p)
    subprocess.run(['zip', '-qry', p, 'Payload'], cwd=w, check=True); return p
def enc(p):   # an LC_ENCRYPTION_INFO_64 that says "still locked"
    b = bytearray(open(p, 'rb').read()); n, sz = struct.unpack_from('<II', b, 16); e = 32 + sz; b[e:e + 24] = struct.pack('<IIIIII', 0x2c, 24, 16384, 16384, 1, 0); struct.pack_into('<II', b, 16, n + 1, sz + 24); open(p, 'wb').write(b)
def old(t, b, extra=None): d = {'application-identifier': f'AAAAA11111.{b}', 'com.apple.developer.team-identifier': 'AAAAA11111', 'keychain-access-groups': [f'AAAAA11111.{b}'], 'get-task-allow': False}; d.update(extra or {}); return d

def ca():
    src = open(f'{H}/../csign/apple_certs.h').read().replace('\\n', '\n'); cs = [x509.load_pem_x509_certificate(p.encode()) for p in re.findall(r'-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----', src, re.S)]; return next(c for c in cs if 'OU=G3' in c.subject.rfc4514_string() and 'Relations' in c.subject.rfc4514_string())
def cert(cn, team, org, days, key, akey, serial=None):
    n = x509.Name([x509.NameAttribute(NameOID.USER_ID, 'U'), x509.NameAttribute(NameOID.COMMON_NAME, cn), x509.NameAttribute(NameOID.ORGANIZATIONAL_UNIT_NAME, team), x509.NameAttribute(NameOID.ORGANIZATION_NAME, org), x509.NameAttribute(NameOID.COUNTRY_NAME, 'US')])
    return x509.CertificateBuilder().subject_name(n).issuer_name(ca().subject).public_key(key.public_key() if hasattr(key, 'public_key') else key).serial_number(serial or x509.random_serial_number()).not_valid_before(NOW - datetime.timedelta(days=30)).not_valid_after(NOW + datetime.timedelta(days=days)).add_extension(x509.AuthorityInformationAccess([x509.AccessDescription(AuthorityInformationAccessOID.OCSP, x509.UniformResourceIdentifier('http://ocsp.apple.com/ocsp03-wwdrg301'))]), False).sign(akey, hashes.SHA256())
def mobileprovision(name, team, team_name, appid, ents, certs, days, devices=None, all_dev=False, free=False):
    e = {'application-identifier': f'{team}.{appid}', 'com.apple.developer.team-identifier': team, 'keychain-access-groups': [f'{team}.*', 'com.apple.token'] if not free else [f'{team}.*'], 'get-task-allow': free}; e.update(ents)
    d = {'AppIDName': name, 'ApplicationIdentifierPrefix': [team], 'CreationDate': NOW, 'Platform': ['iOS'], 'DeveloperCertificates': [c.public_bytes(se.Encoding.DER) for c in certs], 'Entitlements': e, 'ExpirationDate': NOW + datetime.timedelta(days=days), 'Name': name, 'TeamIdentifier': [team], 'TeamName': team_name, 'TimeToLive': days, 'UUID': os.urandom(16).hex(), 'Version': 1}
    if all_dev: d['ProvisionsAllDevices'] = True
    elif devices: d['ProvisionedDevices'] = devices
    if free: d['LocalProvision'] = True
    return b'\x30\x82\x20\x00\x06\x09CMS-head' + plistlib.dumps(d) + b'CMS-tail'

if __name__ == '__main__':
    g = 'group.com.meadowlark.reader'
    app('Meadow', 'com.meadowlark.reader', '3.2', old('', 'com.meadowlark.reader', {'com.apple.security.application-groups': [g], 'keychain-access-groups': ['AAAAA11111.com.meadowlark.reader', 'AAAAA11111.shared'], 'com.apple.developer.icloud-container-identifiers': ['iCloud.x']}), (124, 180, 92), ['Widget'])
    app('Meadow', 'com.meadowlark.reader', '3.3', old('', 'com.meadowlark.reader', {'com.apple.security.application-groups': [g]}), (124, 190, 92), ['Widget'])
    app('Pocket Arcade', 'org.pocketarcade.emu', '1.9.4', old('', 'org.pocketarcade.emu', {'com.apple.developer.kernel.increased-memory-limit': True}), (90, 80, 200), kit=False, big=3_000_000)
    app('Lantern', 'dev.lantern.files', '5.1', old('', 'dev.lantern.files'), (240, 170, 60), ['Share', 'Thumbs', 'Actions'], watch=True); app('Tidepool', 'net.tidepool.music', '7.0.1', old('', 'net.tidepool.music'), (40, 140, 170), ['Widget'])
    app('Kite Notes', 'app.kite.notes', '2.4', old('', 'app.kite.notes'), (200, 60, 90)); app('Too New', 'x.toonew', '1.0', old('', 'x.toonew'), (0, 0, 0), min_os='99.0'); app('Locked', 'x.locked', '1.0', old('', 'x.locked'), (9, 9, 9), encrypted=True)
    app('RubyStore', 'com.mymculture.rubystore', '1.1', old('', 'com.mymculture.rubystore'), (163, 0, 48), kit=False)
    zipfile.ZipFile(f'{O}/wrapped.zip', 'w').write(f'{O}/Kite-Notes-2.4.ipa', 'stuff/Kite.ipa'); open(f'{O}/page.ipa', 'w').write('<!DOCTYPE html><html>no</html>')
    # tweaks: a plain library that needs the hook library, and packages of each compression
    tw = '/tmp/ruby/mk/tw'; shutil.rmtree(tw, ignore_errors=True); os.makedirs(tw); open(f'{tw}/s.m', 'w').write('#import <Foundation/Foundation.h>\nextern void MSHookMessageEx(Class,SEL,IMP,IMP*); static id d(id s, SEL c){return @"x";} __attribute__((constructor)) static void go(void){ MSHookMessageEx([NSObject class], @selector(description), (IMP)d, 0); }')
    sdk = '/home/claude/tc/sdks/iPhoneOS16.5.sdk'; cc = ['clang', '-target', 'arm64-apple-ios13.0', '-isysroot', sdk, '-fuse-ld=lld', '-fobjc-arc', '-w', '-dynamiclib']; sub = f'{tw}/CydiaSubstrate'; subprocess.run(cc + ['-install_name', '/Library/Frameworks/CydiaSubstrate.framework/CydiaSubstrate', '-o', sub, f'{H}/../ios/support/RubyHook.m', '-framework', 'Foundation'], check=True)
    subprocess.run(cc + ['-install_name', '/Library/MobileSubstrate/DynamicLibraries/SaveSync.dylib', '-o', f'{O}/SaveSync.dylib', f'{tw}/s.m', sub, '-framework', 'Foundation'], check=True)
    def deb(n, comp):
        t = io.BytesIO(); tf = tarfile.open(fileobj=t, mode='w'); base = './var/jb/' if comp == 'xz' else './'
        def add(p, b): i = tarfile.TarInfo(p); i.size = len(b); i.mode = 0o755; tf.addfile(i, io.BytesIO(b))
        add(base + 'Library/MobileSubstrate/DynamicLibraries/SaveSync.dylib', open(f'{O}/SaveSync.dylib', 'rb').read()); add(base + 'Library/MobileSubstrate/DynamicLibraries/SaveSync.plist', b'{}'); add(base + 'Library/Application Support/SaveSync.bundle/Info.plist', plistlib.dumps({'a': 1})); add(base + 'Library/PreferenceBundles/P.bundle/P', b'no'); tf.close(); d = t.getvalue()
        d, ext = {'gz': (gzip.compress(d), 'gz'), 'xz': (lzma.compress(d), 'xz'), 'lzma': (lzma.compress(d, format=lzma.FORMAT_ALONE), 'lzma'), 'zst': (subprocess.run(['zstd', '-c'], input=d, stdout=subprocess.PIPE).stdout if shutil.which('zstd') else b'', 'zst')}[comp]
        if not d: return
        ar = b'!<arch>\n'
        for nm, c in (('debian-binary', b'2.0\n'), ('control.tar.gz', gzip.compress(b'\0' * 1024)), (f'data.tar.{ext}', d)): ar += f'{nm:<16}{0:<12}{0:<6}{0:<6}{"100644":<8}{len(c):<10}`\n'.encode() + c + (b'\n' if len(c) & 1 else b'')
        open(f'{O}/{n}', 'wb').write(ar)
    for c in ('gz', 'xz', 'lzma', 'zst'): deb(f'savesync-{c}.deb', c)
    # certificates
    ck = rsa.generate_private_key(65537, 2048); open(f'{O}/ca.key', 'wb').write(ck.private_bytes(se.Encoding.PEM, se.PrivateFormat.PKCS8, se.NoEncryption())); mk = lambda f, cn, team, org, pw, appid, ents, days=287, **k: (lambda key: (lambda c: (open(f'{O}/{f}.p12', 'wb').write(pkcs12.serialize_key_and_certificates(cn.encode(), key, c, None, se.BestAvailableEncryption(pw.encode()) if pw else se.NoEncryption())), open(f'{O}/{f}.mobileprovision', 'wb').write(mobileprovision(f, team, org, appid, ents, [c], days, **k)), c))(cert(cn, team, org, days, key, ck)))(rsa.generate_private_key(65537, 2048))
    more = {'aps-environment': 'production', 'com.apple.developer.networking.networkextension': ['packet-tunnel-provider'], 'com.apple.developer.kernel.increased-memory-limit': True, 'com.apple.developer.associated-domains': '*'}
    mk('Northwind', 'iPhone Distribution: Northwind Trading Co.', '8WQ4LM2R7Z', 'Northwind Trading Co.', 'sesame', '*', more, all_dev=True); mk('Revoked', 'iPhone Distribution: Gone Ltd', 'REV0KED999', 'Gone Ltd', '1', '*', {}, all_dev=True); mk('Other', 'Apple Development: Someone (X)', 'OTHERTEAM1', 'Someone', '1', '*', {'get-task-allow': True}, devices=['00008110-000000000000AAAA']); mk('Dev', 'Apple Development: Eugene (X)', 'DEVTEAM123', 'Eugene Dev', '', '*', {'get-task-allow': True, 'com.apple.security.application-groups': ['group.shared.dev']}, devices=[UDID])
    z = zipfile.ZipFile(f'{O}/bundle.zip', 'w'); z.write(f'{O}/Northwind.p12', 'cert/Northwind.p12'); z.write(f'{O}/Northwind.mobileprovision', 'cert/Northwind.mobileprovision'); z.writestr('cert/readme.txt', 'Thanks for buying!\nPassword: sesame\n'); z.close()
    sz = lambda f: os.path.getsize(f'{O}/{f}'); u = 'https://orchard.example/'
    ent = lambda name, b, v, f, sub, d, **k: dict({'name': name, 'bundleIdentifier': b, 'developerName': f'The {name} project', 'subtitle': sub, 'localizedDescription': sub + '.\n\nFree and open.', 'iconURL': u + 'icon.png', 'versions': [{'version': v, 'date': d, 'downloadURL': u + f, 'size': sz(f), 'minOSVersion': '14.0', 'localizedDescription': 'Faster search'}], 'screenshotURLs': [u + 'icon.png'], 'appPermissions': {'privacy': {'NSCameraUsageDescription': 'Scans pages'}}}, **k)
    me = ent('Meadow', 'com.meadowlark.reader', '3.2', 'Meadow-3.2.ipa', 'A calm reader for feeds', '2026-11-20'); json.dump({'name': 'Open Orchard', 'identifier': 'x', 'iconURL': u + 'icon.png', 'subtitle': 'Free apps', 'apps': [me, ent('Pocket Arcade', 'org.pocketarcade.emu', '1.9.4', 'Pocket-Arcade-1.9.4.ipa', 'Plays handheld games you own', '2026-10-02'), ent('Tidepool', 'net.tidepool.music', '7.0.1', 'Tidepool-7.0.1.ipa', 'Plays your music', '2026-12-01')]}, open(f'{O}/apps.json', 'w')); open(f'{O}/icon.png', 'wb').write(png(120, (200, 120, 60)))
    print('made', len(os.listdir(O)), 'files in', O)
