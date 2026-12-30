from certlib import *
import uuid, datetime as dt
from cryptography import x509; from cryptography.hazmat.primitives import hashes, serialization as se; from cryptography.hazmat.primitives.asymmetric import rsa, ed25519
def record():
    """A trust record in the layout a Mac makes and Gravitonium exports. Made-up keys."""
    P = se.Encoding.PEM; n = x509.Name([]); now = dt.datetime(2026, 1, 1); k = lambda x: x.private_bytes(P, se.PrivateFormat.TraditionalOpenSSL, se.NoEncryption()); root, host, dev = (rsa.generate_private_key(65537, 2048) for _ in range(3)); c = lambda key, ca: x509.CertificateBuilder().subject_name(n).issuer_name(n).public_key(key.public_key()).serial_number(1).not_valid_before(now).not_valid_after(now + dt.timedelta(days=3650)).add_extension(x509.BasicConstraints(ca, None), True).sign(root, hashes.SHA256()).public_bytes(P)
    return {'DeviceCertificate': c(dev, False), 'EscrowBag': b'x' * 32, 'HostCertificate': c(host, False), 'HostID': str(uuid.uuid4()).upper(), 'HostPrivateKey': k(host), 'RootCertificate': c(root, True), 'RootPrivateKey': k(root), 'SystemBUID': str(uuid.uuid4()).upper(), 'WiFiMACAddress': 'aa:bb:cc:dd:ee:ff', 'UDID': UDID}
def give(name, d): p = f'/tmp/ruby/pick/in-{time.time_ns()}'; os.makedirs(p); open(f'{p}/{name}', 'wb').write(plistlib.dumps(d)); post(R + '/__pick', [{'name': name, 'path': f'{p}/{name}'}])
@test
def the_mac_kind(): restart(testDirect='127.0.0.2'); give('ALTPairingFile.mobiledevicepairing', record()); r = call('pick', kind='pairing'); assert r['ok'] and 'without a VPN' in r['text'], r; c = state()['conn']; assert c['mac'] and c['wifi'], c; restart(False, testDirect='127.0.0.2'); assert state()['conn']['mac'], 'forgotten after a restart'; call('conn.test'); t = state()['conn']['test']; assert t['ok'] is False and t['title'] and t['text'], t; print('       with nothing answering it says:', t['title'], '/', t['text'])
@test
def without_a_udid(): restart(testDirect='127.0.0.2'); d = record(); del d['UDID']; del d['WiFiMACAddress']; give('x.plist', d); assert call('pick', kind='pairing')['ok'] and state()['conn']['mac']
@test
def the_wireless_kind(): restart(); k = ed25519.Ed25519PrivateKey.generate(); give('RemotePairing.plist', {'public_key': k.public_key().public_bytes_raw(), 'private_key': k.private_bytes_raw(), 'identifier': str(uuid.uuid4()), 'alt_irk': b'i' * 16}); r = call('pick', kind='pairing'); c = state()['conn']; assert r['ok'] and c['self'] and not c['mac'], (r, c)
@test
def opened_from_files(): restart(); p = f'/tmp/ruby/pick/in-{time.time_ns()}'; os.makedirs(p); open(p + '/a.mobiledevicepairing', 'wb').write(plistlib.dumps(record())); call('opened', name='a.mobiledevicepairing', path=p + '/a.mobiledevicepairing'); assert state()['conn']['mac'] and 'Pairing file added' in call('news')[0]['text']; call('pair.forget'); assert not state()['conn']['mac']
run()
