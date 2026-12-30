#!/usr/bin/python3.12
"""The packaged screens in WebKit, the iPhone's browser engine, wired the way the app wires them: ruby:// pages with the
app's own security rules, and messages through webkit.messageHandlers. Behind them runs the real engine (rubydev)."""
import gi, json, os, sys, threading, time, urllib.request, re, shutil
gi.require_version('Gtk', '3.0'); gi.require_version('WebKit2', '4.1'); gi.require_version('Soup', '3.0')
from gi.repository import Gtk, WebKit2, GLib, Gio, Soup
UI = '/home/claude/ruby/out/Payload/RubyStore.app/ui'; R = 'http://127.0.0.1:8780'; ST = '/tmp/ruby/state'; W, H = int(os.environ.get('WD', 440)), int(os.environ.get('H', 956)); T = {'html': 'text/html', 'css': 'text/css', 'js': 'text/javascript', 'png': 'image/png', 'woff2': 'font/woff2'}
CSP = re.search(r'Content-Security-Policy"\] = @"([^"]+)"', open('/home/claude/ruby/ios/main.m').read()).group(1); native = []; errors = []; served = []
def post(u, d): return json.loads(urllib.request.urlopen(urllib.request.Request(u, data=json.dumps(d).encode()), timeout=60).read() or b'null')
def scheme(q):
    p = q.get_path(); served.append(p); f = f'{ST}/icons/{os.path.basename(p)}' if p.startswith('/icon/') else UI + p; ok = os.path.isfile(f); b = open(f, 'rb').read() if ok else b''; e = p.rsplit('.', 1)[-1]
    r = WebKit2.URISchemeResponse.new(Gio.MemoryInputStream.new_from_bytes(GLib.Bytes.new(b)), len(b)); r.set_status(200 if ok else 404); r.set_content_type(T.get(e, 'application/octet-stream')); h = Soup.MessageHeaders.new(Soup.MessageHeadersType.RESPONSE)
    if e == 'html': h.append('Content-Security-Policy', CSP)
    h.append('Cache-Control', 'no-store'); r.set_http_headers(h); q.finish_with_response(r)
ctx = WebKit2.WebContext.new_ephemeral(); ctx.register_uri_scheme('ruby', scheme); ctx.set_sandbox_enabled(False); ucm = WebKit2.UserContentManager()
js = lambda s: web.evaluate_javascript(s, -1, None, None, None, None)
def message(m, r):
    d = json.loads(r.get_js_value().to_string())
    if d['m'] in ('haptic', 'ready', 'look'): native.append((d['m'], d['p'])); return
    def go(): x = post(R + '/call', {'m': d['m'], 'p': d['p']}); x.pop('id', None); GLib.idle_add(lambda: js(f"Ruby.reply({d['id']},{json.dumps(x)})") and False)
    threading.Thread(target=go, daemon=True).start()
ucm.connect('script-message-received::ruby', message); ucm.register_script_message_handler('ruby')
web = WebKit2.WebView(web_context=ctx, user_content_manager=ucm); s = web.get_settings(); s.set_enable_write_console_messages_to_stdout(True); s.set_hardware_acceleration_policy(WebKit2.HardwareAccelerationPolicy.NEVER); win = Gtk.OffscreenWindow(); win.set_default_size(W, H); web.set_size_request(W, H); win.add(web); win.show_all()
def events():
    for l in urllib.request.urlopen(R + '/events'):
        if l.startswith(b'data: '): e = json.loads(l[6:]); GLib.idle_add(lambda e=e: js(f"Ruby.emit('{e['t']}',{json.dumps(e['d'])})") and False)
threading.Thread(target=events, daemon=True).start()
def wait(sec): t = time.time(); [Gtk.main_iteration_do(False) or time.sleep(.004) for _ in iter(lambda: time.time() - t < sec, False)]
def value(x, secs=5):
    o = {}
    def done(w, r):
        try: o['v'] = json.loads(w.evaluate_javascript_finish(r).to_string())
        except Exception as e: o['v'] = f'ERR {e}'
    web.evaluate_javascript(f'JSON.stringify({x})', -1, None, None, None, done); t = time.time()
    while 'v' not in o and time.time() - t < secs: Gtk.main_iteration_do(False); time.sleep(.002)
    return o.get('v')
def shot(n):
    o = {}; web.get_snapshot(WebKit2.SnapshotRegion.VISIBLE, WebKit2.SnapshotOptions.NONE, None, lambda w, r: o.__setitem__('s', w.get_snapshot_finish(r))); t = time.time()
    while 's' not in o and time.time() - t < 8: Gtk.main_iteration_do(False); time.sleep(.002)
    o['s'].write_to_png(f'/tmp/w_{n}.png')
def tap(sel, txt=None): r = value(f"(()=>{{const l=[...document.querySelectorAll({json.dumps(sel)})].filter(e=>e.offsetParent!==null&&({json.dumps(txt)}===null||e.textContent.includes({json.dumps(txt)})));const e=l[l.length-1];if(!e)return 'missing';e.click();return 'ok'}})()"); assert r == 'ok', (sel, txt, r); wait(.6)
def see(t, secs=10):
    e = time.time() + secs
    while time.time() < e:
        if value(f"document.body.innerText.includes({json.dumps(t)})"): return
        wait(.1)
    raise AssertionError(f'never saw {t!r}: ' + str(value('document.body.innerText'))[:400])
def fill(sel, v): value(f"(()=>{{const e=[...document.querySelectorAll({json.dumps(sel)})].pop();e.focus();e.value={json.dumps(v)};e.dispatchEvent(new Event('input',{{bubbles:true}}));return 1}})()"); wait(.2)
def pick(*f): post(R + '/__pick', [{'name': os.path.basename(x), 'path': shutil.copy('/tmp/ruby/web/' + x, f'/tmp/ruby/pick/{time.time_ns()}-{os.path.basename(x)}')} for x in f])
if __name__ == '__main__':
    web.load_uri('ruby://app/index.html'); see('Get started'); wait(.8); shot('1'); print('bridge:', value('Bridge.mode'), '| origin:', value('location.origin'), '| told the app:', native); print('font loaded:', value("document.fonts.check('700 20px Jost') && [...document.fonts].map(f=>f.family+' '+f.status)")); assert value('Bridge.mode') == 'native' and any(n[0] == 'ready' for n in native) and any(n[0] == 'look' and n[1]['bar'] == 'light' for n in native)
    tap('button', 'Get started'); pick('Northwind.p12', 'Northwind.mobileprovision'); tap('.choice', 'Certificate'); see('Certificate password'); wait(.4); shot('2'); fill('#cp', 'sesame'); value("(()=>{document.querySelector('form[data-sub=certPw]').requestSubmit();return 1})()"); see('You are all set'); wait(.5); shot('3'); tap('button', 'Start using'); wait(.7); shot('4')
    pick('Kite-Notes-2.4.ipa'); tap('.dock .add'); tap('.sheet .item', 'Choose a file'); see('Sign with'); wait(.7); shot('5'); print('app icon shown:', value("[...document.querySelectorAll('.sheet img')].map(i=>i.naturalWidth)")); tap('.sheet .btn', 'Install'); see('Tap Install'); wait(.4); shot('6'); tap('.sheet button', 'Cancel'); wait(.5)
    value("(()=>{Ruby.emit('keyboard',{h:336});return 1})()"); wait(.3); tap('.bar button', 'Settings'); wait(.3); shot('7'); value("(()=>{Ruby.emit('keyboard',{h:0});return 1})()"); tap('.item', 'App icon'); see('Emerald cut'); wait(.6); shot('8'); print('icons:', value("[...document.querySelectorAll('.icons img')].map(i=>i.naturalWidth)")); tap('.page .back'); wait(.6); print('status bar:', [n[1] for n in native if n[0] == 'look']); print('haptics sent:', sum(n[0] == 'haptic' for n in native)); print('files served:', sorted(set(served))[:20])
