// Blinds: phone remote for the house's roller blinds.
//
// Home Assistant only learns a moving blind's position about every 10 seconds, so each
// blind's drawing is animated at the window's estimated speed between reports and snapped
// to each real report. A move counts as finished when HA reports the target position, or
// when the position has not changed for QUIET ms. "Open"/"Closed" are only ever shown from
// a reported position, never from the estimate.
//
// Each window moves one or more blinds (its sections, left to right). The card's buttons
// move them all; tapping the picture of a window with several blinds shows a control for
// each one.
//
// A top-down/bottom-up shade (w.tdbu) is one fabric between two rails. Its two sections are
// the top and bottom rail, and their positions are distances from the head (0 = top,
// 100 = sill) rather than how open a blind is. Favorite moves to a position only the shade
// knows, so that move has no target (and no animation) until the reports settle.
{
const POLL_MS = 2000;
const QUIET = 16000;
const $ = id => document.getElementById(id);
const esc = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const now = () => performance.now();
const reduce = matchMedia('(prefers-reduced-motion: reduce)');

let W = [];        // windows in screen order, from /api/state
const U = {};      // per blind ("windowId/index"): what the app believes
const V = {};      // per window: error shown, sections panel open, last-rendered signature
let fails = 0;
const key = (w, i) => w.id + '/' + i;
const keys = w => w.sections.map((_, i) => key(w, i));
const multi = w => w.sections.length > 1;
const winOf = k => W.find(w => k.startsWith(w.id + '/'));

// ---- Window drawing: one shade per blind, positions left to right ----
// shape: {height: full|half, door: null|left|right (handle side), panes, grid: [cols, rows]}.
// One position for several panes means one roller across them all.
function drawWindow(sh, ps, size, pw) {
  const n = sh.panes, door = sh.door, half = sh.height === 'half', [cols, rows] = sh.grid;
  pw = pw || (door ? 52 : Math.round(Math.min(72, 168 / n)));
  const step = door ? pw - 4 : pw + 3, top = 12, bot = half ? 62 : 117;
  const pad = 12, H = 124, iw = (n - 1) * step + pw, Wd = iw + pad * 2, ph = bot - top;
  const one = ps.length === 1 && n > 1;
  const xs = Array.from({ length: n }, (_, i) => pad + i * step);
  const r = (c, x, y, w, h, rx = 0) => `<rect class="${c}" x="${x}" y="${y}" width="${w}" height="${h}" rx="${rx}"/>`;
  let o = r('floor', 0, 119, Wd, 2) + r('frame', pad - 4, top - 4, iw + 8, ph + 8, 1.5);
  if (half) o += r('ink', pad - 8, bot + 4, iw + 16, 4, 1);
  for (const x of xs) {
    o += r('glass', x, top, pw, ph);
    for (let c = 1; c < cols; c++) o += r('muntin', x + pw * c / cols - .75, top, 1.5, ph);
    for (let k = 1; k < rows; k++) o += r('muntin', x, top + ph * k / rows - .75, pw, 1.5);
  }
  const spans = one ? [[pad, iw]] : xs.map(x => [x, pw]);
  let shade = '';
  spans.forEach(([x, w], i) => {
    const s = ph * (100 - (ps[i] ?? ps[0])) / 100;
    if (s > 0) shade += r('fabric', x, top, w, s);
    shade += r('rail', x, top + Math.max(0, s - 3), w, 3.5);
  });
  if (!one) o += shade;
  for (const x of xs) o += r('outline', x, top, pw, ph);
  if (door) { // the handle's panel slides: it is in front, handle on its outer edge
    const L = door === 'left', x = L ? xs[0] : xs[n - 1];
    o += r('stile', L ? x + pw - 4 : x, top, 4, ph);
    if (one) o += shade;
    o += r('ink', L ? x + 4 : x + pw - 7, top + ph / 2 - 11, 3, 22, 1.5) + r('ink', pad - 4, bot + 1, iw + 8, 4, 1);
  } else if (one) o += shade;
  return `<svg viewBox="0 0 ${Wd} ${H}" width="${Math.round(Wd * size / H)}" height="${size}" aria-hidden="true">${o}</svg>`;
}

// A top-down/bottom-up shade: fabric between the top rail (T) and bottom rail (B), both
// measured from the head. `mark` flags one rail, for its control in the sections panel.
function drawShade(sh, T, B, size, mark) {
  const half = sh.height === 'half', [cols, rows] = sh.grid;
  const pad = 12, H = 124, pw = 64, top = 12, bot = half ? 62 : 117, ph = bot - top, Wd = pw + pad * 2, x = pad;
  const r = (c, x, y, w, h, rx = 0) => `<rect class="${c}" x="${x}" y="${y}" width="${w}" height="${h}" rx="${rx}"/>`;
  let o = r('floor', 0, 119, Wd, 2) + r('frame', pad - 4, top - 4, pw + 8, ph + 8, 1.5) + r('glass', x, top, pw, ph);
  if (half) o += r('ink', pad - 8, bot + 4, pw + 16, 4, 1);
  for (let c = 1; c < cols; c++) o += r('muntin', x + pw * c / cols - .75, top, 1.5, ph);
  for (let k = 1; k < rows; k++) o += r('muntin', x, top + ph * k / rows - .75, pw, 1.5);
  const yT = top + ph * T / 100, yB = top + ph * B / 100;
  if (yB - yT > .5) o += r('fabric', x, yT, pw, yB - yT);
  const rt = Math.min(yT, bot - 7), rb = Math.max(yB - 3.5, rt + 3.5);
  o += r('rail', x, rt, pw, 3.5) + r('rail', x, rb, pw, 3.5);
  if (mark != null) o += r('ink', x - 7, (mark ? rb : rt) - 1, 4, 5.5, 1);
  o += r('outline', x, top, pw, ph) + r('ink', pad - 6, top - 8, pw + 12, 6, 2);
  return `<svg viewBox="0 0 ${Wd} ${H}" width="${Math.round(Wd * size / H)}" height="${size}" aria-hidden="true">${o}</svg>`;
}

// ---- Model, per blind ----
function est(k) {
  const u = U[k], w = winOf(k);
  if (u.base == null) return null;
  if (!u.moving || reduce.matches || u.target == null) return u.base;
  const e = u.base + u.dir * (100 / w.secs) * (now() - u.at) / 1000;
  return Math.max(0, Math.min(100, u.dir > 0 ? Math.min(e, u.target) : Math.max(e, u.target)));
}
const rnd = p => p == null ? null : Math.round(p);
const finish = (u, short) => Object.assign(u, { moving: false, short, ext: false, base: u.rep, at: now() });

function apply(list) {
  if (!W.length) {
    W = list.map(w => ({ ...w, sections: w.sections?.length ? w.sections : [{ name: w.name, position: w.position }] }));
    for (const w of W) {
      V[w.id] = { err: false, open: false, sig: '', goal: null };
      w.sections.forEach((s, i) => {
        U[key(w, i)] = { rep: s.position, base: s.position, at: now(), changed: now(), cmdAt: -1e9, stopAt: -1e9,
          moving: false, dir: 0, target: null, short: false, ext: false };
      });
    }
    render();
    return;
  }
  const t = now();
  for (const fresh of list) {
    const w = W.find(x => x.id === fresh.id);
    if (!w) continue;
    (fresh.sections || []).forEach((s, i) => {
      const u = U[key(w, i)], p = s.position;
      if (!u || p == null) return;
      if (p !== u.rep) {
        const prev = u.rep;
        Object.assign(u, { rep: p, base: p, at: t, changed: t });
        if (u.moving) { if (p === u.target) finish(u, false); }
        else if (prev != null && t - u.stopAt > QUIET) {
          // moved by something else: the remote, the Levolor app or an automation
          const target = w.tdbu ? null : p > prev ? 100 : 0;
          Object.assign(u, { moving: true, dir: p > prev ? 1 : -1, target, cmdAt: t, short: false, ext: true });
          V[w.id].goal = null;
        }
      } else if (u.moving && t - Math.max(u.changed, u.cmdAt) > QUIET) {
        finish(u, u.target != null && p !== u.target && !u.ext);
      }
    });
    refresh(w);
  }
  paint();
}

// Where each blind (or rail) of the window should end up: null = unknown (Favorite),
// undefined = not moved.
function targets(w, what, idx) {
  const ks = keys(w);
  if (what === 'favorite') return ks.map(() => null);
  if (!w.tdbu) return ks.map((_, i) => idx == null || idx === i ? (what === 'open' ? 100 : 0) : undefined);
  if (idx == null) return what === 'open' ? [0, 0] : [0, 100]; // open: all fabric up at the head; close: head to sill
  // one rail: open = up, close = down; it stops where it meets the other rail
  const other = est(ks[1 - idx]) ?? (idx ? 0 : 100);
  return idx === 0 ? [what === 'open' ? 0 : other, undefined] : [undefined, what === 'open' ? other : 100];
}

async function act(w, what, idx) {
  const ks = keys(w), t = now(), tg = what === 'stop' ? null : targets(w, what, idx);
  const moved = idx == null ? ks : [ks[idx]];
  const before = ks.map(k => ({ ...U[k] })), goal = V[w.id].goal;
  for (const k of moved) {
    const u = U[k], e = est(k);
    if (what === 'stop') {
      Object.assign(u, { base: e == null ? u.rep : Math.round(e), at: t, moving: false, short: false, ext: false, stopAt: t });
      continue;
    }
    const target = tg[ks.indexOf(k)];
    if (target === undefined) continue;
    if (target === null) {
      Object.assign(u, { base: e, at: t, moving: true, dir: 0, target: null, cmdAt: t, short: false, ext: false });
    } else if (e == null || Math.round(e) !== Math.round(target)) {
      const from = e == null ? 100 - target : e;
      Object.assign(u, { base: from, at: t, moving: true, dir: target > from ? 1 : -1, target: Math.round(target), cmdAt: t, short: false, ext: false });
    }
  }
  if (what !== 'stop') V[w.id].goal = idx == null ? what : 'edge';
  V[w.id].err = false;
  refresh(w, true); paint();
  const url = `/api/windows/${encodeURIComponent(w.id)}/` + (idx == null ? what : `sections/${idx}/${what}`);
  try {
    const r = await fetch(url, { method: 'POST' });
    if (!r.ok) throw new Error(r.status);
  } catch (_) {
    ks.forEach((k, i) => Object.assign(U[k], before[i], { at: now() }));
    V[w.id].err = true; V[w.id].goal = goal;
    refresh(w, true); paint();
  }
}

async function poll() {
  try {
    const r = await fetch('/api/state', { cache: 'no-store' });
    if (!r.ok) throw new Error(r.status);
    const d = await r.json();
    fails = 0;
    apply(d.windows);
  } catch (_) {
    fails++;
  }
  $('offline').hidden = fails < 2;
  if (fails >= 2 && !W.length) $('rooms').innerHTML = '';
}

// ---- Words ----
const pctText = (p, short) => p >= 100 ? 'Open' : p <= 0 ? 'Closed' : (short ? 'Stopped at ' : '') + p + '% open';
const rails = w => keys(w).map(k => rnd(est(k)));
// A shade's look: 'open' (fabric all at the head), 'closed' (head to sill), 'top' (fabric
// down to the sill, top uncovered), 'part', or null when a rail isn't reporting.
function shadeLook(w) {
  const [T, B] = rails(w);
  if (T == null || B == null) return null;
  return B - T <= 1 ? 'open' : T <= 0 && B >= 100 ? 'closed' : B >= 100 ? 'top' : 'part';
}
const movingWords = w => ({ open: 'Opening…', close: 'Closing…', favorite: 'Moving to favorite…' })[V[w.id].goal];
function unitStatus(k) {
  const u = U[k], p = rnd(est(k)), w = winOf(k);
  if (w.tdbu) {
    if (u.moving) return ['Moving…', true];
    const [T, B] = rails(w);
    if (p == null) return ['Not responding', false];
    if (k === keys(w)[0]) return [T <= 0 ? 'At the top' : B - T <= 1 ? 'Meets the bottom edge' : T + '% down', false];
    return [B >= 100 ? 'At the sill' : B - T <= 1 ? 'Meets the top edge' : (100 - B) + '% up', false];
  }
  if (u.moving) return [u.dir > 0 ? 'Opening…' : u.dir < 0 ? 'Closing…' : 'Moving…', true];
  return [p == null ? 'Not responding' : pctText(p, u.short), false];
}
function windowStatus(w) {
  const ks = keys(w), mv = ks.find(k => U[k].moving);
  if (mv) return [movingWords(w) || (w.tdbu || !U[mv].dir ? 'Moving…' : U[mv].dir > 0 ? 'Opening…' : 'Closing…'), true];
  if (w.tdbu) {
    const look = shadeLook(w);
    if (!look) return ['Not responding', false];
    if (look === 'part' && ks.some(k => U[k].short)) return ['Stopped part way', false];
    return [{ open: 'Open', closed: 'Closed', top: 'Top open', part: 'Partly open' }[look], false];
  }
  const ps = ks.map(k => rnd(est(k)));
  if (ps.every(p => p == null)) return ['Not responding', false];
  if (ps.every(p => p === ps[0])) return [pctText(ps[0], ks.some(k => U[k].short)), false];
  const open = w.sections.filter((_, i) => ps[i] > 0).map(s => s.name);
  if (open.length === ps.length) return ['Partly open', false];
  if (ps.length === 2) return [`${open[0]} open`, false];
  return [`Section${open.length > 1 ? 's' : ''} ${open.join(open.length > 2 ? ', ' : ' and ')} open`, false];
}
function windowMode(w) {
  const ks = keys(w);
  if (ks.some(k => U[k].moving)) return 'stop';
  if (w.tdbu) return { open: 'to-close', closed: 'to-open' }[shadeLook(w)] || 'both';
  const ps = ks.map(k => rnd(est(k)));
  if (ps.some(p => p == null)) return 'both';
  return ps.every(p => p >= 100) ? 'to-close' : ps.every(p => p <= 0) ? 'to-open' : 'both';
}

// ---- Rendering ----
const UP = '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 15l6-6 6 6"/></svg>';
const DOWN = '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6"/></svg>';
const EDGES = '<svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><rect x="1.5" y="1.5" width="11" height="11" rx="1.5"/><path d="M1.5 5h11M1.5 9.5h11"/></svg>';
const STAR = '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true"><path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.8l-5.2 2.8 1-5.8-4.3-4.1 5.9-.9z"/></svg>';
const SPLIT = '<svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><rect x="1.5" y="1.5" width="11" height="11" rx="1.5"/><path d="M7 1.5v11"/></svg>';

function render() {
  const rooms = [...new Set(W.map(w => w.room))];
  $('rooms').innerHTML = rooms.map(room => `<section><h2>${esc(room)}</h2>${W.filter(w => w.room === room).map(w => {
    const id = esc(w.id), name = esc(w.name), n = w.sections.length;
    return `
    <article aria-label="${esc(w.room === w.name ? w.name : w.room + ' ' + w.name)}">
      <div class="top">${multi(w)
        ? `<button class="drawbtn" data-tog="${id}" aria-expanded="false" aria-controls="x-${id}" aria-label="${w.tdbu ? `Move the top and bottom edges of ${name} separately` : `Control each section of ${name}`}"><span id="d-${id}"></span><span class="hint">${w.tdbu ? EDGES : SPLIT}</span></button>`
        : `<div class="draw" id="d-${id}"></div>`}
        <div><h3>${name}</h3><p class="status" id="s-${id}" aria-live="polite"></p></div></div>
      <p class="err" id="e-${id}" hidden>Couldn’t reach this blind. Try again.</p>
      <div id="c-${id}"></div>
      ${multi(w) ? `<div class="secs${n > 2 ? ' narrow' : ''}" id="x-${id}" hidden>
        <p class="cap">${w.tdbu ? 'Move each edge of the shade. An edge stops when it meets the other one.' : n > 2 ? 'Each section, left to right' : 'Each side'}</p>
        <div class="secgrid" style="grid-template-columns:repeat(${n},minmax(0,1fr))">${w.sections.map((s, i) => `
          <div class="sec"><span id="sd-${id}-${i}"></span><span class="slabel">${esc(s.name)}</span>
            <span class="sstat" id="ss-${id}-${i}"></span><div class="sctl" id="sc-${id}-${i}"></div></div>`).join('')}
        </div>
        <button class="link" data-tog="${id}">${w.tdbu ? 'Hide' : 'Hide sections'}</button>
      </div>` : ''}
    </article>`;
  }).join('')}</section>`).join('');
  W.forEach(w => refresh(w, true));
  paint();
}

// Rebuild a window's buttons only when what they should be changes (keeps taps and focus steady).
// At an end, the way back is the one clear action: wide and filled; the other shrinks to an
// icon. Part-way, both are equal. Open is always on the left, Close on the right.
function refresh(w, force) {
  const v = V[w.id], mode = windowMode(w);
  const sig = [mode, v.open, v.err, ...keys(w).map(k => U[k].moving)].join();
  if (!force && sig === v.sig) return;
  v.sig = sig;
  const id = esc(w.id), name = esc(w.name), c = $('c-' + w.id), card = c.closest('article');
  const focused = card.contains(document.activeElement) ? document.activeElement.dataset : null;
  const b = (a, main) => {
    const label = a === 'open' ? 'Open' : 'Close', icon = a === 'open' ? UP : DOWN;
    return main === false
      ? `<button class="mini" data-id="${id}" data-act="${a}" aria-label="${label} ${name}">${icon}</button>`
      : `<button class="${main ? 'pri' : ''}" data-id="${id}" data-act="${a}">${icon}${label}</button>`;
  };
  const pair = mode === 'both'
    ? `<div class="pair">${b('open', null)}${b('close', null)}</div>`
    : `<div class="pair ${mode}">${b('open', mode === 'to-open')}${b('close', mode === 'to-close')}</div>`;
  c.innerHTML = mode === 'stop'
    ? `<button class="stop" data-id="${id}" data-act="stop">Stop</button>`
    : w.favorite
      ? `<div class="ctl">${pair}<button class="alt" data-id="${id}" data-act="favorite" aria-label="Move ${name} to its favorite position">${STAR}Move to favorite</button></div>`
      : pair;
  $('e-' + w.id).hidden = !v.err;
  if (multi(w)) {
    $('x-' + w.id).hidden = !v.open;
    card.querySelector('.drawbtn').setAttribute('aria-expanded', String(v.open));
    w.sections.forEach((s, i) => {
      const sn = esc(s.name), [o, c2] = w.tdbu ? ['Up', 'Down'] : ['Open', 'Close'];
      const al = a => w.tdbu ? `Move the ${sn.toLowerCase()} ${a.toLowerCase()}` : `${a} ${sn}`;
      $(`sc-${w.id}-${i}`).innerHTML = U[key(w, i)].moving
        ? `<button class="stop" data-id="${id}" data-sec="${i}" data-act="stop" aria-label="Stop ${sn}">Stop</button>`
        : `<button data-id="${id}" data-sec="${i}" data-act="open" aria-label="${al(o)}">${UP}<span class="t">${o}</span></button>
           <button data-id="${id}" data-sec="${i}" data-act="close" aria-label="${al(c2)}">${DOWN}<span class="t">${c2}</span></button>`;
    });
  }
  if (focused?.act) {
    const sel = `button[data-act="${focused.act}"]` + (focused.sec ? `[data-sec="${focused.sec}"]` : ':not([data-sec])');
    (card.querySelector(sel) || card.querySelector(focused.sec ? `[data-sec="${focused.sec}"]` : '[data-act]:not([data-sec])'))?.focus();
  }
}

const drawn = {};
let raf = 0;
function paint() {
  let moving = false;
  for (const w of W) {
    const v = V[w.id], ks = keys(w);
    const ps = ks.map((k, i) => { const e = est(k); return e == null ? (w.tdbu ? i * 100 : 100) : Math.round(e * 2) / 2; });
    const sig = ps.join() + (v.open ? '|open' : '');
    if (drawn[w.id] !== sig) {
      $('d-' + w.id).innerHTML = w.tdbu ? drawShade(w.shape, ps[0], ps[1], 88) : drawWindow(w.shape, ps, 88);
      if (multi(w) && v.open) ps.forEach((p, i) => {
        $(`sd-${w.id}-${i}`).innerHTML = w.tdbu ? drawShade(w.shape, ps[0], ps[1], 64, i) : drawWindow({ ...w.shape, panes: 1, door: null }, [p], 64, 44);
      });
      drawn[w.id] = sig;
    }
    const [text, live] = windowStatus(w), s = $('s-' + w.id);
    if (s.textContent !== text) s.textContent = text;
    s.className = 'status' + (live ? ' live' : '');
    if (multi(w) && v.open) ks.forEach((k, i) => {
      const [t2, l2] = unitStatus(k), e = $(`ss-${w.id}-${i}`);
      if (e.textContent !== t2) e.textContent = t2;
      e.className = 'sstat' + (l2 ? ' live' : '');
    });
    moving ||= ks.some(k => U[k].moving);
  }
  if (moving && !reduce.matches && !raf) raf = requestAnimationFrame(() => { raf = 0; paint(); });
}

// ---- Events and polling ----
$('rooms').addEventListener('click', e => {
  const tog = e.target.closest('[data-tog]');
  if (tog) {
    const w = W.find(x => x.id === tog.dataset.tog), v = V[w.id];
    v.open = !v.open;
    refresh(w, true); paint();
    if (!v.open) tog.closest('article').querySelector('.drawbtn').focus();
    return;
  }
  const b = e.target.closest('button[data-act]');
  if (b) act(W.find(x => x.id === b.dataset.id), b.dataset.act, b.dataset.sec == null ? null : Number(b.dataset.sec));
});
$('openAll').addEventListener('click', () => W.forEach(w => act(w, 'open')));
$('closeAll').addEventListener('click', () => W.forEach(w => act(w, 'close')));

let timer = 0;
async function loop() {
  clearTimeout(timer);
  await poll();
  if (document.visibilityState === 'visible') timer = setTimeout(loop, POLL_MS);
}
document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') loop(); });
loop();
}
