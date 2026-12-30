"""A pretend internet for tests: Apple's sign-in as it behaves since December 2026, the developer services with a free
account's limits, the helper servers, a certificate check, an app source, and the install-list service."""
import base64, datetime, hashlib, hmac, http.server, json, os, plistlib, struct, sys, threading, time, urllib.parse, urllib.request, uuid
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization as se
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.x509 import ocsp
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.argv = sys.argv[:1] + sys.argv[1:]
import make
WEB = os.environ.get('RUBY_WEB', '/tmp/ruby/web'); PORT = int(os.environ.get('RUBY_FAKE_PORT', 8700)); PHONE = os.environ.get('RUBY_PHONE_CTL', 'http://127.0.0.1:8791')
b64 = lambda b: base64.b64encode(b).decode(); N = int('AC6BDB41324A9A9BF166DE5E1389582FAF72B6651987EE07FC3192943DB56050A37329CBB4A099ED8193E0757767A13DD52312AB4B03310DCD7F48A9DA04FD50E8083969EDB767B0CF6095179A163AB3661A05FBD5FAAAE82918A9962F0B93B855F97993EC975EEAA80D740ADBF4FF747359D041D5C33EA71D281E446B14773BCA97B43A23FB801676BD207A436C6481F1D2B9078717461A5B9D32E688F87748544523B524B0D57D5EA77A2775D2ECFA032CFBDBF52FB3786160279004E57AE6AF874E7303CE53299CCC041C7BC308D82A5698F3A8D0C38271AE35F8E9DBFBB694B5C803D89F7AE435DE236D525F54759B65E372FCD68EF20FA7111F9E4AFF73', 16)
H = lambda *p: hashlib.sha256(b''.join(p)).digest(); mb = lambda v: v.to_bytes(max(1, (v.bit_length() + 7) // 8), 'big'); pad = lambda v: v.to_bytes(256, 'big'); I = lambda b: int.from_bytes(b, 'big')
CA = se.load_pem_private_key(open(f'{WEB}/ca.key', 'rb').read(), None)
def fresh():
    def user(email, pw, team, name, free=True, phones=(), devices=True): salt = os.urandom(16); return {'email': email, 'pw': pw, 'salt': salt, 'team': team, 'name': name, 'free': free, 'phones': list(phones), 'devices': devices, 'adsid': f'000-{team}', 'sk': os.urandom(32), 'idms': os.urandom(8).hex(), 'token': os.urandom(8).hex(), 'trusted': set(), 'ended': False, 'udids': [], 'certs': [], 'appids': [], 'groups': {}}
    return {'users': {u['email']: u for u in [user('eugene@example.com', 'hunter2', make.TEAM, 'Eugene', phones=[(3, '(•••) •••-••41')]), user('second@example.com', 'pw2', 'SEC0NDTEAM', 'Second Person', phones=[(1, '(•••) •••-••99')], devices=False), user('dev@example.com', 'pw3', 'PAIDTEAM77', 'Paid Dev', free=False, phones=[(1, '•')])]}, 'machines': {}, 'srp': {}, 'log': [], 'fault': {}, 'revoked': [], 'sent': [], 'days': 7}
W = fresh(); lock = threading.RLock()
def fault(k): return W['fault'].get(k)
def once(k):
    n = W['fault'].get(k, 0)
    if n: W['fault'][k] = n - 1; return True

class S(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    def log_message(self, *a): pass
    def out(self, code, body, ty='text/x-xml-plist', extra=()):
        self.send_response(code); self.send_header('Content-Type', ty); self.send_header('Content-Length', str(len(body)))
        for k, v in extra: self.send_header(k, v)
        self.end_headers(); self.wfile.write(body)
    def pl(self, d, code=200): self.out(code, plistlib.dumps(d))
    def js(self, d, code=200): self.out(code, json.dumps(d).encode(), 'application/json')
    def gs(self, d, ec=0, em='', **st): self.pl({'Response': dict(d, Status=dict({'ec': ec, 'em': em}, **st))})
    def do_GET(self): self.go('GET')
    def do_POST(self): self.go('POST')
    def do_PUT(self): self.go('PUT')
    def do_PATCH(self): self.go('PATCH')
    def go(self, m):
        n = int(self.headers.get('Content-Length', 0)); b = self.rfile.read(n) if n else b''; host, _, path = self.path[1:].partition('/'); q = dict(urllib.parse.parse_qsl(path.partition('?')[2])); path = path.partition('?')[0]
        if not host.startswith('__'): W['log'].append(f'{m} {host}/{path}')
        try:
            if host == '__ctl':
                d = json.loads(b); 
                if d.get('reset'): W.clear(); W.update(fresh())
                W['fault'].update(d.get('fault', {})); 
                if 'days' in d: W['days'] = d['days']
                for e in d.get('end', []): W['users'][e]['ended'] = True; W['users'][e]['token'] = 'x'
                for e, c in d.get('foreign', {}).items(): self.foreign(W['users'][e], c)
                if d.get('dropCerts'): W['users'][d['dropCerts']]['certs'].clear()
                if d.get('fillIds'): u = W['users'][d['fillIds']]; u['appids'] += [{'appIdId': f'F{i}', 'identifier': f'x.{i}', 'name': f'X{i}', 'expirationDate': make.NOW + datetime.timedelta(days=2 + i / 5), 'features': {}, 'made': time.time()} for i in range(10 - len(u['appids']))]
                return self.js({'users': {k: {'certs': len(v['certs']), 'machines': [c['machineName'] for c in v['certs']], 'appids': [a['identifier'] for a in v['appids']], 'udids': v['udids'], 'groups': list(v['groups'])} for k, v in W['users'].items()}, 'log': W['log'][-200:], 'sent': W['sent']})
            if host in ('__itms', '__installed'): r = urllib.request.urlopen(urllib.request.Request(PHONE + '/' + host + ('?' + self.path.partition('?')[2] if '?' in self.path else ''), data=b if m == 'POST' else None), timeout=60); return self.out(200, r.read(), 'application/json')
            if fault('down') and host in fault('down'): return self.out(502, b'bad gateway', 'text/plain')
            if host in ('ani.iloader.app', 'mac-ani.jkcoxson.com', 'ani.sidestore.io', 'ani.sidestore.app'): return self.ani(host, path, b)
            if host == 'gsa.apple.com': return self.gsa(m, path, b)
            if host == 'developerservices2.apple.com': return self.portal(m, path, b)
            if host == 'ocsp.apple.com': return self.ocsp(b)
            if host == 'api.palera.in' and path == 'genPlist': return self.pl({'items': [{'assets': [{'kind': 'software-package', 'url': q['fetchurl']}], 'metadata': {'bundle-identifier': q['bundleid'], 'bundle-version': q['version'], 'kind': 'software', 'title': q['name']}}]})
            f = f'{WEB}/{path}'
            if host == 'raw.githubusercontent.com' and '/rubystore/' in path: f = f'{WEB}/' + path.split('/')[-1]; host = 'orchard.example'
            if host == 'orchard.example' and os.path.isfile(f):
                d = open(f, 'rb').read(); slow = fault('slow')
                if slow:
                    self.send_response(200); self.send_header('Content-Length', str(len(d))); self.end_headers()
                    for i in range(0, len(d), 1 << 17): self.wfile.write(d[i:i + (1 << 17)]); self.wfile.flush(); time.sleep(slow)
                    return
                return self.out(200, d, 'application/octet-stream')
            self.out(404, b'no', 'text/plain')
        except BrokenPipeError: pass
        except Exception as e: import traceback; traceback.print_exc(); W['log'].append(f'FAKE ERROR {e!r}'); self.out(500, repr(e).encode(), 'text/plain')

    # ---- a helper server ----
    def ani(self, host, path, b):
        if path == 'v3/client_info': return self.js({'client_info': '<MacBookPro13,2> <macOS;13.1;22C65> <x>' if host == 'ani.sidestore.app' else '<MacBookPro16,1> <Mac OS X;12.6;21G115> <com.apple.AuthKit/1 (com.apple.dt.Xcode/3594.4.19)>', 'user_agent': 'akd/1.0 CFNetwork/1494'})
        if path == 'v3/get_headers':
            j = json.loads(b); k = base64.b64decode(j['identifier']); adi = base64.b64decode(j['adi_pb'])
            if adi != b'ADI' + k: return self.js({'result': 'GetHeadersError', 'message': 'ADI -45061'})
            return self.js({'result': 'Headers', 'X-Apple-I-MD-M': b64(b'M' + k), 'X-Apple-I-MD': b64(os.urandom(12)), 'X-Apple-I-MD-RINFO': '17106176'})
        if path == 'v3/provisioning_session':
            acc = b64(hashlib.sha1(self.headers['Sec-WebSocket-Key'].encode() + b'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest()); self.wfile.write(f'HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {acc}\r\n\r\n'.encode()); self.wfile.flush()
            def tx(d): p = json.dumps(d).encode(); self.wfile.write(bytes([0x81]) + (bytes([len(p)]) if len(p) < 126 else bytes([126]) + struct.pack('>H', len(p))) + p); self.wfile.flush()
            def rx():
                h = self.rfile.read(2); n = h[1] & 127
                if n == 126: n = struct.unpack('>H', self.rfile.read(2))[0]
                k = self.rfile.read(4); d = self.rfile.read(n); return json.loads(bytes(c ^ k[i % 4] for i, c in enumerate(d)))
            tx({'result': 'GiveIdentifier'}); k = base64.b64decode(rx()['identifier']); assert len(k) == 16; tx({'result': 'GiveStartProvisioningData'}); spim = rx()['spim']; assert spim, 'no spim'; tx({'result': 'GiveEndProvisioningData', 'cpim': b64(b'CPIM' + base64.b64decode(spim))}); r = rx(); assert r['ptm'] and r['tk']; tx({'result': 'ProvisioningSuccess', 'adi_pb': b64(b'ADI' + k)}); self.close_connection = True; return
        self.out(404, b'', 'text/plain')

    # ---- Apple's sign-in ----
    def gsa(self, m, path, b):
        h = self.headers; info = h.get('X-Mme-Client-Info', '')
        if path == 'grandslam/GsService2/lookup': return self.pl({'urls': {'gsService': 'https://gsa.apple.com/grandslam/GsService2', 'trustedDeviceSecondaryAuth': 'https://gsa.apple.com/auth/verify/trusteddevice', 'secondaryAuth': 'https://gsa.apple.com/auth/verify/phone', 'validateCode': 'https://gsa.apple.com/grandslam/GsService2/validate', 'midStartProvisioning': 'https://gsa.apple.com/grandslam/MidService/startMachineProvisioning', 'midFinishProvisioning': 'https://gsa.apple.com/grandslam/MidService/finishMachineProvisioning'}}) if info else self.out(400, b'')
        if '<macOS;' in info or fault('busy'): return self.out(503, b'', 'text/plain')
        if path.endswith('startMachineProvisioning'): W['machines'][h['X-Mme-Device-Id']] = {'serial': h.get('X-Apple-I-SRL-NO', ''), 'info': info, 'lu': h['X-Apple-I-MD-LU']}; return self.gs({'spim': b64(b'SPIM')})
        if path.endswith('finishMachineProvisioning'): assert base64.b64decode(plistlib.loads(b)['Request']['cpim']) == b'CPIMSPIM'; return self.gs({'ptm': b64(b'P'), 'tk': b64(b'T')})
        def machine(d):   # which Mac this claims to be, judged before anything about the account
            i = d.get('X-Mme-Device-Id', '').lower(); k = W['machines'].get(i); md = base64.b64decode(d.get('X-Apple-I-MD-M', ''))
            if not k or md != b'M' + uuid.UUID(i).bytes: return -80045
            if k['info'] != info: return -22410
            if k['serial'] != 'C02000000000' or d.get('X-Apple-I-SRL-NO') != k['serial'] or once('mismatch'): return -29004
            return 0
        if path == 'grandslam/GsService2':
            r = plistlib.loads(b)['Request']; cpd = r['cpd']; assert cpd['bootstrap'] == 'true' and cpd['X-Apple-I-MD']
            if r['o'] in ('init', 'complete') and not (h.get('X-Apple-I-Client-Bundle-Id') and h.get('X-Apple-Client-App-Name')): return self.gs({}, -20970, 'This action could not be completed.')
            bad = machine(cpd)
            if bad: return self.gs({}, bad, 'Unable to sign in')
            if r['o'] == 'init':
                u = W['users'].get(r['u']); 
                if not u: return self.gs({}, -20970, 'This Apple Account does not exist.')
                P = hashlib.pbkdf2_hmac('sha256', hashlib.sha256(u['pw'].encode()).digest(), u['salt'], 1000, 32); x = I(H(u['salt'], H(b':', P))); v = pow(2, x, N); k = I(H(mb(N), pad(2))); c = os.urandom(8).hex()
                while True:
                    bb = I(os.urandom(32)); B = (k * v + pow(2, bb, N)) % N
                    if len(mb(B)) == 256: break
                W['srp'][c] = (u, v, bb, B, r['A2k']); return self.gs({'sp': 's2k', 's': u['salt'], 'B': mb(B), 'c': c, 'i': 1000})
            if r['o'] == 'complete':
                u, v, bb, B, A = W['srp'].pop(r['c']); uu = I(H(pad(I(A)), pad(B))); Sx = mb(pow(I(A) * pow(v, uu, N) % N, bb, N)); K = H(Sx); xr = bytes(a ^ b for a, b in zip(H(mb(N)), H(pad(2)))); M1 = H(xr, H(u['email'].encode()), u['salt'], A, mb(B), K)
                if r['M1'] != M1: return self.gs({}, -22406, 'Enter the correct password.')
                spd = {'adsid': u['adsid'], 'GsIdmsToken': u['idms'], 'sk': u['sk'], 'c': b'C' + u['sk'][:4], 'fn': u['name'].split()[0], 'ln': (u['name'].split() + [''])[1], 't': {}}; pt = plistlib.dumps(spd); n = 16 - len(pt) % 16; pt += bytes([n]) * n
                kk = lambda l: hmac.new(Sx, l, hashlib.sha256).digest(); e = Cipher(algorithms.AES(kk(b'extra data key:')), modes.CBC(kk(b'extra data iv:')[:16])).encryptor(); sealed = e.update(pt) + e.finalize(); st = {}
                if cpd['X-Mme-Device-Id'] not in u['trusted']: st['au'] = 'trustedDeviceSecondaryAuth' if u['devices'] else 'secondaryAuth'
                else: u['ended'] = False; u['token'] = os.urandom(8).hex()
                return self.gs({'M2': H(A, M1, K), 'spd': sealed, 'np': b'n'}, **st)
            if r['o'] == 'apptokens':
                u = next(u for u in W['users'].values() if u['adsid'] == r['u'])
                if u['ended'] or r['t'] != u['idms']: return self.gs({}, -22910, 'Your session has expired.')
                assert r['checksum'] == hmac.new(u['sk'], b'apptokens' + u['adsid'].encode() + r['app'][0].encode(), hashlib.sha256).digest(); assert r['c'] == b'C' + u['sk'][:4]; iv = os.urandom(16)
                return self.gs({'et': b'XYZ' + iv + AESGCM(u['sk']).encrypt(iv, plistlib.dumps({'status-code': 200, 't': {r['app'][0]: {'token': u['token'], 'expiry': int((time.time() + W['fault'].get('tokenLife', 86400)) * 1000), 'duration': 1}}}), b'XYZ')})
        tok = base64.b64decode(h.get('X-Apple-Identity-Token', '')).decode().split(':'); u = next((u for u in W['users'].values() if u['adsid'] == tok[0] and u['idms'] == tok[-1]), None)
        if not u or machine(h): return self.js({}, 401)
        nums = [{'id': i, 'numberWithDialCode': t, 'pushMode': 'sms'} for i, t in u['phones']]
        if path == 'auth': return self.js({'trustedPhoneNumbers': nums, 'noTrustedDevices': not u['devices'], 'authenticationType': 'hsa2'})
        if path == 'auth/verify/trusteddevice': W['sent'].append('devices'); return self.out(200, b'')
        if path == 'auth/verify/phone' and m == 'PUT':
            i = json.loads(b)['phoneNumber']['id']
            if i not in [p[0] for p in u['phones']]: return self.js({'trustedPhoneNumbers': nums}, 412)
            W['sent'].append(f'{json.loads(b)["mode"]}:{i}'); return self.js({})
        if path == 'grandslam/GsService2/validate':
            if h.get('security-code') != '123456': return self.pl({'ec': -21669, 'em': 'Incorrect verification code.'})
            u['trusted'].add(h['X-Mme-Device-Id']); return self.pl({'ec': 0})
        if path == 'auth/verify/phone/securitycode':
            if json.loads(b)['securityCode']['code'] != '654321': return self.js({'serviceErrors': [{'code': '-21669', 'title': 'Incorrect', 'message': 'Wrong code'}]}, 400)
            u['trusted'].add(h['X-Mme-Device-Id']); return self.js({})
        self.out(404, b'')

    # ---- developer services ----
    def foreign(self, u, name): from cryptography.hazmat.primitives.asymmetric import rsa; k = rsa.generate_private_key(65537, 2048); W.setdefault('foreignKeys', {})[name] = k; self.issue(u, k.public_key(), name, 'FOREIGN')
    def issue(self, u, pub, machine, mid): c = make.cert(f"Apple Development: {u['email']} (ABCDE12345)", u['team'], u['name'], 365, pub, CA); u['certs'].append({'serialNumber': '%X' % c.serial_number, 'certContent': c.public_bytes(se.Encoding.DER), 'machineName': machine, 'machineId': mid, 'name': 'iOS Development', 'expirationDate': make.NOW + datetime.timedelta(days=365)}); W.setdefault('issued', {})[machine] = c
    def portal(self, m, path, b):
        u = next((u for u in W['users'].values() if u['token'] == self.headers.get('X-Apple-GS-Token') and u['adsid'] == self.headers.get('X-Apple-I-Identity-Id')), None); no = lambda c, t: self.pl({'resultCode': c, 'userString': t, 'resultString': t}); ok = lambda **d: self.pl(dict(d, resultCode=0)); assert self.headers.get('X-Apple-I-MD-M')
        if not u or u['ended']: return no(1100, 'Your session has expired. Please log in.')
        if m == 'PATCH':
            d = json.loads(b)['data']; a = next(a for a in u['appids'] if a['appIdId'] == d['id']); names = [c['relationships']['capability']['data']['id'] for c in d['relationships']['bundleIdCapabilities']['data']]
            if u['free'] and set(names) - {'INCREASED_MEMORY_LIMIT', 'APP_GROUPS'}: return self.js({'errors': [{'detail': 'not allowed'}]}, 403)
            a.setdefault('caps', set()).update(names); return self.js({})
        act = path.split('QH65B2/')[1].removesuffix('.action').removeprefix('ios/'); r = plistlib.loads(b); assert r['clientId'] == 'XABBG36SBA'
        if once('portal500'): return self.out(500, b'<html>oops</html>', 'text/html')
        if act == 'listTeams': return ok(teams=[{'teamId': u['team'], 'name': u['name'], 'type': 'Individual', 'memberships': [{'name': 'Xcode Free Provisioning Program' if u['free'] else 'Apple Developer Program'}]}])
        assert r['teamId'] == u['team']; u['appids'] = [a for a in u['appids'] if a['expirationDate'] > datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)] if u['free'] else u['appids']
        find = lambda: next((a for a in u['appids'] if a['appIdId'] == r['appIdId']), None); view = lambda a: {k: v for k, v in a.items() if k not in ('caps', 'made', 'gr')}
        if act == 'listDevices': return ok(devices=[{'deviceNumber': d, 'name': 'x'} for d in u['udids']])
        if act == 'addDevice': u['udids'].append(r['deviceNumber']); return ok(device={})
        if act == 'listAllDevelopmentCerts': return ok(certificates=u['certs'])
        if act == 'submitDevelopmentCSR':
            if len(u['certs']) >= (1 if u['free'] else 2): return no(7460, 'You already have a current iOS Development certificate or a pending certificate request.')
            csr = x509.load_pem_x509_csr(r['csrContent'].encode()); assert csr.is_signature_valid; self.issue(u, csr.public_key(), r['machineName'], r['machineId']); return ok(certRequest={'certRequestId': 'R'})
        if act == 'revokeDevelopmentCert': u['certs'] = [c for c in u['certs'] if c['serialNumber'] != r['serialNumber']]; return ok()
        if act == 'listAppIds': return ok(appIds=[view(a) for a in u['appids']])
        if act == 'addAppId':
            if u['free'] and len(u['appids']) >= 10: return no(9120, 'Your maximum App ID limit has been reached. You may create up to 10 App IDs every 7 days.')
            if any(a['identifier'] == r['identifier'] for x in W['users'].values() for a in x['appids']) or not r['identifier'].isascii(): return no(9401, f"An App ID with Identifier '{r['identifier']}' is not available.")
            assert all(c.isalnum() or c == ' ' for c in r['name']), r['name']; a = {'appIdId': uuid.uuid4().hex[:10].upper(), 'identifier': r['identifier'], 'name': r['name'], 'features': {'APG3427HIY': False}, 'made': time.time(), 'expirationDate': datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None) + datetime.timedelta(days=7 if u['free'] else 365)}; u['appids'].append(a); return ok(appId=view(a))
        if act == 'updateAppId': find()['features'].update({k: v for k, v in r.items() if k == 'APG3427HIY'}); return ok(appId=view(find()))
        if act == 'listApplicationGroups': return ok(applicationGroupList=[{'identifier': k, 'applicationGroup': v} for k, v in u['groups'].items()])
        if act == 'addApplicationGroup': assert r['identifier'].startswith('group.'); u['groups'][r['identifier']] = 'G' + uuid.uuid4().hex[:8]; return ok(applicationGroup={'identifier': r['identifier'], 'applicationGroup': u['groups'][r['identifier']]})
        if act == 'assignApplicationGroupToAppId': assert find()['features']['APG3427HIY'] or 'APP_GROUPS' in find().get('caps', ()); find()['gr'] = [k for k, v in u['groups'].items() if v in r['applicationGroups']]; return ok()
        if act == 'downloadTeamProvisioningProfile':
            a = find(); 
            if not a: return no(8201, 'App ID not found')
            e = {}; 
            if a.get('gr'): e['com.apple.security.application-groups'] = a['gr']
            if 'INCREASED_MEMORY_LIMIT' in a.get('caps', ()): e['com.apple.developer.kernel.increased-memory-limit'] = True
            if 'PUSH_NOTIFICATIONS' in a.get('caps', ()): e['aps-environment'] = 'development'
            make.NOW = datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None, microsecond=0); cs = [x509.load_der_x509_certificate(c['certContent']) for c in u['certs']]
            return ok(provisioningProfile={'encodedProfile': make.mobileprovision(f"iOS Team Provisioning Profile: {a['identifier']}", u['team'], u['name'], a['identifier'], e, cs, W['days'] if u['free'] else 365, devices=u['udids'], free=True)})
        no(-1, f'unknown {act}')

    def ocsp(self, b):
        r = ocsp.load_der_ocsp_request(b); g3 = make.ca(); from cryptography.hazmat.primitives import hashes as h2; key = g3.public_key().public_bytes(se.Encoding.DER, se.PublicFormat.PKCS1)
        assert r.issuer_name_hash == hashlib.sha1(g3.subject.public_bytes()).digest() and r.issuer_key_hash == hashlib.sha1(key).digest(), 'issuer hashes'
        c = next(c for f in os.listdir(WEB) if f.endswith('.mobileprovision') for c in [x509.load_der_x509_certificate(plistlib.loads((lambda d: d[d.index(b'<?xml'):d.index(b'</plist>') + 8])(open(f'{WEB}/{f}', 'rb').read()))['DeveloperCertificates'][0])] if c.serial_number == r.serial_number); gone = 'Gone Ltd' in c.subject.rfc4514_string() or '%X' % r.serial_number in W['revoked']; t = datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)
        me = make.cert('Pretend OCSP responder', 'APPLE00000', 'Apple Inc.', 30, CA, CA); x = ocsp.OCSPResponseBuilder().add_response(c, g3, hashes.SHA1(), ocsp.OCSPCertStatus.REVOKED if gone else ocsp.OCSPCertStatus.GOOD, t, t, t if gone else None, x509.ReasonFlags.key_compromise if gone else None).certificates([me]).responder_id(ocsp.OCSPResponderEncoding.NAME, me).sign(CA, hashes.SHA256()); self.out(200, x.public_bytes(se.Encoding.DER), 'application/ocsp-response')

if __name__ == '__main__': print('internet ready', flush=True); http.server.ThreadingHTTPServer(('127.0.0.1', PORT), S).serve_forever()
