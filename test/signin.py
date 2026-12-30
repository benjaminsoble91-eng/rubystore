from lib import *
def setup(**fault): apple(reset=True, fault=fault); restart()
def signin(email='eugene@example.com', pw='hunter2', code='123456'): o = bg('apple.login', email=email, password=pw); answer(code) if code else None; r = end(o); assert 'ok' in r, r; return r['ok']['signer']

@test
def signs_in_with_a_device_code():
    setup(); o = bg('apple.login', email=' Eugene@Example.com ', password='hunter2'); q = question(); assert q['kind'] == 'code' and 'Apple devices' in q['text'], q; assert [x['id'] for x in q['options']] == ['text:3', 'again'], q
    call('answer', id=q['id'], value='111111'); q2 = until(lambda x: x['ask'] and x['ask']['id'] != q['id'] and x['ask']); assert 'not right' in q2['err'], q2; call('answer', id=q2['id'], value='123456'); r = end(o); assert 'ok' in r, r
    s = state(); g = s['signers'][0]; assert (g['title'], g['team'], g['teamId'], g['free'], g['status']) == ('eugene@example.com', 'Eugene', 'K7P2XQ94TD', True, 'ok'), g; assert g['slots'] == {'used': 0, 'max': 3} and s['defaultSigner'] == g['id'] and not s['ask']
    sec = json.loads(urllib.request.urlopen(R + '/__secrets').read()); assert any(k.startswith('apple.') for k in sec); st = open(ST + '/state.json').read(); assert 'hunter2' not in st and 'token' not in st, 'secret in state file'; assert 'hunter2' not in '\n'.join(call('logs')) and '123456' not in '\n'.join(call('logs'))
@test
def text_message_instead():
    setup(); o = bg('apple.login', email='eugene@example.com', password='hunter2'); answer('text:3'); time.sleep(.3); q = question(); assert 'texted' in q['text'] and '41' in q['text'], q; call('answer', id=q['id'], value='654321'); assert 'ok' in end(o), o; assert 'sms:3' in apple()['sent']
@test
def account_without_devices():
    setup(); o = bg('apple.login', email='second@example.com', password='pw2'); q = question(); assert 'texted' in q['text'], q; assert 'devices' not in [x['id'] for x in q['options']]; call('answer', id=q['id'], value='654321'); assert 'ok' in end(o), o
@test
def developer_account(): setup(); signin('dev@example.com', 'pw3'); g = state()['signers'][0]; assert g['free'] is False and 'slots' not in g, g
@test
def wrong_password_stops_at_once(): setup(); e = fails('apple.login', email='eugene@example.com', password='nope'); assert 'did not accept' in e, e; n = sum('gsa.apple.com/grandslam/GsService2' == l.split(' ')[1] for l in apple()['log']); assert n == 2, f'{n} password exchanges'
@test
def unknown_account(): setup(); e = fails('apple.login', email='who@example.com', password='x'); assert 'does not know' in e, e
@test
def cancelled(): setup(); o = bg('apple.login', email='eugene@example.com', password='hunter2'); answer(''); assert end(o)['err'] == 'Cancelled', o; assert not state()['signers']
@test
def dead_helpers_are_passed_over(): setup(down=['ani.iloader.app', 'mac-ani.jkcoxson.com']); signin(); assert any('ani.sidestore.io' in l for l in apple()['log'])
@test
def no_helper_at_all(): setup(down=['ani.iloader.app', 'mac-ani.jkcoxson.com', 'ani.sidestore.io', 'ani.sidestore.app']); e = fails('apple.login', email='eugene@example.com', password='hunter2'); assert 'helper' in e, e
@test
def apple_turns_down_new_machines(): setup(mismatch=3); signin()
@test
def apple_turns_down_every_machine(): setup(mismatch=99); e = fails('apple.login', email='eugene@example.com', password='hunter2'); assert 'Your Apple ID is fine' in e, e
@test
def apple_is_down(): setup(busy=True); e = fails('apple.login', email='eugene@example.com', password='hunter2'); assert '503' in e, e
@test
def offline(): setup(); post(R + '/__fail', {'offline': True}); e = fails('apple.login', email='eugene@example.com', password='hunter2'); assert 'offline' in e, e
@test
def second_time_needs_no_code():
    setup(); a = signin(); r = call('apple.login', email='eugene@example.com', password='hunter2'); assert r['signer'] == a and len(state()['signers']) == 1
@test
def session_survives_a_restart(): setup(); a = signin(); restart(False); assert call('apple.ids', id=a) == [], 'ids'; assert not any('GsService2/validate' in l for l in apple()['log'][-6:])
@test
def session_from_another_helper_when_its_own_is_down(): setup(tokenLife=60); a = signin(); apple(fault={'down': ['ani.iloader.app']}); restart(False); assert call('apple.ids', id=a) == []
@test
def ended_session_comes_back_by_itself(): setup(tokenLife=60); a = signin(); apple(end=['eugene@example.com']); assert call('apple.ids', id=a) == [], 'relogin with the saved password'; assert state()['signers'][0]['status'] == 'ok'
@test
def ended_session_asks_to_sign_in():
    setup(tokenLife=60); a = signin(); apple(end=['eugene@example.com']); s = json.load(open(ST + '/secrets.json')); k = next(k for k in s if k.startswith('apple.')); import base64; v = json.loads(base64.b64decode(s[k])); v['password'] = 'old'; subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2); s[k] = base64.b64encode(json.dumps(v).encode()).decode(); json.dump(s, open(ST + '/secrets.json', 'w')); restart(False)
    e = fails('apple.ids', id=a); g = state()['signers'][0]; assert g['status'] == 'login', (e, g); r = call('apple.login', email='eugene@example.com', password='hunter2'); assert r['signer'] == a and state()['signers'][0]['status'] == 'ok'
@test
def flaky_portal(): setup(); a = signin(); apple(fault={'portal500': 1}); assert call('apple.ids', id=a) == []
@test
def two_accounts(): setup(); a = signin(); b = signin('second@example.com', 'pw2', '654321'); s = state(); assert len(s['signers']) == 2 and s['defaultSigner'] == a; call('signer.default', id=b); call('signer.remove', id=b); s = state(); assert s['defaultSigner'] == a and len(s['signers']) == 1; assert not any(b in k for k in json.loads(urllib.request.urlopen(R + '/__secrets').read()))
run()
