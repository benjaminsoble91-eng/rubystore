from certlib import *
@test
def asks_for_the_password():
    setup(); pick(f'{WEB}/Northwind.p12', f'{WEB}/Northwind.mobileprovision'); r = call('pick', kind='cert'); assert r['locked'] and r['name'] == 'Northwind.p12', r; assert 'does not open' in fails('cert.unlock', token=r['locked'], password='nope'); s = call('cert.unlock', token=r['locked'], password='sesame')['signer']
    g = state()['signers'][0]; assert (g['title'], g['type'], g['appId'], g['status'], g['teamId']) == ('Northwind Trading Co.', 'Enterprise certificate', '*', 'valid', '8WQ4LM2R7Z'), g; assert 285 < (g['expires'] - time.time()) / 86400 < 288 and 'Push notifications' in g['grants'] and 'Web links' in g['grants'], g; assert call('cert.check', id=s)['text'] == 'Apple says it is good'; assert state()['signers'][0]['checked'] > 0; assert 'sesame' not in open(ST + '/state.json').read() + '\n'.join(call('logs'))
@test
def finds_the_password_in_the_zip(): setup(); pick(f'{WEB}/bundle.zip'); r = call('pick', kind='cert'); assert r.get('signer'), r
@test
def cert_zip_added_as_an_app(): setup(); pick(f'{WEB}/bundle.zip'); r = call('pick', kind='app'); assert r.get('signer'), r
@test
def one_file_at_a_time(): setup(); pick(f'{WEB}/Dev.p12'); pick(f'{WEB}/Dev.mobileprovision'); r = call('pick', kind='cert'); assert r.get('signer'), r
@test
def wrong_pair(): setup(); pick(f'{WEB}/Dev.p12', f'{WEB}/Northwind.mobileprovision'); e = fails('pick', kind='cert'); assert 'another certificate' in e, e
@test
def revoked(): setup(); s = add('Revoked', '1'); assert 'revoked' in call('cert.check', id=s)['text']; assert state()['signers'][0]['status'] == 'revoked'; l = app('Kite-Notes-2.4'); k = job(call('install', lib=l, signer=s, opts={})['job']); assert k['status'] == 'failed' and 'revoked' in k['error']['title'], k; assert any(e['what'] == 'notify' for e in native()['native'])
@test
def other_phones_certificate():
    setup(); json_ = json.load(open('/tmp/ruby/dev.json')); s = add('Other', '1'); assert state()['signers'][0]['status'] == 'valid', 'udid unknown yet'; subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2); st = json.load(open(ST + '/state.json')); st['phone']['udid'] = UDID; json.dump(st, open(ST + '/state.json', 'w')); restart(False); call('cert.check', id=s); assert state()['signers'][0]['status'] == 'device'
@test
def remove(): setup(); s = add('Dev'); call('signer.remove', id=s); assert not state()['signers'] and not [k for k in json.loads(urllib.request.urlopen(R + '/__secrets').read()) if s in k]
@test
def signs_a_plain_app():
    setup(); s = add('Northwind', 'sesame'); l = app('Kite-Notes-2.4'); x = state()['library'][0]; assert (x['name'], x['bundle'], x['version']) == ('Kite Notes', 'app.kite.notes', '2.4') and x['icon'].startswith('icon/'), x; assert urllib.request.urlopen(R + '/' + x['icon']).read()[12:16] == b'IHDR', 'icon not converted'
    k, f = signed(l, s); assert k['status'] == 'done' and f['bundle'] == 'app.kite.notes.8WQ4LM2R7Z', k; i = f['info']; assert f['ents']['application-identifier'] == '8WQ4LM2R7Z.app.kite.notes.8WQ4LM2R7Z' and f['ents']['get-task-allow'] is False, f['ents']; assert 'SC_Info' not in os.listdir(f['dir']); a = state()['installed'][0]; assert a['name'] == 'Kite Notes' and a['signer'] == s and a['lib'] == l and a['bundle'] == f['bundle'], a; assert [u['CFBundleURLSchemes'][0] for u in i['CFBundleURLTypes']] == ['kitenotes', a['scheme']]; assert 'VPN & Device Management' in k['doneText'], k
@test
def every_option():
    setup(); s = add('Northwind', 'sesame'); l = app('Lantern-5.1'); pick(f'{WEB}/icon.png'); ic = call('pick', kind='image'); assert urllib.request.urlopen(R + '/' + ic['url']).status == 200; pick(f'{WEB}/SaveSync.dylib'); t = call('pick', kind='tweak')['files']; pick(f'{WEB}/savesync-xz.deb'); t2 = call('pick', kind='tweak')['files']
    k, f = signed(l, s, name='Lämp & Co', bundle='com.my.lamp', version='9.9', icon=ic['path'], files=True, hz=True, anyOS=True, pad=True, noLinks=True, glass='on', watch=False, exts='keep', tweaks=t2); assert k['status'] == 'done', k; i = f['info']; assert f['bundle'] == 'com.my.lamp' and i['CFBundleDisplayName'] == 'Lämp & Co' and i['CFBundleShortVersionString'] == '9.9', i
    assert i['UIFileSharingEnabled'] and i['LSSupportsOpeningDocumentsInPlace'] and i['CADisableMinimumFrameDurationOnPhone'] and i['UIDeviceFamily'] == [1, 2] and len(i['CFBundleURLTypes']) == 1, i; assert f['main']['build'][2] == 26 << 16, hex(f['main']['build'][2]); assert sorted(x['bundle'] for x in f['appex']) == ['com.my.lamp.Actions', 'com.my.lamp.Share', 'com.my.lamp.Thumbs']; assert all(x['info']['CFBundleShortVersionString'] == '9.9' for x in f['appex']); assert not os.path.exists(f['dir'] + '/Watch')
    assert '@executable_path/Frameworks/SaveSync.dylib' in f['main']['dylibs'] and {'SaveSync.dylib', 'RubyHook.dylib'} <= set(f['libs']), (f['main']['dylibs'], list(f['libs'])); assert '@executable_path/Frameworks/RubyHook.dylib' in f['libs']['SaveSync.dylib']['dylibs']; assert os.path.exists(f['dir'] + '/SaveSync.bundle/Info.plist') and not os.path.exists(f['dir'] + '/P.bundle')
    assert i['CFBundleIcons']['CFBundlePrimaryIcon']['CFBundleIconFiles'] == ['RubyIcon60x60'] and os.path.exists(f['dir'] + '/RubyIcon60x60@3x.png'); en = plistlib.load(open(f['dir'] + '/en.lproj/InfoPlist.strings', 'rb')); assert 'CFBundleDisplayName' not in en and 'NSCameraUsageDescription' in en; de = open(f['dir'] + '/de.lproj/InfoPlist.strings', 'rb').read().decode('utf-16'); assert 'CFBundleDisplayName' not in de and '"Other"' in de, de
    a = state()['installed'][0]; assert a['name'] == 'Lämp & Co' and a['tweaks'] == ['savesync-xz'] and a['icon'].startswith('icon/app-'), a
@test
def every_package_kind():
    setup(); s = add('Dev'); l = app('Kite-Notes-2.4')
    for n in ('savesync-gz.deb', 'savesync-lzma.deb', 'savesync-zst.deb', 'SaveSync.dylib'):
        if not os.path.exists(f'{WEB}/{n}'): print('       (no', n, 'here)'); continue
        pick(f'{WEB}/{n}'); k, f = signed(l, s, tweaks=call('pick', kind='tweak')['files']); assert k['status'] == 'done' and 'SaveSync.dylib' in f['libs'], (n, k)
@test
def groups_and_compatibility():
    setup(); s = add('Dev'); l = app('Meadow-3.2'); k, f = signed(l, s); assert k['status'] == 'done' and 'RubyStore' not in f['info'] and 'RubyFix.dylib' not in f['libs'], 'nothing added unless asked'; k, f = signed(l, s, fixes=True); assert k['status'] == 'done', k; r = f['info']['RubyStore']; assert r['Groups'] == {'group.com.meadowlark.reader': 'group.shared.dev'} and r['OldTeam'] == 'AAAAA11111' and r['Team'] == 'DEVTEAM123' and r['NoCloud'], r; assert f['ents']['com.apple.security.application-groups'] == ['group.shared.dev']; assert 'DEVTEAM123.shared' in f['ents']['keychain-access-groups'], f['ents']
    assert f['main']['dylibs'][-1] == '@executable_path/Frameworks/RubyFix.dylib'; w = f['appex'][0]; assert w['bundle'] == f['bundle'] + '.Widget' and '@executable_path/../../Frameworks/RubyFix.dylib' in w['main']['dylibs'] and w['info']['RubyStore']['Groups'], w['main']['dylibs']
@test
def extensions_dropped(): setup(); s = add('Dev'); l = app('Lantern-5.1'); k, f = signed(l, s, exts='drop'); assert not f['appex'] and not os.path.exists(f['dir'] + '/PlugIns'); assert state()['installed'][0]['exts'] == 0
@test
def a_second_copy(): setup(); s = add('Dev'); l = app('Kite-Notes-2.4'); signed(l, s); signed(l, s, bundle='my.second'); assert sorted(a['bundle'] for a in state()['installed']) == ['app.kite.notes.DEVTEAM123', 'my.second']
@test
def refuses_what_cannot_work():
    setup(); s = add('Dev'); k = job(call('install', lib=app('Locked-1.0'), signer=s, opts={})['job']); assert k['error']['title'] == 'Still encrypted by the App Store' and not k['error']['retry'], k; assert next(x for x in state()['library'] if x['name'] == 'Locked')['encrypted']
    l = app('Too-New-1.0'); k = job(call('install', lib=l, signer=s, opts={})['job']); assert k['error']['title'] == 'Needs iOS 99.0', k; k, f = signed(l, s, anyOS=True); assert k['status'] == 'done' and f['info']['MinimumOSVersion'] == '27.3', f['info']['MinimumOSVersion']
    pick(f'{WEB}/page.ipa'); assert 'web page' in fails('pick', kind='app'); pick(f'{WEB}/SaveSync.dylib'); assert 'another app' in fails('pick', kind='app'); pick(f'{WEB}/Kite-Notes-2.4.ipa'); assert 'not a tweak' in fails('pick', kind='tweak')
@test
def app_inside_a_zip(): setup(); pick(f'{WEB}/wrapped.zip'); l = call('pick', kind='app')['added'][0]; assert state()['library'][0]['name'] == 'Kite Notes'
@test
def install_list_service_down(): setup(down=['api.palera.in']); s = add('Dev'); k = job(call('install', lib=app('Kite-Notes-2.4'), signer=s, opts={})['job']); assert 'install service' in k['error']['title'] and k['error']['fix']['do'] == 'pair', k
@test
def cancel_and_retry(): setup(); s = add('Dev'); l = app('Pocket-Arcade-1.9.4'); native(); j = call('install', lib=l, signer=s, opts={})['job']; until(lambda x: any(e['what'] == 'open.url' for e in native()['native']), 20, 'installer'); call('job.cancel', id=j); until(lambda x: not x['jobs'], 5, 'job to go'); assert not state()['installed'] and not os.listdir(ST + '/work'), os.listdir(ST + '/work'); k, f = signed(l, s); assert k['status'] == 'done'
@test
def nothing_left_behind(): setup(); s = add('Dev'); l = app('Lantern-5.1'); signed(l, s); assert os.listdir(ST + '/work') == [], os.listdir(ST + '/work'); d = call('storage'); assert d['files'] > 40000 and d['other'] == 0, d
@test
def files_not_kept(): setup(); call('settings', keepFiles=False); s = add('Dev'); l = app('Kite-Notes-2.4'); signed(l, s); st = state(); assert not st['library'] and 'lib' not in st['installed'][0] and not os.listdir(ST + '/files'), st['library']
@test
def apps_packed_without_permissions():
    setup(); s = add('Dev')
    for name, attr in (('noperm', 0), ('owner', 0o600 << 16)):
        o = f'/tmp/ruby/{name}.ipa'; a = zipfile.ZipFile(f'{WEB}/Kite-Notes-2.4.ipa'); b = zipfile.ZipFile(o, 'w')
        for i in a.infolist():
            if i.is_dir() or (i.external_attr >> 28) == 0xa: continue
            n = zipfile.ZipInfo(i.filename); n.external_attr = attr; n.create_system = 3 if attr else 0; n.compress_type = 8; b.writestr(n, a.read(i))
        b.close(); pick(o); l = call('pick', kind='app')['added'][0]; k, f = signed(l, s); assert k['status'] == 'done', k
@test
def ios_refuses_the_app():
    open('/tmp/ruby/unsure', 'w').close()
    try:
        for a, n in (('no', 0), ('yes', 1)):
            setup(); s = add('Dev'); l = app('Kite-Notes-2.4'); native(); j = call('install', lib=l, signer=s, opts={})['job']; got = []; until(lambda x: got.extend(e for e in native()['native'] if e['what'] == 'open.url') or got, 40); fetch(got[0]); q = answer(a); assert 'Did Kite Notes install' in q['title'], q; k = job(j); assert len(state()['installed']) == n and (k['status'] == 'done') == bool(n), k
    finally: os.unlink('/tmp/ruby/unsure')
def variant(name, days, devices):
    """The Dev profile again, with other phones in it or another end date."""
    b = open(f'{WEB}/Dev.mobileprovision', 'rb').read(); i, j = b.index(b'<?xml'), b.index(b'</plist>') + 8; d = plistlib.loads(b[i:j]); d['ProvisionedDevices'] = devices; d['Name'] = name; d['ExpirationDate'] += datetime.timedelta(days=days); p = f'/tmp/ruby/{name}.mobileprovision'; open(p, 'wb').write(b[:i] + plistlib.dumps(d) + b[j:]); return p
def know_phone(udid): subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2); st = json.load(open(ST + '/state.json')); st['phone']['udid'] = udid; json.dump(st, open(ST + '/state.json', 'w')); restart(False)
@test
def several_profiles_in_one_zip():
    old = variant('A-old', 40, ['00008110-000000000000AAAA']); z = '/tmp/ruby/several.zip'
    for order in ((old, f'{WEB}/Dev.mobileprovision'), (f'{WEB}/Dev.mobileprovision', old)):
        setup(); know_phone(UDID.replace('-', '').lower()); f = zipfile.ZipFile(z, 'w'); f.write(f'{WEB}/Dev.p12', 'c.p12'); [f.write(p, f'{n}.mobileprovision') for n, p in enumerate(order)]; f.close()
        pick(z); s = call('pick', kind='cert')['signer']; g = state()['signers'][0]; assert g['status'] == 'valid', g; d = call('cert.devices', id=s); assert d['listed'] == [UDID], d; l = app('Kite-Notes-2.4'); k, x = signed(l, s); assert k['status'] == 'done' and x['prof']['ProvisionedDevices'] == [UDID]
@test
def a_doubt_does_not_block_and_a_new_profile_fixes_it():
    setup(); know_phone(UDID); old = variant('A-old', 0, ['00008110-000000000000AAAA']); pick(f'{WEB}/Dev.p12', old); s = call('pick', kind='cert')['signer']; assert state()['signers'][0]['status'] == 'device'; l = app('Kite-Notes-2.4'); native(); call('install', lib=l, signer=s, opts={}); until(lambda x: any(e['what'] == 'open.url' for e in native()['native']), 40, 'iOS to be asked anyway')
    pick(f'{WEB}/Dev.mobileprovision'); r = call('pick', kind='cert'); assert r['signer'] == s, r; assert len(state()['signers']) == 1 and state()['signers'][0]['status'] == 'valid', state()['signers']
@test
def an_app_for_several_chips():
    """jinsb 1.0.7: arm64e only, one version for A12 to A19 and one for A20 Pro. Each phone needs its own to be there."""
    src = '/tmp/ruby/jinsb/jinsb-1.0.7.ipa'
    if not os.path.exists(src): print('       (not here)'); return
    setup(); s = add('Dev'); pick(src); l = call('pick', kind='app')['added'][0]; k, f = signed(l, s); assert k['status'] == 'done' and f['main']['slices'] == [0x80000002, 0x8000000c], (k, f['main'].get('slices')); assert not [x for x in os.listdir(f['dir']) if '.part' in x or x.endswith('.fat')]
    pick(f'{WEB}/SaveSync.dylib'); t = call('pick', kind='tweak')['files']; k, f = signed(l, s, tweaks=t, glass='off', bundle='x.two'); assert k['status'] == 'done' and len(f['main']['slices']) == 2 and '@executable_path/Frameworks/SaveSync.dylib' in f['main']['dylibs'], k
@test
def one_app_id_gets_the_picker_fix():
    b = open(f'{WEB}/Dev.mobileprovision', 'rb').read(); i, j = b.index(b'<?xml'), b.index(b'</plist>') + 8; d = plistlib.loads(b[i:j]); d['Entitlements']['application-identifier'] = 'DEVTEAM123.vip.store.one'; q = '/tmp/ruby/One.mobileprovision'; open(q, 'wb').write(b[:i] + plistlib.dumps(d) + b[j:])
    setup(); pick(f'{WEB}/Dev.p12', q); s = call('pick', kind='cert')['signer']; l = app('Kite-Notes-2.4'); k, f = signed(l, s); assert k['status'] == 'done' and f['ents']['application-identifier'] == 'DEVTEAM123.vip.store.one' and 'RubyStore' not in f['info'], f['ents']
    k, f = signed(l, s, fixes=True); assert f['info']['RubyStore']['Picker'] is True and 'RubyFix.dylib' in f['libs'], f['info'].get('RubyStore')
run()
