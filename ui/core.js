// RubyStore UI core: safe templates, DOM morphing, the bridge to the engine, tabs / pages / sheets.
'use strict';
class Raw { constructor(s) { this.s = s; } }
const esc = v => String(v == null ? '' : v).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const out = v => v == null || v === false || v === true ? '' : v instanceof Raw ? v.s : Array.isArray(v) ? v.map(out).join('') : esc(v);
const h = (s, ...v) => { let o = s[0]; for (let i = 0; i < v.length; i++) o += out(v[i]) + s[i + 1]; return new Raw(o); };   // everything interpolated is escaped unless it came from h or raw
const raw = s => new Raw(s), tf = b => b ? 'true' : 'false';
const $ = (q, r) => (r || document).querySelector(q);

// ---- icons ----
const ICON = {
  drop: 'M12 3s6.5 7.2 6.5 11.5a6.5 6.5 0 0 1-13 0C5.5 10.2 12 3 12 3zM9 15a3 3 0 0 0 3 3', umbrella: 'M3 12.5a9 9 0 0 1 18 0zM12 3.5V2.5M12 12.5v6.3a2 2 0 0 1-4 0',
  gem: 'M6.5 4h11L22 10 12 21 2 10zM2 10h20M8.7 4.2 7.6 10 12 20.6 16.4 10l-1.1-5.8', loupe: 'M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.3 15.3 21 21', sliders: 'M4 7.5h8M18 7.5h2M4 16.5h2M12 16.5h8M15 5v5M9 14v5', plus: 'M12 4v16M4 12h16',
  key: 'M8 20a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM11.3 12.2 20 3.5M15.8 7.7l3 3', cert: 'M11 21H5V3h9.5L19 7.5V11M8.5 9H14M8.5 13H11M16.5 18.5a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM14.7 18l-.7 4.2 2.5-1.4 2.5 1.4-.7-4.2', person: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.3 20.5c.7-3.8 3.7-6 7.7-6s7 2.2 7.7 6',
  file: 'M6 3h8.5L19 7.5V21H6zM14 3v5h5', link: 'M10 14a4 4 0 0 0 5.7 0l3.4-3.4a4 4 0 0 0-5.7-5.7l-1.3 1.3M14 10a4 4 0 0 0-5.7 0l-3.4 3.4a4 4 0 0 0 5.7 5.7l1.3-1.3', refresh: 'M19.6 12a7.6 7.6 0 1 1-2.2-5.4L20 9.2M20 4.2v5h-5', trash: 'M4.5 7h15M9.3 7V4h5.4v3M6.4 7l1 14h9.2l1-14M10 11v6M14 11v6', share: 'M12 15V3.5M7.4 8 12 3.5 16.6 8M7 12H5v9h14v-9h-2',
  chev: 'M9 5l7 7-7 7', back: 'M15 5l-7 7 7 7', down: 'M5 9l7 7 7-7', check: 'M4.5 12.5 10 18 20 7', x: 'M6 6l12 12M18 6 6 18', warn: 'M12 3.8 2.5 20h19zM12 10v4.6M12 17.2v.3', info: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5.5M12 7.5v.3',
  wifi: 'M2.5 9a14 14 0 0 1 19 0M5.8 12.6a9.2 9.2 0 0 1 12.4 0M9 16.1a4.5 4.5 0 0 1 6 0M12 19.4v.3', phone: 'M7 2.5h10v19H7zM10.5 18.5h3', bell: 'M6 17v-6a6 6 0 0 1 12 0v6l1.5 2h-15zM10 21.7h4', bolt: 'M13 2.5 5 13.5h6l-1 8 8-11h-6z', box: 'M3.5 7.8 12 3.3l8.5 4.5v8.6L12 21l-8.5-4.6zM3.7 8 12 12.5 20.3 8M12 12.5V21',
  copy: 'M9 9h11v12H9zM5.5 15H4V3h11v2.5', ext: 'M13 4h7v7M20 4 10.5 13.5M9 5H4v15h15v-5', lock: 'M6 11h12v10H6zM8.5 11V7.5a3.5 3.5 0 0 1 7 0V11', pen: 'M4 20l1-4.5L16 4.5 19.5 8 8.5 19z', list: 'M8.5 6H20M8.5 12H20M8.5 18H20M4 6h.3M4 12h.3M4 18h.3', stack: 'M12 3 3 7.7l9 4.7 9-4.7zM3 12.2l9 4.7 9-4.7M3 16.6l9 4.7 9-4.7',
  disk: 'M4 4h16v7H4zM4 13h16v7H4zM7.5 7.5h.3M7.5 16.5h.3', puzzle: 'M10 5a2 2 0 1 1 4 0v2.2h5V12h-2a2 2 0 1 0 0 4h2v4.8H5V16h2a2 2 0 1 0 0-4H5V7.2h5z', pulse: 'M3 12h4l2.6-6.5 4.6 13 2.6-6.5H21', send: 'M12 20V5M6 10.5 12 4.5l6 6', moon: 'M20 14.5A8.5 8.5 0 0 1 9.5 4 8.5 8.5 0 1 0 20 14.5z', out: 'M10 4H4v16h6M9 12h11M16 7.5 20.5 12 16 16.5', clock: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5.3l3.5 2.2'
};
const ic = (n, s) => raw('<svg width="' + (s || 24) + '" height="' + (s || 24) + '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="square" stroke-linejoin="miter" aria-hidden="true"><path d="' + ICON[n] + '"/></svg>');
const G = o => raw(rainy() ? window.raindrop(o) : window.gem(o));

// ---- pictures (only https, our own scheme, or data) with a lettered tile when there is none ----
const okURL = u => /^(https:|ruby:|data:image\/|blob:)/i.test(u || '') || /^(icon|img)\//.test(u || '');
const TILE = [['#7c1034', '#f6a5bb'], ['#4a2a6e', '#cbb2ec'], ['#0f5a63', '#9fdbe0'], ['#8a4a06', '#f7cf94'], ['#2c4a86', '#b1c8f5'], ['#5b5210', '#e4d98a'], ['#7a2f5e', '#efb4d6'], ['#1f5c3c', '#a8dfc0']];
function tile(name) {
  let n = 0; for (const c of String(name || '?')) n = (n * 31 + c.codePointAt(0)) >>> 0;
  const [bg, fg] = TILE[n % TILE.length], l = esc([...String(name || '?').trim()][0] || '?').toUpperCase();
  return 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60"><rect width="60" height="60" fill="' + bg + '"/><path d="M0 60 60 0v60z" fill="' + fg + '" opacity=".16"/><text x="30" y="41" font-family="Jost,Futura,sans-serif" font-weight="700" font-size="32" text-anchor="middle" fill="' + fg + '">' + l + '</text></svg>');
}
const pic = (src, name, cls) => h`<img class="ico ${cls || ''}" src="${src === 'img/icon-round.png' ? 'img/icon-' + (S.settings.icon || 'round') + '.png' : okURL(src) ? src : tile(name)}" data-n="${name || '?'}" alt="" loading="lazy" decoding="async">`;
document.addEventListener('error', e => { const t = e.target; if (t.tagName === 'IMG' && t.dataset.n && !t.dataset.f) { t.dataset.f = 1; t.src = tile(t.dataset.n); } else if (t.tagName === 'IMG' && t.closest('.shots')) t.dataset.f = 1; }, true);

// ---- morph: apply new markup without losing scroll, focus or running animations ----
// the app goes by the name of the look that is on; only visible text changes, never what is inside a tag
const rainy = () => S.settings.skin === 'rain', brand = () => rainy() ? 'Ra1nstore' : 'RubyStore', named = s => rainy() ? String(s).replace(/RubyStore(?![^<>]*>)/g, 'Ra1nstore') : s;
function morph(el, html) { const t = document.createElement('template'); t.innerHTML = named(html instanceof Raw ? html.s : html); kids(el, t.content); }
function kids(a, b) {
  const keyed = new Map(); for (const c of a.children) if (c.dataset.k) keyed.set(c.dataset.k, c);
  let at = a.firstChild;
  for (const n of Array.from(b.childNodes)) {
    let m = null; const k = n.nodeType === 1 && n.dataset.k;
    if (k) { const e = keyed.get(k); if (e && e.tagName === n.tagName) { m = e; keyed.delete(k); if (m === at) at = at.nextSibling; else a.insertBefore(m, at); } }
    else { while (at && at.nodeType === 1 && at.dataset.k) at = at.nextSibling; if (at && at.nodeType === n.nodeType && at.nodeName === n.nodeName) { m = at; at = at.nextSibling; } }
    if (m) same(m, n); else a.insertBefore(n, at);
  }
  while (at) { const x = at.nextSibling; if (!(at.nodeType === 1 && at.dataset.k && !keyed.has(at.dataset.k))) a.removeChild(at); at = x; }
  for (const e of keyed.values()) if (e.parentNode === a) a.removeChild(e);
}
function same(m, n) {
  if (m.nodeType !== 1) { if (m.nodeValue !== n.nodeValue) m.nodeValue = n.nodeValue; return; }
  if (m.dataset.keep && m.dataset.keep === n.dataset.keep) return;
  for (const at of Array.from(m.attributes)) if (!n.hasAttribute(at.name) && at.name !== 'data-f' && m.tagName !== 'CANVAS') m.removeAttribute(at.name);
  for (const at of Array.from(n.attributes)) if (m.getAttribute(at.name) !== at.value) { if (m.tagName === 'IMG' && at.name === 'src' && m.dataset.f) continue; m.setAttribute(at.name, at.value); }
  if (m.tagName === 'INPUT' || m.tagName === 'TEXTAREA') { if (document.activeElement !== m && n.hasAttribute('value') && m.value !== n.getAttribute('value')) m.value = n.getAttribute('value'); return; }
  kids(m, n);
}

// ---- bridge: iPhone app, test server, or the built-in demo ----
let S = { signers: [], installed: [], library: [], aside: [], sources: [], jobs: [], settings: {}, conn: {}, app: {}, setup: {}, pair: { state: 'idle' } };
const Bridge = (() => {
  const wait = new Map(); let seq = 0; const nat = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ruby;
  const mode = nat ? 'native' : window.RUBY_DEMO ? 'demo' : 'http';
  const listeners = {};
  const B = {
    mode, on(t, f) { (listeners[t] = listeners[t] || []).push(f); }, emit(t, d) { (listeners[t] || []).forEach(f => f(d)); },
    call(m, p) {
      if (mode === 'demo') return window.RUBY_DEMO.call(m, p || {});
      if (mode === 'http') return fetch('/call', { method: 'POST', body: JSON.stringify({ m, p: p || {} }) }).then(r => r.json()).then(r => { if (r.error) throw Object.assign(new Error(r.error.text), r.error); return r.ok; });
      return new Promise((ok, no) => { const id = ++seq; wait.set(id, [ok, no]); nat.postMessage(JSON.stringify({ id, m, p: p || {} })); });
    },
    reply(id, r) { const w = wait.get(id); if (!w) return; wait.delete(id); if (r && r.error) w[1](Object.assign(new Error(r.error.text), r.error)); else w[0](r ? r.ok : null); },
    start() {
      if (mode === 'http') { const es = new EventSource('/events'); es.onmessage = e => { const d = JSON.parse(e.data); B.emit(d.t, d.d); }; }
      if (mode === 'demo') window.RUBY_DEMO.start(B);
      B.call('hello').then(s => { if (s) B.emit('state', s); });
    }
  };
  return B;
})();
window.Ruby = Bridge;   // the iPhone app calls Ruby.reply(...) and Ruby.emit(...)
const call = (m, p) => Bridge.call(m, p);
const act = (m, p, done) => call(m, p).then(r => { if (done) done(r); return r; }).catch(e => { toast(e.message || 'That did not work.'); throw e; });
const quiet = p => { p.catch(() => {}); };
const native = (m, p) => { if (Bridge.mode === 'native') window.webkit.messageHandlers.ruby.postMessage(JSON.stringify({ id: 0, m, p: p || {} })); };
const buzz = k => { if (S.settings.haptics !== false) native('haptic', { k }); };
// the clock and battery stay readable: light over the ruby field and in the dark, dark otherwise
let looked = ''; const darkMode = window.matchMedia('(prefers-color-scheme: dark)');
function look() {
  const t = S.settings.theme || 'auto', hero = $('#t-apps .hero'), s = $('#t-apps .scroll'), over = ui.onb || (ui.tab === 'apps' && !ui.pages.length && hero && s.scrollTop < hero.offsetHeight - 40), l = { theme: t, skin: rainy() ? 'rain' : 'ruby', bar: over || t === 'dark' || (t !== 'light' && darkMode.matches) ? 'light' : 'dark' }, k = l.theme + l.bar + l.skin;
  if (k !== looked) { looked = k; native('look', l); }
}
darkMode.addEventListener('change', () => look());
window.addEventListener('error', e => { if (e.message) native('oops', { text: e.message + ' at ' + String(e.filename || '').split('/').pop() + ':' + e.lineno }); });
window.addEventListener('unhandledrejection', e => native('oops', { text: String(e.reason && e.reason.message || e.reason) }));

// ---- shell ----
const ui = { tab: 'apps', pages: [], sheets: [], onb: null, f: {}, q: '' };
let root, drawing = 0;
const V = { tabs: {}, pages: {}, sheets: {} }, A = {}, R = { tabs: {} };   // R: what the rain look lays out its own way
function draw() { if (drawing) return; drawing = requestAnimationFrame(() => { drawing = 0; drawNow(); }); }
function drawNow() {
  for (const t of ['apps', 'browse', 'settings']) { const el = $('#t-' + t); el.hidden = t !== ui.tab; if (t === ui.tab) morph($('.scroll', el), (rainy() && R.tabs[t] || V.tabs[t])()); }
  for (const p of ui.pages) morph($('.scroll', p.el), V.pages[p.n](p.a, p));
  for (const s of ui.sheets) morph($('.sheetbody', s.el), V.sheets[s.n](s.a, s));
  morph($('#dock'), (rainy() ? R : V).dock()); morph($('#pillbox'), V.pill()); drawOnb(); syncNav(); look(); if (window.rainfall) rainfall(); if (ui.booted === 1) { ui.booted = 2; setTimeout(() => native('ready'), 30); }
}
function shell() {
  document.body.innerHTML = '<div id="app"><div id="t-apps" class="tab"><div class="scroll"></div></div><div id="t-browse" class="tab" hidden><div class="scroll"></div></div><div id="t-settings" class="tab" hidden><div class="scroll"></div></div><div id="pillbox"></div><div id="dock" class="dock"></div></div>';
  root = $('#app'); $('#t-apps .scroll').addEventListener('scroll', look, { passive: true });
}
function go(tab) { if (ui.pages.length) popAll(); if (ui.tab === tab) { const s = $('#t-' + tab + ' .scroll'); s.scrollTo({ top: 0, behavior: 'smooth' }); } ui.tab = tab; draw(); if (A['tab:' + tab]) A['tab:' + tab](); }
const below = () => ui.pages.length ? ui.pages[ui.pages.length - 1].el : null;
function push(n, a) {
  const el = document.createElement('section'); el.className = 'page in'; el.innerHTML = '<div class="scroll"></div>'; el.style.zIndex = 10 + ui.pages.length;
  const prev = below() || $('#t-' + ui.tab); prev.classList.add('under'); void prev.offsetWidth; prev.classList.add('pushed');
  const p = { n, a, el, prev }; ui.pages.push(p); root.appendChild(el); morph($('.scroll', el), V.pages[n](a, p));
  el.addEventListener('animationend', () => el.classList.remove('in'), { once: true }); $('.scroll', el).addEventListener('scroll', syncNav, { passive: true }); swipe(el, p);
  if (V.pages[n].open) V.pages[n].open(a, p); draw(); return p;
}
function pop() { const p = ui.pages.pop(); if (!p) return; p.prev.classList.remove('pushed'); p.el.classList.add('out'); const end = () => { p.el.remove(); p.prev.classList.remove('under'); }; p.el.addEventListener('animationend', end, { once: true }); setTimeout(end, 500); if (V.pages[p.n].close) V.pages[p.n].close(p.a, p); draw(); }
function popAll() { while (ui.pages.length) { const p = ui.pages.pop(); p.prev.classList.remove('pushed', 'under'); p.el.remove(); if (V.pages[p.n].close) V.pages[p.n].close(p.a, p); } }
function syncNav() { const p = ui.pages[ui.pages.length - 1]; if (!p) return; const n = $('.nav', p.el); if (n) n.classList.toggle('stuck', $('.scroll', p.el).scrollTop > 34); }
const nav = (t, act) => h`<div class="nav"><button class="back" data-do="pop" aria-label="Back">${ic('back', 26)}</button><strong>${t}</strong>${act || h`<span></span>`}</div>`;
// drag from the left edge to go back
function swipe(el, p) {
  let x0 = 0, y0 = 0, on = 0, dx = 0, t0 = 0;
  el.addEventListener('touchstart', e => { const t = e.touches[0]; on = t.clientX < 28 && !ui.sheets.length ? 1 : 0; x0 = t.clientX; y0 = t.clientY; dx = 0; t0 = Date.now(); }, { passive: true });
  el.addEventListener('touchmove', e => {
    if (!on) return; const t = e.touches[0]; dx = Math.max(0, t.clientX - x0);
    if (on === 1) { if (Math.abs(t.clientY - y0) > 12 && dx < 12) { on = 0; return; } if (dx < 8) return; on = 2; el.style.transition = 'none'; p.prev.style.transition = 'none'; }
    if (e.cancelable) e.preventDefault(); const w = el.offsetWidth; el.style.transform = 'translateX(' + dx + 'px)'; p.prev.style.transform = 'translateX(' + (-26 + 26 * dx / w) + '%)';
  }, { passive: false });
  const end = () => {
    if (on !== 2) { on = 0; return; } on = 0; const w = el.offsetWidth, back = dx > w * .38 || dx / Math.max(1, Date.now() - t0) > .55; el.style.transition = p.prev.style.transition = 'transform .28s var(--ease)';
    if (back) { ui.pages.splice(ui.pages.indexOf(p), 1); el.style.transform = 'translateX(100%)'; p.prev.style.transform = ''; p.prev.classList.remove('pushed'); setTimeout(() => { el.remove(); p.prev.classList.remove('under'); p.prev.style.transition = ''; }, 290); if (V.pages[p.n].close) V.pages[p.n].close(p.a, p); draw(); }
    else { el.style.transform = ''; p.prev.style.transform = ''; setTimeout(() => { el.style.transition = p.prev.style.transition = ''; }, 290); }
  };
  el.addEventListener('touchend', end); el.addEventListener('touchcancel', end);
}
function sheet(n, a, o) {
  o = o || {}; const old = ui.sheets.find(s => s.n === n); if (old) { old.a = a; draw(); return old; }
  const shade = document.createElement('div'); shade.className = 'shade'; const el = document.createElement('section'); el.className = 'sheet'; el.setAttribute('role', 'dialog'); el.setAttribute('aria-modal', 'true');
  el.innerHTML = '<div class="grab"></div><div class="sheetbody"></div>'; const z = 20 + ui.sheets.length * 2; shade.style.zIndex = z; el.style.zIndex = z + 1;
  const s = { n, a, el, shade, lock: o.lock, onclose: o.onclose }; ui.sheets.push(s); root.append(shade, el); morph($('.sheetbody', el), V.sheets[n](a, s));
  shade.addEventListener('click', () => { if (!s.lock) shut(n); }); drag(el, s); if (V.sheets[n].open) V.sheets[n].open(a, s); draw(); return s;
}
function shut(n) {
  const i = n ? ui.sheets.findIndex(s => s.n === n) : ui.sheets.length - 1; if (i < 0) return; const s = ui.sheets.splice(i, 1)[0]; if (document.activeElement) document.activeElement.blur();
  s.el.style.transform = ''; s.el.classList.add('out'); s.shade.classList.add('out'); setTimeout(() => { s.el.remove(); s.shade.remove(); }, 300); if (s.onclose) s.onclose(); if (V.sheets[s.n].close) V.sheets[s.n].close(s.a, s); draw();
}
function drag(el, s) {
  const g = $('.grab', el); let y0 = 0, dy = 0, t0 = 0;
  g.addEventListener('touchstart', e => { y0 = e.touches[0].clientY; t0 = Date.now(); dy = 0; el.style.transition = 'none'; el.style.animation = 'none'; }, { passive: true });
  g.addEventListener('touchmove', e => { dy = e.touches[0].clientY - y0; if (dy < 0 || s.lock) dy *= .18; el.style.transform = 'translateY(' + dy + 'px)'; if (e.cancelable) e.preventDefault(); }, { passive: false });
  g.addEventListener('touchend', () => { el.style.transition = ''; if (!s.lock && (dy > 130 || dy / Math.max(1, Date.now() - t0) > .6)) { el.style.animation = ''; shut(s.n); } else el.style.transform = ''; });
}
let toastEl, toastT;
function toast(t) { if (!t) return; clearTimeout(toastT); if (toastEl) toastEl.remove(); toastEl = document.createElement('div'); toastEl.className = 'toast'; toastEl.setAttribute('role', 'status'); toastEl.textContent = named(t); root.appendChild(toastEl); const el = toastEl; toastT = setTimeout(() => { el.classList.add('out'); setTimeout(() => el.remove(), 300); }, Math.min(5200, 1700 + t.length * 38)); }
function drawOnb() {
  let el = $('#onb'); if (!ui.onb) { if (el && !el.classList.contains('leave')) { el.classList.add('leave'); setTimeout(() => el.remove(), 560); } return; }
  if (!el || el.classList.contains('leave')) { if (el) el.remove(); el = document.createElement('div'); el.id = 'onb'; el.className = 'onb'; root.appendChild(el); }
  morph(el, (rainy() ? R : V).onb(ui.onb));
}

// ---- events ----
document.addEventListener('touchstart', () => {}, { passive: true });
document.addEventListener('click', e => {
  const t = e.target.closest('[data-do]'); if (!t || t.disabled) return; const f = A[t.dataset.do]; if (!f) return;
  buzz(t.classList.contains('btn') || t.classList.contains('add') ? 'firm' : 'tick'); f(t.dataset.arg, t, e);
});
document.addEventListener('input', e => { const f = e.target.dataset.in && A[e.target.dataset.in]; if (f) f(e.target.value, e.target, e); });
document.addEventListener('submit', e => { e.preventDefault(); const f = A[e.target.dataset.sub]; if (f) { if (document.activeElement) document.activeElement.blur(); f(Object.fromEntries(new FormData(e.target)), e.target); } });
document.addEventListener('gesturestart', e => e.preventDefault());
A.pop = pop; A.shut = n => shut(n); A.go = go; A.push = (n, el) => push(n, el.dataset.a2);
Bridge.on('state', s => { S = s; if (A.state) A.state(); draw(); });
Bridge.on('toast', t => toast(t.text || t)); Bridge.on('keyboard', k => {
  document.documentElement.style.setProperty('--kb', (k.h || 0) + 'px'); const a = document.activeElement; if (!k.h || !a || !/INPUT|TEXTAREA/.test(a.tagName)) return;
  setTimeout(() => { const r = a.getBoundingClientRect(); if (r.bottom > innerHeight - k.h - 14 || r.top < 100) a.scrollIntoView({ block: 'center', behavior: 'smooth' }); }, 90);
});
Bridge.on('scrolltop', () => { const p = ui.pages[ui.pages.length - 1], s = $('.scroll', p ? p.el : $('#t-' + ui.tab)); s.scrollTo({ top: 0, behavior: 'smooth' }); });
