from certlib import *
import random
def make_big():
    f = '/tmp/ruby/web/Huge-1.0.ipa'
    if os.path.exists(f): return
    d = tempfile.mkdtemp(dir='/tmp/ruby'); subprocess.run(['unzip', '-q', f'{WEB}/Lantern-5.1.ipa', '-d', d], check=True); a = f'{d}/Payload/Lantern.app'; r = random.Random(1)
    for i in range(3): open(f'{a}/level{i}.pak', 'wb').write(os.urandom(1 << 20) * 400)          # 1.2 GB in three files
    for i in range(9000): p = f'{a}/art/{i % 90}'; os.makedirs(p, exist_ok=True); open(f'{p}/{i}.png', 'wb').write(r.randbytes(r.randint(200, 9000)))
    subprocess.run(['zip', '-qr', '-1', f, 'Payload'], cwd=d, check=True)
def peak(): return int(subprocess.run(['ps', '-o', 'rss=', '-p', _pid()], capture_output=True, text=True).stdout or 0) / 1024
top = [0]
def _pid(): return subprocess.run(['pgrep', '-x', 'rubydev'], capture_output=True, text=True).stdout.split()[0]
@test
def huge_app():
    make_big(); setup(); s = add('Dev'); t = time.time(); pick(f'{WEB}/Huge-1.0.ipa'); l = call('pick', kind='app')['added'][0]; print(f'       added in {time.time() - t:.1f}s, {os.path.getsize(f"{WEB}/Huge-1.0.ipa") / 1e6:.0f} MB file'); base = peak(); native(); t = time.time(); j = call('install', lib=l, signer=s, opts={}, save=True)['job']; seen = []
    while True:
        k = next(x for x in state()['jobs'] if x['id'] == j)
        if not seen or seen[-1][1] != k['msg']: seen.append((round(time.time() - t, 1), k['msg'], k['pct']))
        if k['status'] in ('done', 'failed'): break
        top[0] = max(top[0], peak()); time.sleep(.03)
    print('      ', seen); assert k['status'] == 'done', k; print(f'       signed in {time.time() - t:.1f}s, memory {base:.0f} MB, at most {top[0]:.0f} MB')
    f = max((f'{ST}/shared/{x}' for x in os.listdir(ST + '/shared')), key=os.path.getmtime); d = tempfile.mkdtemp(dir='/tmp/ruby'); subprocess.run(['unzip', '-q', f, '-d', d], check=True); x = verify.app(f'{d}/Payload/' + os.listdir(d + '/Payload')[0], UDID, '27.3.1'); print('       passes the strict check:', x['bundle'])
run()
