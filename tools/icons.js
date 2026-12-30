// Draws RubyStore's app icons from the same facet geometry the app uses.
global.window = {}; require('../ui/gem.js'); new Function('window', require('fs').readFileSync(__dirname + '/../ui/rain.js', 'utf8').split('// ---- the weather')[0])(global.window); const fs = require('fs'), { execFileSync } = require('child_process');
const g = o => window.gem(o).replace(/^<svg[^>]*>/, '').replace(/<\/svg>$/, '');
const wrap = (bg, body, defs = '') => `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024"><defs>${defs}</defs>${bg}${body}</svg>`;
const gem = (scale, field, ty = 0) => `<g transform="translate(${512 - 100 * scale} ${512 - 100 * scale + ty}) scale(${scale})">${g({ size: 200, lit: 7, field })}</g>`;
const poly = (pts, f, x = '') => `<polygon points="${pts.map(p => p.join(',')).join(' ')}" fill="${f}" ${x}/>`;
const oct = (x0, y0, x1, y1, c) => [[x0 + c, y0], [x1 - c, y0], [x1, y0 + c], [x1, y1 - c], [x1 - c, y1], [x0 + c, y1], [x0, y1 - c], [x0, y0 + c]];
function emerald() { // step cut, three rings of facets
  const rings = [oct(232, 142, 792, 882, 128), oct(286, 212, 738, 812, 104), oct(346, 288, 678, 736, 80)];
  const shade = [['#ff9db5', '#e6396a', '#c4094a', '#83001f', '#5c0016', '#74001d', '#b5063c', '#f06d92'], ['#ff7da0', '#cf1f55', '#a90138', '#700020', '#8a0028', '#8d002c', '#cf1b52', '#ff93af']];
  let s = '';
  for (let r = 0; r < 2; r++) for (let i = 0; i < 8; i++) { const j = (i + 1) % 8; s += poly([rings[r][i], rings[r][j], rings[r + 1][j], rings[r + 1][i]], shade[r][i], 'stroke-width="2" stroke="' + shade[r][i] + '"'); }
  return s + poly(rings[2], '#fff0f3') + poly([rings[2][0], [512, 288], [346, 560], rings[2][7]], '#fff');
}
const line = () => { let s = g({ size: 200, lit: 0, field: true }).replace(/fill="rgba\(255,255,255,\.07\)"/g, 'fill="none"').replace(/stroke="rgba\(255,255,255,\.34\)"/g, 'stroke="#b3043a"').replace(/stroke-width="1"/g, 'stroke-width="1.7"').replace(/stroke-width="1.4"/g, 'stroke-width="2.6"'); return `<g transform="translate(${512 - 390} ${512 - 390}) scale(3.9)">${s}</g><path d="M512 60v92M512 872v92M60 512h92M872 512h92" stroke="#b3043a" stroke-width="7"/>`; };
const bg = c => `<rect width="1024" height="1024" fill="${c}"/>`;
const A = { round: wrap(bg('#a30030'), gem(4.05, true)), emerald: wrap(bg('#ffe3ea'), emerald()), night: wrap(bg('#260411'), gem(4.05, false).replace('var(--raise)', '#ffe9ef')), paper: wrap(bg('#ffffff'), line()) };
// the rain look: drop, night, puddle, window
const D = (lit, col, k, x = 512, y = 512) => `<g transform="translate(${x - 100 * k} ${y - 100 * k}) scale(${k})">${window.raindrop({ size: 200, lit }).replace(/^<svg[^>]*>/, '').replace('</svg>', '').replace('class="shell"', `fill="${col[0]}"`).replace('class="water"', `fill="${col[1]}"`).replace('class="edge"', `fill="none" stroke="${col[2]}"`).replace('stroke-width="3"', 'stroke-width="5"').replace('class="shine"', `fill="none" stroke="${col[3]}" stroke-linecap="round"`)}</g>`;
const grad = (id, a, b) => `<linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`;
const rings = (x, y, c, n = 3) => Array.from({ length: n }, (_, i) => `<ellipse cx="${x}" cy="${y}" rx="${140 + i * 130}" ry="${36 + i * 34}" fill="none" stroke="${c}" stroke-width="${15 - i * 3}" stroke-opacity="${.95 - i * .27}"/>`).join('');
const fall = (c, l) => l.map(([x, y, n, o]) => `<path d="M${x} ${y}l${-n * .06} ${n}" stroke="${c}" stroke-width="11" stroke-linecap="round" stroke-opacity="${o}"/>`).join('');
const RAIN = [[170, 120, 130, .5], [330, 250, 90, .35], [700, 90, 110, .4], [850, 230, 150, .5], [120, 480, 100, .35], [900, 560, 110, .35]];
Object.assign(A, {
  rain: wrap('<rect width="1024" height="1024" fill="url(#a)"/>', fall('#eaf5f8', RAIN) + rings(512, 838, '#eaf5f8') + D(4.6, ['rgba(255,255,255,.16)', '#d9eef4', '#ffffff', '#6f9cab'], 3.3, 512, 470), grad('a', '#3a5c6b', '#7fa6b2')),
  rainnight: wrap('<rect width="1024" height="1024" fill="url(#a)"/>', fall('#8ccadb', RAIN) + rings(512, 838, '#8ccadb') + D(4.6, 'rgba(140,202,219,.1) #4f93a8 #b5e0ec #e6f6fa'.split(' '), 3.3, 512, 470), grad('a', '#0c1922', '#233c48')),
  ripple: wrap(bg('#e4ecef'), rings(512, 560, '#1f647a', 4) + `<circle cx="512" cy="300" r="52" fill="#1f647a"/>`),
  pane: wrap('<rect width="1024" height="1024" fill="url(#a)"/>', `<g fill="none" stroke="#17323d" stroke-width="40"><rect x="172" y="132" width="680" height="760" rx="60" fill="url(#b)"/><path d="M512 132v760M172 512h680"/></g>` + fall('#ffffff', [[270, 220, 120, .8], [410, 330, 90, .6], [610, 210, 100, .7], [760, 300, 130, .8], [300, 620, 110, .7], [430, 720, 90, .6], [640, 650, 130, .8], [770, 590, 90, .6]]), grad('a', '#c9d9de', '#b2c8cf') + grad('b', '#48707f', '#86aab6')),
});
const out = process.argv[2], sizes = { '60x60@2x': 120, '60x60@3x': 180, '76x76@2x~ipad': 152, '83.5x83.5@2x~ipad': 167 };
fs.mkdirSync(out, { recursive: true });
for (const [k, svg] of Object.entries(A)) {
  fs.writeFileSync('/tmp/i.svg', svg.replace(/var\(--[a-z]+\)/g, '#f1d3da'));
  execFileSync('rsvg-convert', ['-w', 1024, '-h', 1024, '/tmp/i.svg', '-o', `${out}/${k}-1024.png`]);
  for (const [n, px] of Object.entries(sizes)) execFileSync('convert', [`${out}/${k}-1024.png`, '-alpha', 'off', '-filter', 'Lanczos', '-resize', `${px}x${px}`, '-strip', `PNG24:${out}/Icon-${k}${n}.png`]);
  execFileSync('convert', [`${out}/${k}-1024.png`, '-alpha', 'off', '-resize', '228x228', '-strip', `PNG24:${__dirname}/../ui/img/icon-${k}.png`]);
}
