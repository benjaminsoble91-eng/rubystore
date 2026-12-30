from certlib import *
import hashlib
R2 = 'http://127.0.0.1:8781'
def call2(m, **p): r = post(R2 + '/call', {'m': m, 'p': p}); assert 'error' not in r, r; return r['ok']
def installed_copy(signer_name, pw=None, keep=True):
    """RubyStore the way it sits on the phone: signed, with its profile, running from that folder."""
    setup(); s = add(signer_name, pw); l = app('RubyStore-real'); k, f = signed(l, s); d = tempfile.mkdtemp(dir='/tmp/ruby') + '/RubyStore.app'; shutil.copytree(f['dir'], d, symlinks=True); call('library.delete', id=l); subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2); st = json.load(open(ST + '/state.json')); st['installed'] = []; json.dump(st, open(ST + '/state.json', 'w')); restart(False, path=d, bundle=f['bundle']); return s, d, f
def second(path, bundle):
    shutil.rmtree('/tmp/ruby/state2', ignore_errors=True); c = json.load(open('/tmp/ruby/dev.json')); c.update(dir='/tmp/ruby/state2', port=8781, path=path, bundle=bundle); json.dump(c, open('/tmp/ruby/dev3.json', 'w')); p = subprocess.Popen(['/home/claude/ruby/core/target/debug/rubydev', '/tmp/ruby/dev3.json'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL); assert b'ready' in p.stdout.readline(); return p
def installer(j): got = []; until(lambda x: got.extend(e for e in native()['native'] if e['what'] == 'open.url') or got or next((k for k in x['jobs'] if k['id'] == j and k['status'] == 'failed'), None), 60, 'installer'); assert got, next(k for k in state()['jobs'] if k['id'] == j); m, d = fetch(got[0]); return d, verify.app(d, UDID, '27.3.1')
@test
def knows_itself(): s, d, f = installed_copy('Dev'); a = state()['installed'][0]; assert a['self'] and a['signer'] == s and a['bundle'] == f['bundle'] and a['expires'] > time.time() + 200 * 86400 and len(a['cert']) == 64, a
@test
def signs_itself_again_in_place(): s, d, f = installed_copy('Dev'); native(); j = call('self.sign', signer=s)['job']; d2, g = installer(j); assert g['bundle'] == f['bundle'] and g['info']['CFBundleShortVersionString'] == '1.0', g['bundle']; k = job(j); assert k['status'] == 'done', k; assert any(e['what'] == 'exit' for e in native()['native'])
@test
def moves_to_another_certificate():
    s, d, f = installed_copy('Dev'); s2 = add('Northwind', 'sesame'); l = app('Kite-Notes-2.4'); pick(f'{WEB}/SaveSync.dylib'); t = call('pick', kind='tweak')['files']; signed(l, s, tweaks=t); call('source.add', url='https://orchard.example/apps.json'); call('settings', theme='dark'); native(); j = call('self.sign', signer=s2)['job']; d2, g = installer(j); assert g['bundle'] != f['bundle'] and g['bundle'].endswith('8WQ4LM2R7Z'), g['bundle']
    o = []; until(lambda x: o.extend(e for e in native()['native'] if e['what'] == 'open.app') or o, 30, 'the new copy to open'); u = o[0]['with']['url']; assert u.startswith(next(x['CFBundleURLSchemes'][0] for x in g['info']['CFBundleURLTypes'] if x['CFBundleURLSchemes'][0].startswith('ruby') and x['CFBundleURLSchemes'][0] != 'rubystore') + '://handover?'), u
    p = second(d2, g['bundle'])
    try:
        call2('link', url=u); t0 = time.time()
        while time.time() - t0 < 30 and not (call2('hello')['signers'] and any(j['status'] == 'done' for j in call2('hello')['jobs'])): time.sleep(.1)
        a, b = state(), call2('hello'); assert [x['title'] for x in b['signers']] == [x['title'] for x in a['signers']] and b['settings']['theme'] == 'dark' and b['sources'][0]['name'] == 'Open Orchard' and [x['name'] for x in b['library']] == ['Kite Notes'], b['signers']; mine = next(x for x in b['installed'] if x['self']); assert mine['bundle'] == g['bundle'] and mine['signer'] == s2, mine; kite = next(x for x in b['installed'] if not x['self']); assert kite['opts']['tweaks'][0]['path'].startswith('/tmp/ruby/state2/tweaks/') and os.path.exists(kite['opts']['tweaks'][0]['path']), kite['opts']; assert len(b['installed']) == 2
        x = json.loads(urllib.request.urlopen(R2 + '/__secrets').read()); assert {f'cert.{s}', f'prof.{s}', f'cert.{s2}', f'prof.{s2}'} <= set(x), list(x); k = job(j); assert k['status'] == 'done' and 'delete this one' in k['doneText'], k; assert os.path.exists('/tmp/ruby/state2/files/' + b['library'][0]['file'])
        try: urllib.request.urlopen('http://127.0.0.1:' + u.split('port=')[1].split('&')[0] + '/' + u.split('key=')[1] + '/list', timeout=2); raise AssertionError('the handover server is still open')
        except OSError: pass
    finally: p.kill()
@test
def a_stranger_cannot_fetch_it(): restart(); call('link', url='rubystore://handover?port=1&key=abc'); k = until(lambda x: x['jobs'], 5)[0]; assert job(k['id'])['error']['text'] == 'That link is not from RubyStore.'
@test
def updates_itself():
    s, d, f = installed_copy('Dev'); up = f'{WEB}/update.json'
    try:
        b = open(f'{WEB}/RubyStore-1.1.ipa', 'rb').read(); json.dump({'version': '1.1', 'url': 'https://orchard.example/RubyStore-1.1.ipa', 'sha256': '0' * 64}, open(up, 'w')); j = call('self.update')['job']; k = job(j); assert k['error']['title'] == 'The download is not right', k; json.dump({'version': '1.1', 'url': 'https://orchard.example/RubyStore-1.1.ipa', 'sha256': hashlib.sha256(b).hexdigest()}, open(up, 'w')); call('job.clear', id=j); native(); j = call('self.update')['job']; d2, g = installer(j); assert g['bundle'] == f['bundle'] and g['version'] == '1.1', (g['bundle'], g['version']); assert job(j)['status'] == 'done'; assert state()['selfUpdate']['version'] == '1.1'
    finally: os.remove(up)
@test
def name_follows_the_look():
    s, d, f = installed_copy('Dev'); assert state()['settings']['skin'] == 'ruby'; call('settings', skin='rain'); native(); j = call('self.sign', signer=s)['job']; d2, g = installer(j); assert g['name'] == 'Ra1nstore' and g['bundle'] == f['bundle'], (g['name'], g['bundle']); assert job(j)['status'] == 'done'
    for k in ('rain', 'rainnight', 'ripple', 'pane'): assert k in g['info']['CFBundleIcons']['CFBundleAlternateIcons'] and os.path.exists(f'{d2}/Icon-{k}60x60@3x.png'), k
    call('settings', skin='ruby'); native(); j = call('self.sign', signer=s)['job']; d2, g = installer(j); assert g['name'] == 'RubyStore', g['name']; job(j)
@test
def survives_a_restart(): setup(); call('settings', skin='rain'); time.sleep(.3); restart(wipe=False); assert state()['settings']['skin'] == 'rain'; call('settings', skin='ruby'); assert state()['settings']['skin'] == 'ruby'

@test
def certificate_for_other_phones_without_pairing():
    s, d, f = installed_copy('Dev'); o = add('Other', '1'); g = next(x for x in state()['signers'] if x['id'] == o); assert g['status'] == 'device', g; g = next(x for x in state()['signers'] if x['id'] == s); assert g['status'] == 'valid', g
    call('cert.check', id=s); assert next(x for x in state()['signers'] if x['id'] == s)['status'] == 'valid'
@test
def an_update_signed_by_someone_else_brings_everything_along():
    """Put on by another sideloader: its team is not among the signers, so the update becomes a second app."""
    s, d, f = installed_copy('Dev'); call('signer.remove', id=s); s2 = add('Northwind', 'sesame'); app('Kite-Notes-2.4'); call('settings', theme='dark', skin='rain'); up = f'{WEB}/update.json'; b = open(f'{WEB}/RubyStore-1.1.ipa', 'rb').read()
    try:
        json.dump({'version': '1.1', 'url': 'https://orchard.example/RubyStore-1.1.ipa', 'sha256': hashlib.sha256(b).hexdigest()}, open(up, 'w')); native(); j = call('self.update')['job']; d2, g = installer(j); assert g['bundle'] != f['bundle'], g['bundle']
        o = []; until(lambda x: o.extend(e for e in native()['native'] if e['what'] == 'open.app') or o, 30, 'the new copy to open'); u = o[0]['with']['url']; p = second(d2, g['bundle'])
        try:
            urllib.request.urlopen(urllib.request.Request(R2 + '/call', data=json.dumps({'m': 'link', 'p': {'url': u}}).encode())).read(); t0 = time.time()
            while time.time() - t0 < 30 and not any(j['status'] == 'done' for j in call2('hello')['jobs']): time.sleep(.1)
            b = call2('hello'); assert [x['id'] for x in b['signers']] == [s2] and b['settings']['theme'] == 'dark' and b['settings']['skin'] == 'rain' and [x['name'] for x in b['library']] == ['Kite Notes'], b; assert job(j)['status'] == 'done'; assert not any(e['what'] == 'exit' for e in native()['native'])
        finally: p.kill()
    finally: os.remove(up)
@test
def a_copy_already_in_use_is_asked_first():
    s, d, f = installed_copy('Dev'); s2 = add('Northwind', 'sesame'); call('settings', theme='dark'); native(); j = call('self.sign', signer=s2)['job']; d2, g = installer(j); o = []; until(lambda x: o.extend(e for e in native()['native'] if e['what'] == 'open.app') or o, 30); u = o[0]['with']['url']; p = second(d2, g['bundle'])
    try:
        ipa = copy(f'{WEB}/Kite-Notes-2.4.ipa'); call2('opened', name='Kite.ipa', path=ipa); t0 = time.time()
        while not call2('hello')['library'] and time.time() - t0 < 20: time.sleep(.1)
        call2('link', url=u)
        while not call2('hello')['ask'] and time.time() - t0 < 30: time.sleep(.1)
        q = call2('hello')['ask']; assert 'other copy' in q['title'], q; call2('answer', id=q['id'], value='yes')
        while time.time() - t0 < 40 and call2('hello')['settings'].get('theme') != 'dark': time.sleep(.1)
        assert call2('hello')['settings']['theme'] == 'dark' and len(call2('hello')['signers']) == 2
    finally: p.kill()
run()
