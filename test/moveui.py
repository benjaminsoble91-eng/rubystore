# What a person sees in the new copy while everything moves in. usage: moveui.py [relaunch]
from certlib import *
exec(open('/home/claude/ruby/test/move.py').read().split('@test')[0].split('import hashlib')[1])
s, d, f = installed_copy('Dev'); s2 = add('Northwind', 'sesame'); app('Kite-Notes-2.4'); call('settings', theme='dark'); native(); j = call('self.sign', signer=s2)['job']; d2, g = installer(j); o = []; until(lambda x: o.extend(e for e in native()['native'] if e['what'] == 'open.app') or o, 30); p = second(d2, g['bundle'])
try:
    open('/tmp/ruby/mv.js', 'w').write("""require('/home/claude/ruby/test-ui.js')(async (p, shot) => { await p.getByText('Get started').waitFor(); await shot('mv0'); await p.evaluate(u => call('link', { url: u }), process.argv[2]); await p.waitForTimeout(300); await shot('mv1'); await p.waitForTimeout(6000); await shot('mv2'); console.log('after the move, welcome screen up:', await p.evaluate(() => !!ui.onb), '| signers here:', await p.evaluate(() => S.signers.length)); await p.reload(); await p.waitForTimeout(1500); await shot('mv3'); console.log('after reopening, welcome screen up:', await p.evaluate(() => !!ui.onb)); }, { url: 'http://127.0.0.1:8781/' });""")
    r = subprocess.run(['node', '/tmp/ruby/mv.js', o[0]['with']['url']], capture_output=True, text=True); print(r.stdout, r.stderr[-800:]); assert 'after the move, welcome screen up: false | signers here: 2' in r.stdout and 'after reopening, welcome screen up: false' in r.stdout; print('all good')
finally: p.kill()
