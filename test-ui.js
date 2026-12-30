// Drives the demo UI in Chrome at iPhone 18 Pro Max size and takes pictures.
const { chromium } = require('/opt/npm-tools/node_modules/playwright');
module.exports = async (fn, o = {}) => {
  const b = await chromium.launch({ executablePath: '/usr/bin/google-chrome', args: ['--no-sandbox', '--allow-file-access-from-files'] });
  const c = await b.newContext({ viewport: { width: o.w || 440, height: o.h || 956 }, deviceScaleFactor: o.dpr || 2, hasTouch: true, isMobile: true, colorScheme: o.dark ? 'dark' : 'light' });
  const p = await c.newPage(); const errs = []; p.on('pageerror', e => errs.push(e.message + '\n' + (e.stack || '').split('\n')[1])); p.on('console', m => { if (m.type() === 'error') errs.push('console: ' + m.text()); });
  await p.addInitScript(() => { const s = document.createElement('style'); s.textContent = ':root{--top:59px!important;--bottom:34px!important}'; document.addEventListener('DOMContentLoaded', () => document.head.appendChild(s)); });
  await p.goto((o.url || 'file:///home/claude/ruby/ui/demo.html') + '?fast' + (o.q || '')); await p.waitForTimeout(350);
  try { await fn(p, async n => { await p.waitForTimeout(o.settle || 520); await p.screenshot({ path: '/tmp/s_' + n + '.png' }); }); } finally { await b.close(); }
  if (errs.length) { console.log('ERRORS', [...new Set(errs)].slice(0, 10)); process.exitCode = 1; } else console.log('no script errors');
};
