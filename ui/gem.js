// The seven-facet gem, seen from above. One wedge of facets per day of life left.
// gem({size, lit, center, unit, busy, field}) returns an SVG string. `lit` may be fractional.
(function () {
  'use strict';
  const N = 7, TAU = Math.PI * 2, C = 100, R = 96, RT = 47, RS = 69;
  const pt = (a, r) => [C + r * Math.sin(a), C - r * Math.cos(a)];
  const P = pts => pts.map(p => p[0].toFixed(2) + ',' + p[1].toFixed(2)).join(' ');
  const mix = (a, b, t) => a.map((v, i) => Math.round(v + (b[i] - v) * t));
  const rgb = c => 'rgb(' + c.join(',') + ')';
  // three stops: shadow, body, light. "field" is for the ruby background, "plain" for white or garnet.
  const TONES = { field: [[92, 0, 28], [226, 30, 84], [255, 196, 210]], plain: [[104, 0, 30], [200, 8, 62], [255, 122, 156]] };
  const LIGHT = -0.62; // the light comes from the upper left
  function tone(set, angle, lift) {
    const k = Math.max(0, Math.min(1, (Math.cos(angle - LIGHT) + 1) / 2 * .8 + lift));
    return rgb(k < .5 ? mix(set[0], set[1], k * 2) : mix(set[1], set[2], (k - .5) * 2));
  }
  function wedge(i) {
    const a = i * TAU / N, h = TAU / N / 2, V = pt(a, RT), V2 = pt(a + 2 * h, RT), S = pt(a + h, RS), S0 = pt(a - h, RS), G = pt(a, R), H = pt(a + h, R), G2 = pt(a + 2 * h, R);
    return [ // [points, facing angle, lift]
      [[V, S0, G, S], a, .06], [[V, V2, S], a + h, .2], [[S, G, H], a + h * .55, -.1], [[S, H, G2], a + h * 1.45, -.02]];
  }
  const W = Array.from({ length: N }, (_, i) => wedge(i));
  const TABLE = P(Array.from({ length: N }, (_, i) => pt(i * TAU / N, RT)));

  function gem(o) {
    const size = o.size || 200, lit = Math.max(0, Math.min(N, o.lit == null ? N : o.lit)), set = TONES[o.field ? 'field' : 'plain'];
    const small = size < 64, mid = size < 120, off = o.field ? 'rgba(255,255,255,.07)' : 'var(--off)', line = o.field ? 'rgba(255,255,255,.34)' : 'var(--bg)';
    let s = '';
    for (let i = 0; i < N; i++) {
      const on = Math.max(0, Math.min(1, lit - i));
      const facets = small ? [[[pt(i * TAU / N, RT - 6), pt(i * TAU / N, R), pt((i + 1) * TAU / N, R), pt((i + 1) * TAU / N, RT - 6)], (i + .5) * TAU / N, .06]] : W[i];
      for (const [pts, ang, lift] of facets) {
        const p = P(pts);
        if (on < 1) s += '<polygon points="' + p + '" fill="' + off + '" stroke="' + line + '" stroke-width="' + (small ? 9 : 1) + '" stroke-linejoin="round"/>';
        if (on > 0) s += '<polygon class="f" points="' + p + '" fill="' + tone(set, ang, lift) + '" fill-opacity="' + on.toFixed(2) + '" stroke="' + (small ? line : tone(set, ang, lift + .06)) + '" stroke-opacity="' + on.toFixed(2) + '" stroke-width="' + (small ? 9 : .6) + '" stroke-linejoin="round"/>';
      }
    }
    const has = lit > 0, tableFill = small ? 'none' : has ? (o.field ? '#fff1f4' : 'var(--raise)') : 'none';
    if (!small) s += '<polygon points="' + TABLE + '" fill="' + tableFill + '" stroke="' + (has ? 'rgba(255,255,255,.9)' : line) + '" stroke-width="1.4" stroke-linejoin="round"/>';
    if (o.busy) s += '<g class="glint"><polygon points="' + P([pt(-.2, RT), pt(0, R), pt(.2, RT)]) + '" fill="#fff" fill-opacity=".55"/></g>';
    const ink = has ? (o.field ? '#8f002b' : 'var(--ruby)') : (o.field ? '#fff' : 'var(--mute)');
    if (o.center != null) {
      const t = String(o.center), unit = o.unit && !mid, fs = t.length > 3 ? 27 : t.length > 2 ? (mid ? 42 : 36) : mid ? 60 : 50, y = unit ? C + fs * .16 : C + fs * .35;
      if (!small) s += '<text class="n" x="100" y="' + y.toFixed(1) + '" font-size="' + fs + '" fill="' + ink + '">' + t.replace(/[&<>]/g, '') + '</text>';
      if (unit) s += '<text class="u" x="100" y="' + (y + 15.5).toFixed(1) + '" font-size="11.5" fill="' + ink + '">' + String(o.unit).replace(/[&<>]/g, '') + '</text>';
    }
    return '<svg class="gem' + (o.busy ? ' busy' : '') + '" width="' + size + '" height="' + size + '" viewBox="0 0 200 200" ' + (o.label ? 'role="img" aria-label="' + String(o.label).replace(/["&<>]/g, '') + '"' : 'aria-hidden="true"') + '>' + s + '</svg>';
  }
  // the cut-corner shape for the Add button
  gem.cut = size => '<svg class="cut" width="' + size + '" height="' + size + '" viewBox="0 0 60 60" aria-hidden="true"><polygon points="17,0 43,0 60,17 60,43 43,60 17,60 0,43 0,17" fill="#b3043a"/><polygon points="17,0 43,0 38,7 22,7" fill="#f58ba7"/><polygon points="0,17 17,0 22,7 7,22" fill="#e8547c"/><polygon points="0,17 7,22 7,38 0,43" fill="#cf2456"/><polygon points="43,0 60,17 53,22 38,7" fill="#d9396a"/><polygon points="60,17 60,43 53,38 53,22" fill="#940030"/><polygon points="0,43 7,38 22,53 17,60" fill="#94002f"/><polygon points="17,60 22,53 38,53 43,60" fill="#6d001d"/><polygon points="43,60 38,53 53,38 60,43" fill="#5c0018"/></svg>';
  window.gem = gem;
})();
