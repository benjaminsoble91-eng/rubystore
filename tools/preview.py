# Packs the UI and the pretend engine into one page for a browser.
import base64, re, sys, os
U = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'ui')
r = lambda f: open(os.path.join(U, f), encoding='utf-8').read()
b = lambda f, m: 'data:%s;base64,%s' % (m, base64.b64encode(open(os.path.join(U, f), 'rb').read()).decode())
css = r('app.css').replace('url("jost.woff2")', 'url("%s")' % b('jost.woff2', 'font/woff2'))
js = '\n'.join(r(f) for f in ('demo.js', 'gem.js', 'core.js', 'views.js', 'views2.js')).replace('</script', '<\\/script')
for k in ('round', 'emerald', 'night', 'paper'):
    js = js.replace("'img/icon-%s.png'" % k, "'%s'" % b('img/icon-%s.png' % k, 'image/png'))
imgs = '{' + ','.join("%s:'%s'" % (k, b('img/icon-%s.png' % k, 'image/png')) for k in ('round', 'emerald', 'night', 'paper')) + '}'
js = js.replace('src="img/icon-${k}.png"', 'src="${raw(DEMO_ICONS[k])}"')
frame = '''
.hero::after { content: "Demo. These apps are made up."; display: block; margin-top: 16px; font-size: .8rem; color: var(--onfield2); }
.side { display: none; }
@media (min-width: 620px) {
  body { overflow: auto; background: #6d001f; display: grid; grid-template-columns: auto; place-content: center; gap: 56px; min-height: 100%; height: auto; padding: 24px; }
  #app { position: relative; inset: auto; width: 402px; height: min(874px, calc(100vh - 48px)); border-radius: 56px; box-shadow: 0 0 0 11px #1c0209, 0 0 0 12.5px #a8516b, 0 40px 80px rgba(20, 0, 6, .5); --top: 50px; --bottom: 20px; }
  #app::after { content: ""; position: absolute; z-index: 60; top: 12px; left: 50%; width: 112px; height: 32px; margin-left: -56px; border-radius: 17px; background: #1c0209; pointer-events: none; }
}
@media (min-width: 900px) {
  body { grid-template-columns: 402px 300px; align-items: center; }
  .side { display: block; color: #fff; } .side h1 { font-size: 2.3rem; font-weight: 700; line-height: 1.04; } .side p { color: #ffc7d4; margin-top: 12px; line-height: 1.5; } .side .btn { margin-top: 22px; }
}
'''
page = f'''<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>RubyStore preview</title>
<meta name="claude:search" content="A tappable preview of RubyStore, an iPhone app that signs and installs other apps with an Apple ID or a certificate. You can walk through installing, refreshing, signers, sources and settings on made-up apps. Ruby red with a seven-facet gem that shows days left. Also called a sideloader or app signer mockup.">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<style>
{css}
{frame}
</style>
</head>
<body>
<script>const DEMO_ICONS = {imgs};</script>
<script>
{js}
</script>
<script>
{{ // the panel beside the phone on wide screens
  const side = document.createElement('div'); side.className = 'side';
  side.innerHTML = '<h1>Try RubyStore</h1><p>This is the app\\'s real interface with a pretend iPhone behind it. Tap anything. Nothing here signs or installs.</p><button class="btn silk" id="replay">Replay first-time setup</button>';
  document.body.appendChild(side);
  document.getElementById('replay').addEventListener('click', () => {{ popAll(); while (ui.sheets.length) shut(); ui.onb = {{ step: 'welcome' }}; draw(); }});
}}
</script>
</body>
</html>
'''
open(sys.argv[1], 'w', encoding='utf-8').write(page); print(len(page))
