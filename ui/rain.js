// Ra1nstore: the same engine and the same facts, on a rainy day. A window over water; how high the water stands is how
// much time is left before the first app expires.
'use strict';
// ---- the drop: fills with the days an app has left ----
(function () {
  const TOP = 10, BOT = 190, P = [];   // the outline, as half widths from top to bottom
  for (let i = 0; i <= 60; i++) { const y = TOP + (BOT - TOP) * i / 60, cy = 126, r = 64; let w; if (y >= cy - 26) w = Math.sqrt(Math.max(0, r * r - (y - cy) * (y - cy))); else { const t = (y - TOP) / (cy - 26 - TOP); w = 20 * (t * t * t - 2 * t * t + t) + 58.5 * (3 * t * t - 2 * t * t * t) + 40 * (t * t * t - t * t); } P.push([y, w]); }
  const half = y => { const k = (y - TOP) / (BOT - TOP) * 60, i = Math.max(0, Math.min(59, Math.floor(k))); return P[i][1] + (P[i + 1][1] - P[i][1]) * (k - i); };
  const path = from => { const l = P.filter(p => p[0] > from), a = [[from, half(from)], ...l]; return a.map(([y, w]) => (100 + w).toFixed(1) + ',' + y.toFixed(1)).concat(a.slice().reverse().map(([y, w]) => (100 - w).toFixed(1) + ',' + y.toFixed(1))); };
  const FULL = 'M' + path(TOP).join('L') + 'Z';
  window.raindrop = o => {
    const size = o.size || 200, lit = Math.max(0, Math.min(7, o.lit == null ? 7 : o.lit)), small = size < 64, y = BOT - (BOT - TOP - 22) * lit / 7, w = half(y), wave = small || lit <= 0 || lit >= 7 ? 0 : 5;
    let s = '<path class="shell" d="' + FULL + '"/>';
    if (lit > 0) { const p = path(y); s += '<path class="water" d="M' + p.join('L') + 'Q' + (100 - w / 2).toFixed(1) + ',' + (y - wave).toFixed(1) + ' 100,' + y.toFixed(1) + 'T' + (100 + w).toFixed(1) + ',' + y.toFixed(1) + 'Z"/>'; }
    s += '<path class="edge" d="' + FULL + '" stroke-width="' + (small ? 13 : size < 120 ? 5 : 3) + '"/>';
    if (!small) s += '<path class="shine" d="M62 128a40 40 0 0 0 20 36" stroke-width="' + (size < 120 ? 7 : 5) + '"/>';
    if (o.center != null && !small) { const t = String(o.center), unit = o.unit && size >= 120, fs = t.length > 3 ? 32 : t.length > 2 ? 42 : 54, b = unit ? 136 : 144; s += '<text class="n" x="100" y="' + b + '" font-size="' + fs + '">' + t.replace(/[&<>]/g, '') + '</text>'; if (unit) s += '<text class="u" x="100" y="' + (b + 18) + '" font-size="13">' + String(o.unit).replace(/[&<>]/g, '') + '</text>'; }
    return '<svg class="gem drop' + (o.busy ? ' busy' : '') + (o.field ? ' field' : '') + '" width="' + size + '" height="' + size + '" viewBox="0 0 200 200" ' + (o.label ? 'role="img" aria-label="' + String(o.label).replace(/["&<>]/g, '') + '"' : 'aria-hidden="true"') + '>' + s + '</svg>';
  };
})();

// ---- the weather: slow rain over hills and water, only while someone can see it ----
window.rainfall = (function () {
  let cv = null, c, W, H, dpr, drops = [], rings = [], level = .3, back = null, raf = 0, last = 0, key = '', pal = {};
  const calm = window.matchMedia('(prefers-reduced-motion: reduce)'), R0 = (a, b) => a + Math.random() * (b - a);
  const seen = () => { if (!rainy() || document.hidden) return null; if (ui.onb) return $('#onb .rainfall'); if (ui.tab !== 'apps' || ui.pages.length) return null; const e = $('#t-apps .rainfall'), s = $('#t-apps .scroll'); return e && s.scrollTop < e.offsetHeight ? e : null; };
  const colors = () => { const g = getComputedStyle(document.documentElement), v = n => g.getPropertyValue(n).trim(); pal = { sky1: v('--sky1'), sky2: v('--sky2'), hill: [v('--hill1'), v('--hill2'), v('--hill3')], water1: v('--pool1'), water2: v('--pool2'), rain: v('--rain') }; };
  function setup() {
    W = cv.clientWidth; H = cv.clientHeight; dpr = Math.min(2, window.devicePixelRatio || 1); cv.width = W * dpr; cv.height = H * dpr; c = cv.getContext('2d'); colors();
    drops = Array.from({ length: Math.round(W * H / 7600) }, () => drop(true)); rings = []; back = null;
  }
  const drop = any => { const z = Math.random(); return { x: R0(-20, W + 40), y: any ? R0(-H, H) : R0(-120, -10), z, v: 230 + 250 * z, l: 9 + 20 * z, land: R0(.06, 1) }; };
  const hills = (g, k, base, amp, f) => { g.beginPath(); g.moveTo(0, H); for (let x = 0; x <= W; x += 6) g.lineTo(x, base - amp * (.5 + .5 * Math.sin(x / W * f + k * 2.1)) - amp * .35 * Math.sin(x / W * f * 2.7 + k)); g.lineTo(W, H); g.closePath(); g.fill(); };
  function scenery(y) {   // sky, three ranges of hills in the mist, and their reflection; drawn once
    const e = document.createElement('canvas'); e.width = cv.width; e.height = cv.height; const g = e.getContext('2d'); g.scale(dpr, dpr);
    let q = g.createLinearGradient(0, 0, 0, y); q.addColorStop(0, pal.sky1); q.addColorStop(1, pal.sky2); g.fillStyle = q; g.fillRect(0, 0, W, y + 1);
    g.save(); g.beginPath(); g.rect(0, 0, W, y); g.clip(); pal.hill.forEach((h, i) => { g.fillStyle = h; hills(g, i + 1, y - 2 - (2 - i) * 13, 52 - i * 13, 5 + i * 2.2); }); g.restore();
    q = g.createLinearGradient(0, y, 0, H); q.addColorStop(0, pal.water1); q.addColorStop(1, pal.water2); g.fillStyle = q; g.fillRect(0, y, W, H - y);
    const n = Math.min(H - y, 74), m = document.createElement('canvas'); m.width = e.width; m.height = Math.max(1, n * dpr); const f = m.getContext('2d'); f.translate(0, m.height); f.scale(1, -1); f.drawImage(e, 0, (y - n) * dpr, e.width, m.height, 0, 0, e.width, m.height);
    for (let i = 0; i < n; i += 2) { g.globalAlpha = .5 * (1 - i / n); g.drawImage(m, 0, i * dpr, e.width, 2 * dpr, Math.sin(i * .9) * i * .05, y + i, W, 2); } g.globalAlpha = 1;
    back = e; back.y = y;
  }
  function frame(t) {
    raf = 0; const e = seen(); if (!e) { cv = null; return; }
    if (t - last < 31 && !calm.matches) { raf = requestAnimationFrame(frame); return; } const dt = Math.min(.05, (t - last) / 1000 || .03); last = t;
    const want = Math.max(0, Math.min(7, +e.dataset.lit || 0)) / 7, th = String(document.documentElement.dataset.theme) + darkMode.matches; if (e !== cv || e.clientWidth !== W || e.clientHeight !== H || th !== key) { const first = e !== cv; cv = e; key = th; if (first) level = calm.matches ? want : Math.max(0, want - .12); setup(); }
    level += (want - level) * Math.min(1, dt * 1.1); const y = Math.round(H * (.9 - .26 * level)); if (!back || Math.abs(back.y - y) >= 1) scenery(y);
    c.setTransform(1, 0, 0, 1, 0, 0); c.drawImage(back, 0, 0); c.scale(dpr, dpr); c.lineCap = 'round'; c.strokeStyle = c.fillStyle = pal.rain;
    for (const r of rings) { r.t += dt; const k = r.t / r.d; if (k >= 1) continue; const d = 1 - k; c.globalAlpha = .75 * d * d; c.lineWidth = 1.3; for (const m of [1, .55]) { c.beginPath(); c.ellipse(r.x, r.y, r.r * k * m, r.r * k * m * r.f, 0, 0, 7); c.stroke(); } } rings = rings.filter(r => r.t < r.d);
    for (let i = 0; i < drops.length; i++) { const p = drops[i], floor = y + (H - y) * p.land; if (!calm.matches) { p.y += p.v * dt; p.x -= p.v * dt * .05; } if (p.y > floor) { if (rings.length < 30) rings.push({ x: p.x, y: floor, t: 0, d: 1.5 + p.land * 1.3, r: 12 + 34 * p.land, f: .2 + .14 * p.land }); drops[i] = drop(); continue; } c.globalAlpha = .13 + .33 * p.z; c.lineWidth = .7 + .7 * p.z; c.beginPath(); c.moveTo(p.x, p.y - p.l); c.lineTo(p.x - p.l * .05, p.y); c.stroke(); }
    c.globalAlpha = 1; if (!calm.matches) raf = requestAnimationFrame(frame);
  }
  document.addEventListener('visibilitychange', () => go()); document.addEventListener('scroll', () => go(), { capture: true, passive: true });
  function go() { if (!raf && seen()) { last = calm.matches ? 0 : performance.now() - 40; raf = requestAnimationFrame(frame); } }
  go.see = () => ({ rings: rings.length, first: rings[0], drops: drops.length, W, H, level, raf, last });
  return go;
})();

// ---- Apps: the window, then a shelf of apps ----
const pane = lit => h`<canvas class="rainfall" data-k="rf" data-lit="${(+lit || 0).toFixed(2)}" aria-hidden="true"></canvas>`;
const shelf = x => {
  const l = life(x), j = S.jobs.find(j => j.status === 'running' && j.app === x.id), t = j ? j.pct + '%' : l.n === 0 ? 'Expired' : l.n === '?' ? 'Unknown' : l.n > 90 ? 'Until ' + new Date(x.expires * 1000).toLocaleDateString([], { month: 'short', year: '2-digit' }).replace(' ', " '") : l.n + ' ' + l.u;
  return h`<button class="spot" data-k="${x.id}" data-do="push" data-arg="app" data-a2="${x.id}" aria-label="${x.name}. ${l.line}">${pic(x.icon, x.name)}${x.update && !j ? h`<span class="new" aria-label="Update ready">${ic('down', 13)}</span>` : ''}<b>${x.name}</b><small class="${l.hot && !j ? 'hot' : ''}">${G({ size: 17, lit: j ? 7 * j.pct / 100 : l.lit })}<span>${t}</span></small></button>`;
};
R.tabs.apps = () => {
  const { s, list, ready, gemo, say, sub, btn, slots } = front(), big = gemo.center != null;
  return h`<section class="hero" data-k="rainhero">${pane(gemo.lit)}<div class="herotop"><h1>RubyStore</h1>${signerBtn(s)}</div>
    <div class="forecast">${big ? h`<p class="big num">${gemo.center}${gemo.unit ? h`<span>${gemo.unit}</span>` : ''}</p>` : ''}<p class="say ${big ? '' : 'lone'}">${say}</p>${sub ? h`<p class="sub">${sub}</p>` : ''}${btn}</div></section>
    <div class="shore" data-k="shore">${nudge()}
    ${list.length ? h`<section class="sec" data-k="inst"><div class="sechead"><h2>Installed</h2>${slots ? h`<span class="side">${slots.used} of ${slots.max} slots used</span>` : ''}</div><div class="shelf">${list.map(shelf)}</div></section>` : ''}
    ${ready.length ? h`<section class="sec" data-k="ready"><div class="sechead"><h2>Ready to install</h2></div><div class="panel">${ready.map(rowLib)}</div></section>` : ''}
    ${asideSec()}</div>`;
};
// ---- Browse: search first, sources as a strip you flick through ----
R.tabs.browse = () => {
  const ups = S.installed.filter(x => x.update); if (!S.sources.length) return V.tabs.browse();
  return h`<div class="tabtop"><h1>Browse</h1><div class="search">${ic('loupe', 20)}<input type="search" placeholder="Search ${plural(S.sources.reduce((n, s) => n + (s.apps || 0), 0), 'app')}" value="${cat.q}" data-in="search" autocapitalize="off" autocorrect="off" enterkeyhint="search" aria-label="Search apps"></div></div>
    ${cat.q ? '' : h`<div class="stream" data-k="srcs">${S.sources.map(s => h`<button data-k="${s.url}" data-do="push" data-arg="source" data-a2="${s.url}">${pic(s.icon, s.name)}<span class="${s.error ? 'hot' : ''}">${s.name}</span></button>`)}<button data-k="+" data-do="sheet" data-arg="addsource"><i>${ic('plus', 24)}</i><span>Add</span></button></div>`}
    ${ups.length && !cat.q ? h`<section class="sec" data-k="ups"><div class="sechead"><h2>Updates</h2>${ups.length > 1 ? h`<button class="side" data-do="updateAll">Update all</button>` : ''}</div><div class="panel">${ups.map(x => h`<div class="row" data-k="${x.id}"><button class="main" data-do="push" data-arg="app" data-a2="${x.id}">${pic(x.icon, x.name)}<span class="tx"><b>${x.name}</b><small>${x.version} to ${x.update.version}${x.update.notes ? '. ' + x.update.notes : ''}</small></span></button>${getBtn({ bundle: x.orig, source: x.src })}</div>`)}</div></section>` : ''}
    <section class="sec" data-k="all"><div class="sechead"><h2>${cat.q ? 'Results' : 'New and updated'}</h2></div>${!cat.items ? h`<p class="empty">Loading…</p>` : !cat.items.length ? h`<p class="empty">${cat.q ? 'No app matches “' + cat.q + '” in your sources.' : 'These sources have no apps yet.'}</p>` : h`<div class="panel">${cat.items.map(rowCat)}</div>`}${cat.items && cat.items.length < cat.total ? h`<button class="quiet" data-do="moreCat">Show more</button>` : ''}</section>`;
};
R.dock = () => {
  const n = S.installed.filter(x => x.update).length, t = (k, i, l) => h`<button data-do="go" data-arg="${k}" ${ui.tab === k ? raw('aria-current="page"') : ''}>${ic(i, 25)}<span>${l}</span>${k === 'browse' && n ? h`<span class="badge">${n}</span>` : ''}</button>`;
  return h`<nav class="tide" aria-label="Main">${t('apps', 'drop', 'Apps')}${t('browse', 'loupe', 'Browse')}<button class="add" data-do="sheet" data-arg="add">${ic('plus', 25)}<span>Add</span></button>${t('settings', 'umbrella', 'Settings')}</nav>`;
};
R.onb = o => h`${pane(o.step === 'welcome' ? 5 : o.step === 'done' ? 7 : 2.5)}${V.onb(o)}`;

// ---- choosing between the two ----
const RUBY = raw('Ruby<wbr>Store');
V.pages.skin = () => {
  const on = rainy() ? 'rain' : 'ruby', home = S.app.home || 'RubyStore', card = (k, n, d) => h`<button class="skin ${k}" role="radio" aria-checked="${tf(on === k)}" data-do="skin" data-arg="${k}"><span class="shot" aria-hidden="true"><i></i><i></i><i></i></span><span class="tx"><b>${n}</b><small>${d}</small></span><span class="radio">${on === k ? ic('check', 24) : ''}</span></button>`;
  return h`${nav('Store')}<div class="ptitle"><h1>Two stores, one engine</h1><p>Your apps, signers and settings are the same in both. Only the name, the layout and the mood change.</p></div>
    <div class="skins" role="radiogroup">${card('ruby', RUBY, 'Bright and sharp. A cut gem counts the days.')}${card('rain', 'Ra1nstore', 'Slow and quiet. Rain on water counts the days.')}</div>
    ${home !== brand() && S.signers.some(s => !bad(s)) ? h`<div class="group with-lead" style="margin-top:18px">${item('pen', 'Rename it on the Home Screen', { do: 'rename', sub: 'iOS only changes that name when the app is signed again. Everything in it stays' })}</div>` : ''}`;
};
A.rename = () => sheet('selfsign');
A.skin = k => {
  if (k === (rainy() ? 'rain' : 'ruby')) return; const v = document.createElement('div'); v.className = 'veil ' + k; root.appendChild(v); buzz('firm');
  setTimeout(() => { S.settings.skin = k; quiet(act('settings', { skin: k })); quiet(call('icon', { k: ICONS[k][0][0] })); A.state(); draw(); setTimeout(() => { v.classList.add('off'); setTimeout(() => v.remove(), 620); }, 160); }, 420);
};
