from lib import *
@test
def pairing_starts_and_stops():
    restart(testDirect='127.0.0.2'); o = bg('pair.start'); until(lambda x: x['pair']['state'] == 'listening', 10, 'listening'); n = native(); b = n['bonjour']; assert b['type'] == '_remotepairing-pairable-host._tcp' and b['port'] > 0 and dict(b['txt']).get('identifier') or b['txt'], b; print('       announces', {k: (v if len(str(v)) < 40 else str(v)[:40]) for k, v in b.items()}); call('pair.stop'); assert state()['pair']['state'] == 'idle' and native()['bonjour'] is None
@test
def pairing_needs_wifi(): restart(); call('pair.start'); p = state()['pair']; assert p['state'] == 'failed' and 'Wi-Fi' in p['error'], p
@test
def pairing_without_permission(): restart(testDirect='127.0.0.2'); post(R + '/__fail', {'fail': {'bonjour.publish': 'local network access is off for RubyStore'}}); call('pair.start'); p = state()['pair']; assert p['state'] == 'failed' and 'Local Network' in p['error'], p
@test
def a_file_that_is_no_pairing(): restart(); pick(f'{WEB}/icon.png'); assert 'not a pairing file' in fails('pick', kind='pairing')
run()
