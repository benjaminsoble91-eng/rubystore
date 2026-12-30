import json, urllib.request, threading, time, subprocess, os, shutil, sys, traceback
R = 'http://127.0.0.1:8780'; F = 'http://127.0.0.1:8700'; WEB = '/tmp/ruby/web'; ST = '/tmp/ruby/state'
class Err(Exception): pass
def post(u, d): return json.loads(urllib.request.urlopen(urllib.request.Request(u, data=json.dumps(d).encode()), timeout=120).read() or b'null')
def call(m, **p):
    r = post(R + '/call', {'m': m, 'p': p})
    if 'error' in r: raise Err(r['error']['text'])
    return r['ok']
def fails(m, **p):
    try: r = call(m, **p)
    except Err as e: return str(e)
    raise AssertionError(f'{m} should have failed, got {r}')
def bg(m, **p):
    o = {}
    def go():
        try: o['ok'] = call(m, **p)
        except Exception as e: o['err'] = str(e)
    t = threading.Thread(target=go, daemon=True); t.start(); o['t'] = t; return o
def end(o, s=60): o['t'].join(s); assert not o['t'].is_alive(), 'still running'; return o
state = lambda: call('hello')
def until(f, s=20, what=''):
    t = time.time()
    while time.time() - t < s:
        x = f(state())
        if x: return x
        time.sleep(.05)
    raise AssertionError('waited for ' + (what or 'something') + ': ' + json.dumps({k: state()[k] for k in ('jobs', 'ask')})[:900])
question = lambda s=20: until(lambda x: x['ask'], s, 'a question')
def answer(v): q = question(); call('answer', id=q['id'], value=v); return q
apple = lambda **d: post(F + '/__ctl/', d); native = lambda: json.loads(urllib.request.urlopen(R + '/__native').read()); pick = lambda *f: post(R + '/__pick', [{'name': os.path.basename(x), 'path': copy(x)} for x in f])
def copy(x): p = f'/tmp/ruby/pick/in-{time.time_ns()}'; os.makedirs(p); d = f'{p}/{os.path.basename(x)}'; shutil.copy(x, d); return d
def job(id, s=60): return until(lambda x: next((j for j in x['jobs'] if j['id'] == id and j['status'] in ('done', 'failed')), None), s, 'job ' + id)
_p = {}
def restart(wipe=True, **conf):
    subprocess.run(['pkill', '-x', 'rubydev']); time.sleep(.2)
    if wipe: shutil.rmtree(ST, ignore_errors=True)
    c = json.load(open('/tmp/ruby/dev.json')); c.update(conf); json.dump(c, open('/tmp/ruby/dev2.json', 'w')); _p['p'] = subprocess.Popen(['/home/claude/ruby/core/target/debug/rubydev', '/tmp/ruby/dev2.json'], stdout=subprocess.PIPE, stderr=open('/tmp/ruby/dev.log', 'a')); assert b'ready' in _p['p'].stdout.readline()
T = []
def test(f): T.append(f); return f
def run():
    pick_ = sys.argv[1:]; bad = 0
    for f in T:
        if pick_ and not any(p in f.__name__ for p in pick_): continue
        t = time.time()
        try: f(); print(f'  ok   {f.__name__} ({time.time() - t:.1f}s)', flush=True)
        except Exception as e: bad += 1; print(f'  FAIL {f.__name__}: {e}'); traceback.print_exc(limit=-3); print('\n'.join(call('logs')[:14]))
    left = [d for d in os.listdir('/tmp/ruby/pick') if d.startswith('in-')]; print('picked files left behind:', len(left))
    print('all good' if not bad else f'{bad} failed'); sys.exit(bad > 0)
