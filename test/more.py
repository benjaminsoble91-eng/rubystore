from certlib import *
U = 'https://orchard.example/apps.json'
def src(): return state()['sources']
@test
def add_a_source():
    setup(); assert call('source.add', url='orchard.example/apps.json')['name'] == 'Open Orchard'; s = src()[0]; assert s['apps'] == 3 and s['url'] == U and s['icon'].startswith('https'), s; r = call('catalog', q='', n=40); assert [i['name'] for i in r['items']] == ['Tidepool', 'Meadow', 'Pocket Arcade'], r; r = call('catalog', q='mea'); assert [i['name'] for i in r['items']] == ['Meadow']; assert call('catalog', q='zzz')['total'] == 0; a = call('catalog.app', source=U, bundle='com.meadowlark.reader'); assert a['versions'][0]['version'] == '3.2' and a['privacy'][0]['name'] == 'Camera', a
@test
def not_a_source(): setup(); assert 'no app source' in fails('source.add', url='https://orchard.example/page.ipa'); assert 'HTTP 404' in fails('source.add', url='https://orchard.example/none.json'); post(R + '/__fail', {'offline': True}); assert 'offline' in fails('source.add', url=U)
@test
def get_and_update():
    setup(); s = add('Dev'); call('source.add', url=U); native(); j = call('install', source=U, bundle='com.meadowlark.reader', signer=s, opts={})['job']; got = []; until(lambda x: got.extend(e for e in native()['native'] if e['what'] == 'open.url') or got, 40, 'installer'); m, d = fetch(got[0]); verify.app(d, UDID, '27.3.1'); k = job(j); assert k['status'] == 'done', k; a = state()['installed'][0]; assert a['src'] == U and a['from'] == 'Open Orchard' and not a.get('update'), a
    p = f'{WEB}/apps.json'; keep = open(p).read(); v = json.loads(keep)
    try:
        x = v['apps'][0]; x['versions'].insert(0, dict(x['versions'][0], version='3.3', downloadURL='https://orchard.example/Meadow-3.3.ipa', localizedDescription='Offline mode\nand more')); json.dump(v, open(p, 'w')); call('source.add', url=U); a = state()['installed'][0]; assert a['update'] == {'version': '3.3', 'notes': 'Offline mode'}, a
        native(); j = call('update', id=a['id'])['job']; got.clear(); until(lambda x: got.extend(e for e in native()['native'] if e['what'] == 'open.url') or got, 40, 'installer'); m, d = fetch(got[0]); f = verify.app(d, UDID, '27.3.1'); assert f['bundle'] == a['bundle'] and f['version'] == '3.3', f['version']; k = job(j); b = state()['installed']; assert len(b) == 1 and b[0]['id'] == a['id'] and b[0]['version'] == '3.3' and not b[0].get('update'), b; assert [l['version'] for l in state()['library']] == ['3.3'], 'old file should be gone'
    finally: open(p, 'w').write(keep)
@test
def a_link_to_a_file(): setup(); k = job(call('library.fetch', url='https://orchard.example/Kite-Notes-2.4.ipa')['job']); assert k['status'] == 'done' and k['name'] == 'Kite Notes', k; assert state()['library'][0]['name'] == 'Kite Notes'
@test
def a_link_to_a_source(): setup(); assert call('library.fetch', url=U) == {'source': 'Open Orchard'}
@test
def a_dead_link(): setup(); k = job(call('library.fetch', url='https://orchard.example/gone.ipa')['job']); assert k['status'] == 'failed' and 'not there any more' in k['error']['text'], k
@test
def links_from_websites_ask_first():
    setup(); bg('link', url='rubystore://source?url=https%3A%2F%2Forchard.example%2Fapps.json'); q = question(); assert 'orchard.example' in q['text']; answer(''); time.sleep(.3); assert not src(); bg('link', url='rubystore://source?url=https%3A%2F%2Forchard.example%2Fapps.json'); answer('yes'); until(lambda x: x['sources']); assert call('news')[0]['text'] == 'Added Open Orchard'; call('link', url='rubystore://install?url=http://evil/x.ipa'); assert not state()['ask']; bg('link', url='rubystore://install?url=https://orchard.example/Kite-Notes-2.4.ipa'); answer('yes'); until(lambda x: x['library'])
@test
def files_from_other_apps():
    setup(); call('opened', name='Kite.ipa', path=copy(f'{WEB}/Kite-Notes-2.4.ipa')); n = call('news'); assert n[0]['lib'] == state()['library'][0]['id'], n; call('opened', name='bundle.zip', path=copy(f'{WEB}/bundle.zip')); n = call('news'); assert n[0]['cert']['signer'], n; call('opened', name='SaveSync.dylib', path=copy(f'{WEB}/SaveSync.dylib')); assert 'another app' in call('news')[0]['error']
@test
def sign_and_save():
    setup(); s = add('Dev'); l = app('Kite-Notes-2.4'); k = job(call('install', lib=l, signer=s, opts={'name': 'Kite 2'}, save=True)['job']); assert k['status'] == 'done' and 'is signed' in k['doneTitle'], k; f = f'{ST}/shared/Kite 2 2.4 signed.ipa'; assert os.path.exists(f), os.listdir(ST + '/shared'); d = tempfile.mkdtemp(); subprocess.run(['unzip', '-q', f, '-d', d], check=True); x = verify.app(f'{d}/Payload/' + os.listdir(d + '/Payload')[0], UDID, '27.3.1'); assert x['info']['CFBundleDisplayName'] == 'Kite 2'; assert not state()['installed'] and not os.listdir(ST + '/work')
def me(): subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2); st = json.load(open(ST + '/state.json')); st['phone']['udid'] = UDID; json.dump(st, open(ST + '/state.json', 'w')); restart(False)
def login(email='eugene@example.com', pw='hunter2', code='123456'): o = bg('apple.login', email=email, password=pw); answer(code); r = end(o); assert 'ok' in r, r; return r['ok']['signer']
def saved(l, s, **o): k = job(call('install', lib=l, signer=s, opts=o, save=True)['job']); assert k['status'] == 'done', k; f = max((f'{ST}/shared/{x}' for x in os.listdir(ST + '/shared')), key=os.path.getmtime); d = tempfile.mkdtemp(); subprocess.run(['unzip', '-q', f, '-d', d], check=True); return verify.app(f'{d}/Payload/' + os.listdir(d + '/Payload')[0], UDID, '27.3.1')
@test
def apple_id_signs():
    setup(); s = login(); l = app('Meadow-3.2'); k = job(call('install', lib=l, signer=s, opts={'fixes': True}, save=True)['job']); assert 'does not know this iPhone' in k['error']['title'], k; me(); f = saved(l, s, fixes=True); assert f['bundle'] == 'com.meadowlark.reader.K7P2XQ94TD' and f['ents']['get-task-allow'] and f['prof']['LocalProvision'], f['ents']; g = f['ents']['com.apple.security.application-groups']; assert len(g) == 1 and g[0].endswith('.K7P2XQ94TD') or 'K7P2XQ94TD' in g[0], g; assert f['info']['RubyStore']['Groups'] == {'group.com.meadowlark.reader': g[0]}, f['info']['RubyStore']; assert [a['bundle'] for a in f['appex']] == ['com.meadowlark.reader.K7P2XQ94TD.Widget']; ids = call('apple.ids', id=s); assert [i['bundle'] for i in ids] == ['com.meadowlark.reader.K7P2XQ94TD'], ids
    f = saved(app('Pocket-Arcade-1.9.4'), s); assert f['ents'].get('com.apple.developer.kernel.increased-memory-limit') is True, f['ents']; assert apple()['users']['eugene@example.com']['certs'] == 1
@test
def developer_account_signs(): setup(); s = login('dev@example.com', 'pw3'); me(); f = saved(app('Meadow-3.2'), s); assert (f['prof']['ExpirationDate'] - f['prof']['CreationDate']).days == 365, f['prof']['ExpirationDate']
@test
def certificate_slot_taken():
    setup(); s = login(); me(); apple(foreign={'eugene@example.com': 'SideStore'}); l = app('Kite-Notes-2.4'); j = call('install', lib=l, signer=s, opts={}, save=True)['job']; q = question(); assert 'SideStore' in q['options'][0]['label'] and q['options'][0]['id'].startswith('rev:'), q; call('answer', id=q['id'], value=''); time.sleep(.4); assert not state()['jobs']; j = call('install', lib=l, signer=s, opts={}, save=True)['job']; q = question(); call('answer', id=q['id'], value=q['options'][0]['id']); assert job(j)['status'] == 'done'
@test
def out_of_app_ids(): setup(); s = login(); me(); apple(fillIds='eugene@example.com'); k = job(call('install', lib=app('Kite-Notes-2.4'), signer=s, opts={}, save=True)['job']); assert k['error']['title'] == 'No App IDs left this week' and 'frees up in' in k['error']['text'], k
@test
def bring_a_certificate(): setup(); s = login(); me(); saved(app('Kite-Notes-2.4'), s); post(R + '/__prompt', 'pw'); call('apple.export', id=s); p = f'{ST}/shared/RubyStore certificate.p12'; assert subprocess.run(['openssl', 'pkcs12', '-in', p, '-passin', 'pass:pw', '-nodes', '-legacy'], capture_output=True).returncode == 0; pick(p); r = call('pick', kind='cert', into=s); assert r['locked']; assert call('cert.unlock', token=r['locked'], password='pw') == {'ok': True}; pick(f'{WEB}/Northwind.p12'); r = call('pick', kind='cert', into=s); assert 'another Apple ID' in fails('cert.unlock', token=r['locked'], password='sesame')
@test
def installing_needs_a_connection(): setup(); s = login(); k = job(call('install', lib=app('Kite-Notes-2.4'), signer=s, opts={})['job']); assert k['error']['fix'] and k['status'] == 'failed', k; print('      ', k['error'])
@test
def settings_stay(): setup(); call('settings', theme='dark', exts='drop'); restart(False); g = state()['settings']; assert g['theme'] == 'dark' and g['exts'] == 'drop' and g['autoRefresh'] is True, g
@test
def tweaks_survive_a_moved_folder():
    setup(); s = add('Dev'); l = app('Kite-Notes-2.4'); pick(f'{WEB}/SaveSync.dylib'); t = call('pick', kind='tweak')['files']; signed(l, s, tweaks=t); subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2); st = json.load(open(ST + '/state.json')); o = st['installed'][0]['opts']; o['tweaks'][0]['path'] = o['tweaks'][0]['path'].replace('/tmp/ruby/state', '/var/mobile/Containers/OLD'); json.dump(st, open(ST + '/state.json', 'w')); restart(False); a = state()['installed'][0]; assert a['opts']['tweaks'][0]['path'].startswith('/tmp/ruby/state/tweaks/'), a['opts']; call('storage.clean', k='temp'); assert os.path.exists(a['opts']['tweaks'][0]['path']), 'cleaning took a tweak in use'
@test
def delete_and_share(): setup(); l = app('Kite-Notes-2.4'); call('library.share', id=l); assert 'Kite Notes 2.4.ipa' in os.listdir(ST + '/shared'); call('library.delete', id=l); assert not state()['library'] and not os.listdir(ST + '/files') and not [i for i in os.listdir(ST + '/icons')], os.listdir(ST + '/icons')
@test
def a_damaged_state_is_kept_aside(): setup(); subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2); open(ST + '/state.json', 'w').write('{broken'); restart(False); assert not state()['signers'] and os.path.exists(ST + '/state.damaged.json')
@test
def update_of_rubystore(): setup(); assert call('self.update') == {'text': 'You have the newest version'}
@test
def checkup(): setup(); add('Dev'); r = call('checkup'); t = {x['title']: x for x in r}; assert t['Internet']['ok'] and t['Certificate']['ok'] and not t['Pairing']['ok'] and t['Pairing']['warn'], r
@test
def reminders(): setup(); s = add('Dev'); signed(app('Kite-Notes-2.4'), s); r = [e for e in native()['native'] if e['what'] == 'remind']; assert r and 'Kite Notes expires tomorrow' == r[-1]['with']['list'][0]['title'], r
run()
