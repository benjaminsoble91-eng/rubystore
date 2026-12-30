// RubyStore screens.
'use strict';
const DAY = 86400, nowS = () => Date.now() / 1000;
const plural = (n, a, b) => n + ' ' + (n === 1 ? a : b || a + 's');
const bytes = n => !n ? '' : n < 1e6 ? Math.max(1, Math.round(n / 1e3)) + ' KB' : n < 1e9 ? (n / 1e6).toFixed(n < 1e7 ? 1 : 0) + ' MB' : (n / 1e9).toFixed(2) + ' GB';
const clock = t => new Date(t * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
const date = t => new Date(t * 1000).toLocaleDateString([], { month: 'short', day: 'numeric', year: 'numeric' });
function when(t) {
  const d = new Date(t * 1000), n = new Date(), a = new Date(n.getFullYear(), n.getMonth(), n.getDate()), k = Math.floor((d - a) / 864e5);
  return k === 0 ? 'today at ' + clock(t) : k === 1 ? 'tomorrow' : k === -1 ? 'yesterday' : k > 1 && k < 7 ? d.toLocaleDateString([], { weekday: 'long' }) : k === 7 ? 'in a week' : date(t);
}
const heroSize = () => { const h = root ? root.offsetHeight : 900; return h < 700 ? 158 : h < 820 ? 196 : 236; };
const signer = id => S.signers.find(s => s.id === id), defSigner = () => signer(S.defaultSigner) || S.signers[0];
const inst = id => S.installed.find(x => x.id === id) || S.aside.find(x => x.id === id), libr = id => S.library.find(x => x.id === id), job = id => S.jobs.find(x => x.id === id);
const running = () => S.jobs.filter(j => j.status === 'running' || j.status === 'queued' || j.status === 'waiting');
const byApple = x => (signer(x.signer) || {}).kind === 'apple', byCert = x => (signer(x.signer) || {}).kind === 'cert';
function life(x) {
  const l = (x.expires || 0) - nowS(), d = Math.floor(l / DAY);
  if (!x.expires) return { lit: 0, n: '?', u: '', line: 'Expiry unknown', hot: false };
  if (l <= 0) return { lit: 0, n: 0, u: 'days', line: byCert(x) ? 'Expired. Sign it another way' : 'Expired. Refresh to open it again', hot: true };
  if (d < 1) { const hr = Math.max(1, Math.floor(l / 3600)); return { lit: Math.max(.35, l / DAY), n: hr, u: hr === 1 ? 'hour' : 'hours', line: 'Expires ' + when(x.expires), hot: true }; }
  return { lit: Math.min(7, l / DAY), n: d, u: d === 1 ? 'day' : 'days', line: (d < 7 ? 'Expires ' : 'Good until ') + when(x.expires), hot: d < 2 };
}
const kindName = s => s.kind === 'apple' ? 'Apple ID' : 'Certificate';
function signerLine(s) {
  if (s.kind === 'apple') return s.status === 'login' ? 'Sign in again to keep refreshing' : s.free === false ? 'Developer account, apps last a year' : s.slots ? (s.slots.used >= s.slots.max ? 'All app slots in use' : plural(s.slots.max - s.slots.used, 'app slot') + ' free') : 'Free, apps last 7 days';
  return s.status === 'revoked' ? 'Revoked by Apple' : s.status === 'expired' ? 'Expired ' + date(s.expires) : s.status === 'device' ? 'Its profile may not list this iPhone' : 'Good until ' + date(s.expires);
}
const bad = s => !s || ['login', 'revoked', 'expired'].includes(s.status);

// what the connection to this iPhone looks like right now, in words
function conn() {
  const c = S.conn || {}, vpn = c.vpnApp || 'your loopback VPN';
  if (!c.mac && !c.self) return { ok: false, t: 'Not paired yet', s: 'Pair this iPhone with RubyStore to install with an Apple ID.', go: 'pair', b: 'Pair this iPhone' };
  if (c.mac && c.wifi) return { ok: true, t: 'Connects directly', s: 'No VPN needed on Wi-Fi.' };
  if (c.vpn && c.wifi) return { ok: true, t: 'Connects through ' + vpn, s: 'Everything stays on this iPhone.' };
  if (!c.wifi) return { ok: false, t: 'Join Wi-Fi to install', s: 'iOS only answers RubyStore over Wi-Fi. Certificates can still install on cellular.' };
  return { ok: false, t: 'Turn on ' + vpn, s: 'It loops the connection back to this iPhone.', go: 'vpn', b: 'Show me how' };
}

// ---------------------------------------------------------------- Apps
// what the top of Apps says, whichever look draws it
function front() {
  const s = defSigner(), list = S.installed.slice().sort((a, b) => (a.self - b.self) || (a.expires || 9e9) - (b.expires || 9e9)), soon = list.filter(x => x.expires).sort((a, b) => a.expires - b.expires)[0];
  const ready = S.library.filter(l => !S.installed.concat(S.aside).some(i => i.lib === l.id)), refreshing = S.jobs.find(j => j.kind === 'refresh' && j.status === 'running');
  let gemo, say, sub = '', btn;
  if (!s) { gemo = { lit: 0, center: null }; say = 'Add a way to sign apps'; sub = 'An Apple ID or a certificate. Either one works.'; btn = h`<button class="btn silk" data-do="sheet" data-arg="addsigner">Add a signer</button>`; }
  else if (refreshing) { gemo = { lit: 7 * refreshing.pct / 100, center: refreshing.pct + '%', busy: true }; say = refreshing.msg || 'Refreshing'; btn = h`<button class="btn silk" data-do="job" data-arg="${refreshing.id}">Show progress</button>`; }
  else if (!soon) { gemo = { lit: 0, center: null }; say = 'Nothing installed yet'; sub = 'Add an app file, or find one in Browse.'; btn = h`<button class="btn silk" data-do="sheet" data-arg="add">Add an app</button>`; }
  else {
    const l = life(soon), many = list.length > 1; gemo = { lit: l.lit, center: l.n, unit: l.u };
    say = l.n === 0 ? soon.name + ' has expired' : 'until ' + (soon.self ? 'RubyStore' : soon.name) + ' expires';
    sub = byCert(soon) ? (l.n === 0 ? 'Its certificate ran out. Sign it another way to open it again.' : (soon.expires - nowS()) / DAY < 14 ? 'Its certificate ends then. Sign it another way before that.' : 'Its certificate is good until then.') : l.n === 0 ? 'Refresh to open it again. Its data is safe.' : S.settings.autoRefresh && byApple(soon) && !bad(signer(soon.signer)) ? 'RubyStore renews it before then.' : '';
    btn = list.some(x => !byCert(x)) ? h`<button class="btn silk" data-do="refreshAll">${many ? 'Refresh all' : 'Refresh'}</button>` : h`<button class="btn silk" data-do="sheet" data-arg="add">Add an app</button>`;
  }
  const slots = s && s.kind === 'apple' && s.slots && s.free !== false ? s.slots : null; return { s, list, ready, gemo, say, sub, btn, slots };
}
const signerBtn = s => s ? h`<button class="signer ${bad(s) ? 'warn' : ''}" data-do="sheet" data-arg="signers" aria-label="Signing with ${s.title}">${ic(bad(s) ? 'warn' : s.kind === 'apple' ? 'person' : 'cert', 18)}<span>${s.title}</span>${ic('down', 14)}</button>` : '';
V.tabs.apps = () => {
  const { s, list, ready, gemo, say, sub, btn, slots } = front();
  return h`<section class="hero" data-k="hero"><div class="herotop"><h1>RubyStore</h1>${signerBtn(s)}</div>
    <div class="gembtn">${G(Object.assign({ size: heroSize(), field: true, label: say }, gemo))}</div><p class="say">${say}</p>${sub ? h`<p class="sub">${sub}</p>` : ''}${btn}</section>
    ${nudge()}
    ${list.length ? h`<section class="sec" data-k="inst"><div class="sechead"><h2>Installed</h2>${slots ? h`<span class="side" aria-label="${slots.used} of ${slots.max} app slots used"><span class="slots">${Array.from({ length: slots.max }, (_, i) => h`<i class="${i < slots.used ? 'on' : ''}"></i>`)}</span>${slots.used} of ${slots.max} slots</span>` : ''}</div>${list.map(rowInst)}</section>` : ''}
    ${ready.length ? h`<section class="sec" data-k="ready"><div class="sechead"><h2>Ready to install</h2></div>${ready.map(rowLib)}</section>` : ''}
    ${asideSec()}`;
};
const asideSec = () => S.aside.length ? h`<section class="sec" data-k="aside"><div class="sechead"><h2>Set aside</h2></div>${S.aside.map(x => h`<div class="row" data-k="${x.id}"><button class="main" data-do="push" data-arg="app" data-a2="${x.id}">${pic(x.icon, x.name, 'dim')}<span class="tx"><b>${x.name}</b><small>${x.dataBytes ? bytes(x.dataBytes) + ' of data kept' : 'Ready to come back'}</small></span></button><button class="mini" data-do="bringBack" data-arg="${x.id}">Bring back</button></div>`)}</section>` : '';
function nudge() {   // one thing at a time, only when it blocks something
  const s = defSigner(); if (!s) return '';
  const dead = S.signers.find(x => bad(x) && S.installed.some(i => i.signer === x.id)) || (bad(s) ? s : null);
  if (dead) return h`<div class="note" data-k="nudge">${ic('warn', 22)}<div><b>${dead.title}</b>${dead.kind === 'apple' ? 'Apple ended this sign-in. Sign in again so your apps keep refreshing.' : dead.status === 'revoked' ? 'Apple revoked this certificate. Apps signed with it stop opening until you sign them another way.' : 'This certificate has expired.'}<br><button data-do="${dead.kind === 'apple' ? 'signIn' : 'push'}" data-arg="${dead.kind === 'apple' ? dead.id : 'signer'}" data-a2="${dead.id}">${dead.kind === 'apple' ? 'Sign in again' : 'See your options'}</button></div></div>`;
  const c = conn(); if (s.kind === 'apple' && !c.ok && (c.go === 'pair')) return h`<div class="note plain" data-k="nudge">${ic('phone', 22)}<div><b>${c.t}</b>${c.s}<br><button data-do="fixConn">${c.b}</button></div></div>`;
  return '';
}
function rowInst(x) {
  const l = life(x), j = S.jobs.find(j => j.status === 'running' && (j.app === x.id));
  return h`<button class="row" data-k="${x.id}" data-do="push" data-arg="app" data-a2="${x.id}">${pic(x.icon, x.name)}<span class="tx"><b>${x.name}</b><small class="${j ? '' : l.hot ? 'hot' : x.update ? 'upd' : ''}">${j ? j.msg : l.hot ? l.line : x.update ? 'Update to ' + x.update.version : l.line}</small></span><span class="dial">${G({ size: 38, lit: j ? 7 * j.pct / 100 : l.lit, label: l.n + ' ' + l.u + ' left' })}</span></button>`;
}
function rowLib(x) {
  const j = S.jobs.find(j => j.lib === x.id && ['running', 'queued', 'waiting'].includes(j.status));
  return h`<div class="row" data-k="${x.id}"><button class="main" data-do="push" data-arg="lib" data-a2="${x.id}">${pic(x.icon, x.name)}<span class="tx"><b>${x.name}</b><small class="${x.encrypted ? 'hot' : ''}">${x.encrypted ? 'Still encrypted by the App Store' : [x.version, bytes(x.size)].filter(Boolean).join(', ')}</small></span></button>${j ? h`<button class="mini busy" data-do="job" data-arg="${j.id}">${j.status === 'running' ? j.pct + '%' : 'Waiting'}</button>` : x.encrypted ? '' : h`<button class="mini" data-do="install" data-arg="${x.id}">Install</button>`}</div>`;
}

// ---------------------------------------------------------------- one installed app
V.pages.app = id => {
  const x = inst(id); if (!x) return h`${nav('')}<p class="empty sec">This app is gone.</p>`; const l = life(x), s = signer(x.signer), away = S.aside.some(a => a.id === id);
  return h`${nav(x.name)}<div class="apphead">${pic(x.icon, x.name, 'l' + (away ? ' dim' : ''))}<div class="tx"><h1>${x.name}</h1><p>${x.version ? 'Version ' + x.version : ''}${x.self ? '. This app' : ''}</p></div></div>
    <div class="actions">${away ? h`<button class="btn" data-do="bringBack" data-arg="${id}">Bring back</button>` : x.self ? (byApple(x) ? h`<button class="btn" data-do="refresh" data-arg="${id}">Refresh</button>` : '') : h`<button class="btn" data-do="openApp" data-arg="${id}">Open</button>${x.update || byApple(x) ? h`<button class="quiet" data-do="${x.update ? 'updateApp' : 'refresh'}" data-arg="${id}">${x.update ? 'Update to ' + x.update.version : 'Refresh now'}</button>` : ''}`}</div>
    ${away ? '' : h`<div class="life">${G({ size: 84, lit: l.lit, center: l.n > 99 ? '99+' : l.n, unit: l.u })}<div class="tx"><b>${l.line}</b><small>${s ? 'Signed with ' + s.title : x.self ? 'Signed by another sideloader. Sign in with the same Apple ID to renew it from here' : 'Its signer was removed'}</small>${x.refreshed ? h`<small>Last refreshed ${when(x.refreshed)}</small>` : ''}</div></div>`}
    <div class="group with-lead" style="margin-top:14px">
      ${!x.self && !away && x.update && byApple(x) ? item('refresh', 'Refresh now', { do: 'refresh', arg: id }) : ''}
      ${x.lib || x.self ? item('key', x.self ? 'Sign RubyStore another way' : 'Sign another way', { do: 'resign', arg: id, sub: 'Switch signer, or change its name, icon or tweaks' }) : ''}
      ${!x.self && !away ? item('box', 'Set aside', { do: 'setAside', arg: id, sub: 'Keeps its data and frees a slot' }) : ''}
      ${x.lib ? item('share', 'Share the app file', { do: 'shareLib', arg: x.lib }) : ''}
      ${!x.self ? item('trash', away ? 'Delete it and its data' : 'Remove from iPhone', { do: away ? 'forgetAside' : 'removeApp', arg: id, danger: 1 }) : ''}
    </div><h2 class="gtitle">Details</h2><div class="group">${kv('Bundle ID', x.bundle, 1)}${kv('Installed', x.installed ? date(x.installed) : '')}${x.exts ? kv('Extensions', x.exts) : ''}${(x.tweaks || []).length ? kv('Tweaks', x.tweaks.join(', ')) : ''}${x.from ? kv('From', x.from) : ''}</div>`;
};
const item = (icon, t, o = {}) => h`<button class="item ${o.danger ? 'danger' : ''}" data-do="${o.do}" data-arg="${o.arg}" data-a2="${o.a2}">${icon ? h`<span class="lead">${ic(icon, 23)}</span>` : ''}<span class="tx"><b>${t}</b>${o.sub ? h`<small class="${o.hot ? 'hot' : ''}">${o.sub}</small>` : ''}</span>${o.val != null && o.val !== '' ? h`<span class="val">${o.val}</span>` : ''}${o.plain || o.danger ? '' : h`<span class="chev">${ic('chev', 16)}</span>`}</button>`;
const kv = (k, v, sel) => v == null || v === '' ? '' : h`<div class="item"><span class="tx"><b>${k}</b></span><span class="val ${sel ? 'sel' : ''}">${v}</span></div>`;
const sw = (t, on, d, sub, arg) => h`<button class="item" role="switch" aria-checked="${tf(!!on)}" data-do="${d}" data-arg="${arg}"><span class="tx"><b>${t}</b>${sub ? h`<small>${sub}</small>` : ''}</span><span class="sw"></span></button>`;
const seg = (t, v, opts, d, arg, sub) => h`<div class="item"><span class="tx"><b>${t}</b>${sub ? h`<small>${sub}</small>` : ''}</span><span class="seg" role="group" aria-label="${t}">${opts.map(([k, n]) => h`<button data-do="${d}" data-arg="${arg}" data-a2="${k}" aria-pressed="${tf(v === k)}">${n}</button>`)}</span></div>`;

// ---------------------------------------------------------------- an app file in the library
V.pages.lib = id => {
  const x = libr(id); if (!x) return h`${nav('')}<p class="empty sec">This file was deleted.</p>`; const on = S.installed.find(i => i.lib === id);
  return h`${nav(x.name)}<div class="apphead">${pic(x.icon, x.name, 'l')}<div class="tx"><h1>${x.name}</h1><p>${x.version ? 'Version ' + x.version : ''}</p></div></div>
    ${x.encrypted ? h`<div class="note">${ic('lock', 22)}<div><b>This file is still encrypted</b>It came straight from the App Store, so only Apple can open it. You need a decrypted copy of the app.</div></div>` : h`<div class="actions"><button class="btn" data-do="install" data-arg="${id}">${on ? 'Install again' : 'Install'}</button></div>`}
    <h2 class="gtitle">What's inside</h2><div class="group">${kv('Bundle ID', x.bundle, 1)}${kv('Size', bytes(x.size))}${kv('Needs iOS', x.minOS)}${kv('App extensions', x.exts || 'None')}${x.watch ? kv('Apple Watch app', 'Included') : ''}${(x.tweaks || []).length ? kv('Already has', x.tweaks.join(', ')) : ''}${kv('Added', date(x.added))}${x.from ? kv('From', x.from) : ''}</div>
    <div class="group with-lead" style="margin-top:18px">${item('share', 'Share the app file', { do: 'shareLib', arg: id })}${item('trash', 'Delete the file', { do: 'deleteLib', arg: id, danger: 1, sub: on ? 'The installed app stays. RubyStore needs the file only to sign it again' : '' })}</div>`;
};

// ---------------------------------------------------------------- install sheet
const NEW = () => ({ name: '', bundle: '', version: '', icon: '', exts: S.settings.exts || 'keep', watch: false, files: false, hz: false, anyOS: false, pad: false, noLinks: false, fixes: false, glass: 'app', tweaks: [] });
V.sheets.install = a => {
  const x = a.lib ? libr(a.lib) : a.item, f = ui.f; if (!x) return '';
  const s = signer(f.signer), n = countOpts(f.o), c = conn(), full = s && s.kind === 'apple' && s.free !== false && s.slots && s.slots.used >= s.slots.max && !a.replace;
  return h`<div class="apphead" style="padding-top:0">${pic(f.o.iconURL || x.icon, x.name)}<div class="tx"><h1 style="font-size:1.4rem">${f.o.name || x.name}</h1><p>${[f.o.version || x.version, bytes(x.size)].filter(Boolean).join(', ')}</p></div></div>
    <h2 class="gtitle" style="margin-top:20px">Sign with</h2><div class="group with-lead" role="radiogroup">${S.signers.map(s => h`<button class="item" role="radio" aria-checked="${tf(s.id === f.signer)}" data-do="pickSigner" data-arg="${s.id}" ${bad(s) ? 'disabled style="opacity:.5"' : ''}><span class="lead">${ic(s.kind === 'apple' ? 'person' : 'cert', 23)}</span><span class="tx"><b>${s.title}</b><small class="${bad(s) ? 'hot' : ''}">${signerLine(s)}</small></span><span class="radio">${s.id === f.signer ? ic('check', 24) : ''}</span></button>`)}</div>
    <div class="group with-lead" style="border-top:1px solid var(--line);margin-top:6px">${item('pen', 'Customize', { do: 'customize', val: n ? plural(n, 'change') : 'As is' })}</div>
    ${full ? h`<div class="note">${ic('box', 22)}<div><b>All ${s.slots.max} slots are in use</b>iOS allows ${s.slots.max} apps from free Apple IDs. RubyStore will ask which one to set aside.</div></div>` : s && s.kind === 'apple' && !c.ok ? h`<div class="note">${ic('phone', 22)}<div><b>${c.t}</b>${c.s}${c.b ? h`<br><button data-do="fixConn">${c.b}</button>` : ''}</div></div>` : ''}
    <div class="foot"><button class="btn" data-do="doInstall" ${!s ? 'disabled' : ''}>${a.replace ? 'Sign and install' : 'Install'}</button>${s && a.lib && !a.replace ? h`<button class="quiet" data-do="doSave">Sign and save the file instead</button>` : ''}</div>`;
};
const countOpts = o => { if (!o) return 0; const d = NEW(); return Object.keys(d).filter(k => k === 'tweaks' ? o.tweaks.length : k === 'icon' ? o.icon : o[k] !== d[k]).length; };
V.pages.customize = () => {
  const a = ui.f.a, x = a.lib ? libr(a.lib) : a.item, o = ui.f.o; if (!x) return nav('');
  const fld = (k, t, ph, m) => h`<div class="field"><label for="o-${k}">${t}</label><input id="o-${k}" type="text" value="${o[k]}" placeholder="${ph}" data-in="opt" data-key="${k}" autocapitalize="${m || 'off'}" autocorrect="off" spellcheck="false"></div>`;
  return h`${nav('Customize', h`<button class="act" data-do="resetOpts">Reset</button>`)}<div class="ptitle"><h1>Customize</h1></div>
    <div class="group with-ico" style="margin-top:12px"><button class="item" data-do="pickIcon">${pic(o.iconURL || x.icon, x.name, 's')}<span class="tx"><b>Icon</b></span><span class="val">${o.icon ? 'Changed' : 'Original'}</span><span class="chev">${ic('chev', 16)}</span></button></div>
    <div class="group">${fld('name', 'Name', x.name, 'words')}${fld('bundle', 'Bundle ID', x.bundle)}${fld('version', 'Version', x.version)}</div><p class="gnote">A different bundle ID installs a second copy next to the first.</p>
    <h2 class="gtitle">Tweaks</h2><div class="group with-lead">${o.tweaks.map((t, i) => h`<div class="item" data-k="tw${i}"><span class="lead">${ic('puzzle', 23)}</span><span class="tx"><b>${t.name}</b></span><button class="lead" data-do="dropTweak" data-arg="${i}" aria-label="Remove ${t.name}">${ic('x', 18)}</button></div>`)}<button class="item" data-do="addTweak"><span class="lead">${ic('plus', 23)}</span><span class="tx"><b>Add a tweak</b><small>.dylib, .deb or .framework</small></span></button></div>
    <h2 class="gtitle">Inside the app</h2><div class="group">${seg('App extensions', o.exts, [['keep', 'Keep'], ['drop', 'Remove']], 'optSeg', 'exts', 'Widgets, keyboards, share buttons')}${x.watch ? sw('Apple Watch app', o.watch, 'optSw', 'Usually left out so the install stays small', 'watch') : ''}</div>
    <h2 class="gtitle">Behavior</h2><div class="group">${seg('Liquid Glass', o.glass, [['app', 'Default'], ['on', 'On'], ['off', 'Off']], 'optSeg', 'glass')}${sw('Smooth 120 Hz motion', o.hz, 'optSw', '', 'hz')}${sw('Show its files in Files', o.files, 'optSw', '', 'files')}${sw('Run on older iOS', o.anyOS, 'optSw', 'Drops the minimum version. The app may still not work', 'anyOS')}${sw('Compatibility fixes', o.fixes, 'optSw', 'Try this if an app cannot open files, or closes because of its shared data or iCloud', 'fixes')}${sw('Leave links to the original', o.noLinks, 'optSw', 'Web and app links keep opening the App Store version', 'noLinks')}${/iPad/.test(S.app.model || '') ? sw('Full screen on iPad', o.pad, 'optSw', '', 'pad') : ''}</div>`;
};

// ---------------------------------------------------------------- progress
V.sheets.job = id => {
  const j = job(id); if (!j) return h`<div class="prog"><h2>All done</h2></div><div class="foot"><button class="btn" data-do="shut">Close</button></div>`;
  const live = ['running', 'queued', 'waiting'].includes(j.status), ok = j.status === 'done';
  if (j.status === 'failed') return h`<div class="prog">${G({ size: 132, lit: 0 })}<h2>${j.error.title}</h2><p class="sel">${j.error.text}</p></div><div class="foot">${j.error.fix ? h`<button class="btn" data-do="fix" data-arg="${j.id}">${j.error.fix.label}</button>` : h`<button class="btn" data-do="retry" data-arg="${j.id}">Try again</button>`}${j.error.fix && j.error.retry !== false ? h`<button class="quiet" data-do="retry" data-arg="${j.id}">Try again</button>` : ''}<button class="quiet" data-do="closeJob" data-arg="${j.id}">Close</button></div>`;
  return h`<div class="prog">${G({ size: 188, lit: ok ? 7 : 7 * j.pct / 100, center: ok ? null : j.pct, unit: ok ? null : 'percent', busy: live && j.status !== 'queued' })}<h2>${ok ? j.doneTitle || 'Installed' : j.title}</h2><p>${ok ? j.doneText || '' : j.status === 'queued' ? 'Waiting for the one before it' : j.msg}</p></div>
    <div class="foot">${ok ? h`${j.app && j.kind === 'install' ? h`<button class="btn" data-do="openApp" data-arg="${j.app}">Open</button>` : h`<button class="btn" data-do="closeJob" data-arg="${j.id}">Done</button>`}${j.app && j.kind === 'install' ? h`<button class="quiet" data-do="closeJob" data-arg="${j.id}">Done</button>` : ''}` : h`<button class="quiet" data-do="shut">Keep going in the background</button>${j.canCancel === false ? '' : h`<button class="quiet" data-do="cancel" data-arg="${j.id}">Cancel</button>`}`}</div>`;
};
V.pill = () => {
  const l = running(), j = l.find(x => x.status !== 'queued') || l[0]; if (!j || ui.sheets.length || ui.onb || ui.pages.length) return '';
  return h`<button class="pill" data-k="pill" data-do="job" data-arg="${j.id}">${pic(j.icon, j.name || j.title, 's')}<span class="tx"><b>${j.title}</b><small>${j.msg || ''}${l.length > 1 ? ', ' + (l.length - 1) + ' more after' : ''}</small></span><span class="num">${j.pct}%</span></button>`;
};
V.dock = () => {
  const t = ['apps', 'browse', 'settings'], n = S.installed.filter(x => x.update).length;
  return h`<nav class="bar" aria-label="Main"><i style="transform:translateX(${t.indexOf(ui.tab) * 100}%)"></i>${[['apps', 'gem', 'Apps'], ['browse', 'loupe', 'Browse'], ['settings', 'sliders', 'Settings']].map(([k, i, l]) => h`<button data-do="go" data-arg="${k}" ${ui.tab === k ? raw('aria-current="page"') : ''}>${ic(i, 25)}${l}${k === 'browse' && n ? h`<span class="badge">${n}</span>` : ''}</button>`)}</nav><button class="add" data-do="sheet" data-arg="add" aria-label="Add an app">${raw(gem.cut(60))}<span class="plus">${ic('plus', 25)}</span></button>`;
};

// ---------------------------------------------------------------- add
V.sheets.add = () => h`<div class="sheethead"><h2>Add an app</h2></div><div class="group with-lead" style="margin-top:8px">${item('file', 'Choose a file', { do: 'pickApp', sub: '.ipa, .tipa or a .zip with an app in it' })}${item('link', 'Paste a link', { do: 'sheet', arg: 'link', sub: 'RubyStore downloads the file for you' })}${item('stack', 'Look in your sources', { do: 'toBrowse' })}</div>`;
V.sheets.link = () => h`<div class="sheethead"><h2>Paste a link</h2><p>A direct link to an app file, or to a source.</p></div><form data-sub="linkGo" class="group" style="margin-top:14px"><div class="field"><label for="lk">Link</label><input id="lk" name="url" type="url" inputmode="url" placeholder="https://" autocapitalize="off" autocorrect="off" required></div><div style="padding-top:14px"><button class="btn">Get it</button></div></form>`;

// ---------------------------------------------------------------- signers
V.sheets.signers = () => h`<div class="sheethead"><h2>Sign new apps with</h2></div><div class="group with-lead" style="margin-top:8px" role="radiogroup">${S.signers.map(s => h`<div class="item" data-k="${s.id}"><button class="item" style="padding:0;flex:1" role="radio" aria-checked="${tf(s.id === (defSigner() || {}).id)}" data-do="useSigner" data-arg="${s.id}"><span class="lead">${s.id === (defSigner() || {}).id ? h`<span class="radio">${ic('check', 24)}</span>` : ic(s.kind === 'apple' ? 'person' : 'cert', 23)}</span><span class="tx"><b>${s.title}</b><small class="${bad(s) ? 'hot' : ''}">${signerLine(s)}</small></span></button><button class="lead" data-do="signerInfo" data-arg="${s.id}" aria-label="About ${s.title}">${ic('info', 22)}</button></div>`)}</div><div class="foot"><button class="quiet" data-do="sheet" data-arg="addsigner">${ic('plus', 18)}Add a signer</button></div>`;
V.sheets.addsigner = () => h`<div class="sheethead"><h2>Add a signer</h2><p>You can keep as many as you like and choose one per app.</p></div><div class="group with-lead" style="margin-top:8px">${item('person', 'Apple ID', { do: 'signIn', sub: 'Free. Apps last 7 days and renew by themselves' })}${item('cert', 'Certificate', { do: 'pickCert', sub: 'A .p12 with its profile, or the .zip they came in' })}</div>`;
const loginForm = (f, where) => h`<form data-sub="login" data-where="${where}"><div class="field"><label for="ae">Apple ID email</label><input id="ae" name="email" type="email" inputmode="email" autocomplete="username" value="${f.email || ''}" autocapitalize="off" autocorrect="off" required ${f.fixed ? 'readonly' : ''}></div><div class="field"><label for="ap">Password</label><input id="ap" name="password" type="password" autocomplete="current-password" required></div>${f.err ? h`<div class="err">${ic('warn', 20)}<span>${f.err}</span></div>` : ''}<div style="padding-top:18px"><button class="btn ${where === 'onb' ? 'silk' : ''}" ${f.busy ? 'disabled' : ''}>${f.busy ? 'Signing in…' : 'Sign in'}</button></div></form>`;
V.sheets.login = f => h`<div class="sheethead"><h2>${f.fixed ? 'Sign in again' : 'Sign in with your Apple ID'}</h2><p>Your password goes to Apple and is kept in this iPhone's keychain, nowhere else.</p></div><div class="group" style="margin-top:12px">${loginForm(f, 'sheet')}</div>`;
V.sheets.certpw = f => h`<div class="sheethead"><h2>Certificate password</h2><p>${f.name ? f.name + ' is locked. ' : ''}It usually comes with the file.</p></div><form data-sub="certPw" class="group" style="margin-top:12px"><div class="field"><label for="cp">Password</label><input id="cp" name="password" type="password" autocomplete="off"></div>${f.err ? h`<div class="err">${ic('warn', 20)}<span>${f.err}</span></div>` : ''}<div style="padding-top:18px"><button class="btn">Add certificate</button></div></form>`;
// which iPhones a certificate is for, with the IDs themselves, so nobody has to take RubyStore's word for it
const whose = (id, s) => { const d = ui.f['dev:' + id]; if (!d || d.all) return ''; const key = x => String(x).toLowerCase().replace(/[^a-z0-9]/g, ''), mine = d.mine.map(key), hit = d.listed.filter(x => mine.includes(key(x)));
  return h`<h2 class="gtitle">Which iPhones it is for</h2>${s.status === 'device' ? h`<div class="note">${ic('warn', 22)}<div><b>This iPhone does not seem to be listed</b>You can still install. If iOS refuses, get the newest profile for this certificate and add it below.</div></div>` : ''}<div class="group">${kv('Profile', d.name)}${kv('Profile ends', date(d.until))}${d.mine.length ? d.mine.map(x => kv(d.mine.length > 1 ? 'One of these is yours' : 'This iPhone', x, 1)) : kv('This iPhone', 'Not known until you pair')}${kv('Listed', hit.length ? 'Yes, 1 of ' + d.listed.length : d.mine.length ? 'No, ' + d.listed.length + ' others' : d.listed.length)}${d.listed.length <= 12 || ui.f['devs:' + id] ? d.listed.map(x => h`<div class="item"><span class="tx"><small class="sel">${x}</small></span></div>`) : h`<button class="quiet" data-do="allDevs" data-arg="${id}">Show all ${d.listed.length} IDs</button>`}</div><p class="gnote">This iPhone's ID comes ${d.how}.</p><div class="group with-lead" style="margin-top:10px">${item('file', 'Use another profile', { do: 'pickCert', sub: 'Pick a .mobileprovision made for this certificate' })}</div>`; };
V.pages.signer = id => {
  const s = signer(id); if (!s) return h`${nav('')}<p class="empty sec">This signer was removed.</p>`; const n = S.installed.filter(i => i.signer === id).length, d = ui.f['ids:' + id];
  if (s.kind === 'apple') return h`${nav(s.title)}<div class="ptitle"><h1>${s.team || 'Apple ID'}</h1><p class="sel">${s.title}</p></div>
    ${s.status === 'login' ? h`<div class="note">${ic('warn', 22)}<div><b>Sign in again</b>Apple ended this sign-in.<br><button data-do="signIn" data-arg="${id}">Sign in</button></div></div>` : ''}
    <div class="group" style="margin-top:16px">${kv('Account', s.free === false ? 'Apple Developer Program' : 'Free')}${kv('Team ID', s.teamId, 1)}${s.free !== false && s.slots ? kv('App slots', s.slots.used + ' of ' + s.slots.max + ' in use') : ''}${kv('Signs', plural(n, 'app'))}</div>
    <h2 class="gtitle">App IDs</h2><p class="gnote" style="margin-top:2px">${s.free === false ? 'Developer accounts can register as many as they need.' : 'Each new app needs one. Apple gives you 10 every 7 days, and they free up on their own.'}</p><div class="group">${!d ? h`<div class="item"><span class="tx"><b>Loading…</b></span></div>` : d.err ? h`<div class="item"><span class="tx"><b>Could not load them</b><small>${d.err}</small></span></div>` : !d.list.length ? h`<div class="item"><span class="tx"><b>None in use</b></span></div>` : d.list.map(a => h`<div class="item" data-k="${a.id}"><span class="tx"><b>${a.name}</b><small class="sel">${a.bundle}</small></span><span class="val">${a.expires ? 'Frees ' + when(a.expires) : ''}</span></div>`)}</div>
    <div class="group with-lead" style="margin-top:18px">${id !== S.defaultSigner ? item('check', 'Use for new apps', { do: 'useSigner', arg: id, plain: 1 }) : ''}${item('key', 'Signing certificate', { do: 'certMenu', arg: id, sub: 'Export it, or bring one from another sideloader' })}${item('out', 'Sign out', { do: 'dropSigner', arg: id, danger: 1 })}</div>`;
  return h`${nav(s.title)}<div class="ptitle"><h1>${s.title}</h1><p>${s.type || 'Certificate'}</p></div>
    <div class="life">${G({ size: 84, lit: bad(s) ? 0 : Math.min(7, (s.expires - nowS()) / DAY), center: Math.max(0, Math.min(999, Math.floor((s.expires - nowS()) / DAY))), unit: 'days' })}<div class="tx"><b>${bad(s) ? signerLine(s) : 'Good until ' + date(s.expires)}</b><small>${s.checked ? (s.status === 'revoked' ? 'Checked with Apple ' : 'Apple confirmed it ') + when(s.checked) : 'Not checked with Apple yet'}</small><button class="quiet" style="justify-content:flex-start;padding:0;min-height:36px;width:auto" data-do="checkCert" data-arg="${id}">Check now</button></div></div>
    <div class="group">${kv('Team', s.team)}${kv('Team ID', s.teamId, 1)}${kv('Works for', s.appId === '*' ? 'Any app' : s.appId, s.appId !== '*')}${kv('Devices', s.devices ? plural(s.devices, 'device') + (s.status === 'device' ? ', maybe not this one' : '') : 'Any')}${kv('Signs', plural(n, 'app'))}</div>
    ${whose(id, s)}
    ${(s.grants || []).length ? h`<h2 class="gtitle">Apps can use</h2><p class="gnote" style="margin-top:2px;font-size:.95rem;color:var(--ink)">${s.grants.join(', ')}</p>` : ''}
    <div class="group with-lead" style="margin-top:18px">${id !== S.defaultSigner && !bad(s) ? item('check', 'Use for new apps', { do: 'useSigner', arg: id, plain: 1 }) : ''}${!bad(s) && (S.installed.find(i => i.self) || {}).signer !== id ? item('gem', 'Sign RubyStore with it', { do: 'selfSign', arg: id, sub: 'So RubyStore itself lasts as long as the certificate' }) : ''}${item('trash', 'Remove certificate', { do: 'dropSigner', arg: id, danger: 1 })}</div>`;
};

// ---------------------------------------------------------------- questions the engine asks
V.sheets.ask = () => {
  const q = S.ask; if (!q) return '';
  if (q.kind === 'code') return h`<div class="sheethead"><h2>${q.title}</h2><p>${q.text}</p></div>${codeBox('ask')}${q.err ? h`<div class="group"><div class="err">${ic('warn', 20)}<span>${q.err}</span></div></div>` : ''}<div class="foot">${(q.options || []).map(o => h`<button class="quiet" data-do="answer" data-arg="${o.id}">${o.label}</button>`)}<button class="quiet" data-do="answer" data-arg="">Cancel</button></div>`;
  if (q.kind === 'guide') return h`<div class="sheethead"><h2>${q.title}</h2><p>${q.text}</p></div>${(q.steps || []).length ? h`<ol class="steps">${q.steps.map((t, i) => h`<li><span class="n">${i + 1}</span><span>${t}</span></li>`)}</ol>` : ''}<div class="foot">${(q.options || []).map((o, i) => h`<button class="${i ? 'quiet' : 'btn'}" data-do="answer" data-arg="${o.id}">${o.label}</button>`)}<button class="quiet" data-do="answer" data-arg="">Cancel</button></div>`;
  return h`<div class="sheethead"><h2>${q.title}</h2><p>${q.text}</p></div><div class="group with-ico" style="margin-top:8px">${(q.options || []).map(o => h`<button class="item" data-do="answer" data-arg="${o.id}">${o.icon !== undefined ? pic(o.icon, o.label, 's') : ''}<span class="tx"><b>${o.label}</b>${o.sub ? h`<small>${o.sub}</small>` : ''}</span></button>`)}</div><div class="foot"><button class="quiet" data-do="answer" data-arg="">Cancel</button></div>`;
};
const codeBox = w => { const v = ui.f.code || ''; return h`<div class="codein"><div class="code" aria-hidden="true">${[0, 1, 2, 3, 4, 5].map(i => h`<i class="${i === v.length ? 'at' : ''}">${v[i] || ''}</i>`)}</div><input type="text" inputmode="numeric" pattern="[0-9]*" autocomplete="one-time-code" maxlength="6" aria-label="6-digit code" data-in="code" data-w="${w}" value="${v}"></div>`; };

// ---------------------------------------------------------------- pairing
const pairSteps = dark => {
  const p = S.pair || {};
  return h`<ol class="steps"><li><span class="n">1</span><span><b>Open Settings</b><small>Privacy &amp; Security, then Developer Mode at the bottom</small></span></li><li><span class="n">2</span><span><b>Tap Pair with RubyStore</b><small>It appears there while this screen is open. Enter your passcode if asked</small></span></li><li><span class="n">3</span><span><b>Type the code</b><small>${p.code ? 'RubyStore also sent it as a notification' : 'RubyStore sends it as a notification the moment Settings asks'}</small></span></li></ol>${p.code ? h`<div class="code">${[...p.code].map(c => h`<i>${c}</i>`)}</div>` : ''}`;
};
V.sheets.pair = () => {
  const p = S.pair || {}, c = S.conn || {}, can = S.app.canSelfPair;
  if (p.state === 'done') return h`<div class="prog">${G({ size: 150, lit: 7 })}<h2>Paired</h2><p>${c.wifi && c.mac ? 'RubyStore connects directly. No VPN needed on Wi-Fi.' : 'RubyStore can now install apps on this iPhone.'}</p></div><div class="foot"><button class="btn" data-do="pairDone">Done</button></div>`;
  return h`<div class="sheethead"><h2>Pair this iPhone</h2><p>${can ? 'iOS only lets a paired host install apps. RubyStore can be that host, right on this iPhone.' : 'iOS only lets a paired host install apps. On this version of iOS a computer makes the pairing file once.'}</p></div>
    ${can && ['listening', 'code'].includes(p.state) ? pairSteps() : ''}${p.state === 'failed' ? h`<div class="group"><div class="err">${ic('warn', 20)}<span>${p.error}</span></div></div>` : ''}
    <div class="foot">${can ? (['idle', 'failed', 'starting', undefined].includes(p.state) ? h`<button class="btn" data-do="pairStart" ${p.state === 'starting' ? 'disabled' : ''}>${p.state === 'failed' ? 'Try again' : p.state === 'starting' ? 'Starting…' : 'Pair on this iPhone'}</button>` : h`<button class="btn" data-do="openSettings">Open Settings</button>`) : ''}<button class="${can ? 'quiet' : 'btn'}" data-do="pickPairing">Use a pairing file</button>${c.vpn && (c.self || c.mac) ? h`<button class="quiet" data-do="findPairing">Look for one in my other sideloaders</button>` : ''}</div>`;
};
V.sheets.vpn = () => { const a = (S.conn || {}).vpnApp, sr = a === 'Shadowrocket' || !a; return h`<div class="sheethead"><h2>${a ? 'Turn on ' + a : 'Set up a loopback VPN'}</h2><p>iOS will not let an app talk to its own iPhone, so a small VPN hands the connection back. Nothing leaves your phone.</p></div>${sr ? h`<ol class="steps"><li><span class="n">1</span><span><b>Open Shadowrocket</b><small>Settings, then Other</small></span></li><li><span class="n">2</span><span><b>Turn on Include Route</b><small>The one that says 10.7.0.1/32</small></span></li><li><span class="n">3</span><span><b>Turn the connection on</b><small>Come back here and RubyStore carries on by itself</small></span></li></ol>` : h`<ol class="steps"><li><span class="n">1</span><span><b>Open ${a}</b><small>Tap Connect</small></span></li><li><span class="n">2</span><span><b>Come back here</b><small>RubyStore carries on by itself</small></span></li></ol>`}<div class="note plain">${ic('bolt', 22)}<div><b>Skip this for good</b>A pairing file made by a Mac lets RubyStore connect directly on Wi-Fi, with no VPN.<br><button data-do="pickPairing">Use a pairing file</button></div></div><div class="foot"><button class="btn" data-do="openVPN">Open ${a || 'Shadowrocket'}</button></div>`; };
V.pages.connection = () => {
  const c = S.conn || {}, k = conn(), t = c.test;
  return h`${nav('Connection')}<div class="ptitle"><h1>Connection</h1><p>How RubyStore reaches this iPhone to install and refresh apps.</p></div>
    <div class="life">${G({ size: 84, lit: k.ok ? 7 : 0 })}<div class="tx"><b>${k.t}</b><small>${k.s}</small></div></div>
    <div class="actions" style="padding-top:18px"><button class="btn" data-do="testConn" ${t === 'busy' ? 'disabled' : ''}>${t === 'busy' ? 'Testing…' : 'Test it'}</button></div>
    ${t && t !== 'busy' ? h`<div class="${t.ok ? 'note plain' : 'note'}">${ic(t.ok ? 'check' : 'warn', 22)}<div><b>${t.title}</b>${t.text}</div></div>` : ''}
    <h2 class="gtitle">Pairing</h2><div class="group">${kv('Made on this iPhone', c.self ? 'Yes' : 'No')}${kv('Made by a Mac', c.mac ? 'Yes' : 'No')}</div><p class="gnote">One is enough. The Mac kind connects without a VPN.</p>
    <div class="group with-lead" style="margin-top:14px">${item('phone', c.self ? 'Pair again' : 'Pair this iPhone', { do: 'sheet', arg: 'pair' })}${item('file', 'Use a pairing file', { do: 'pickPairing' })}${c.self || c.mac ? item('loupe', 'Look in my other sideloaders', { do: 'findPairing', sub: 'Gravitonium, SideStore, StikDebug and Feather' }) : ''}${c.self || c.mac ? item('trash', 'Forget pairing', { do: 'forgetPairing', danger: 1 }) : ''}</div>`;
};
