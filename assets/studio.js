/* er0s studio — the console around the real engine. No framework, no build. */
'use strict';

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
const app = $('#app');
const toasts = $('#toasts');

const SIZES = [
  ['180x320', '180 × 320'], ['270x480', '270 × 480'], ['360x640', '360 × 640'],
  ['540x960', '540 × 960'], ['1080x1920', '1080 × 1920'],
  ['480x270', '480 × 270'], ['640x360', '640 × 360'], ['1280x720', '1280 × 720'],
  ['1080x1080', '1080 × 1080'],
];
const STYLE_LABELS = {
  none: 'Nessuno', cosmic: 'Cosmic', warm: 'Caldo', noir: 'Noir',
  pop: 'Pop', soft: 'Soft', poster: 'Poster', blueprint: 'Blueprint',
};

const S = {
  ready: false,
  film: '', fps: 30, frames: 0, duration: 0, shots: [], size: [270, 480],
  look: { ss: 1, style: null, bloom: null, bt: null, fog: null },
  lookBase: null,
  frame: 0, playing: false,
  renderer: '', render: null, films: [], job: null,
  front: 'a', want: 0, loadAt: 0,
  clipPending: false, pollTimer: 0, lastJob: '',
};

/* ---------- small helpers ---------- */
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const pad = (n) => String(n).padStart(2, '0');
const fmtNum = (v, d = 2) => Number(v).toFixed(d).replace('.', ',');

function tc(frame) {
  const fps = S.fps || 30;
  const t = frame / fps;
  const h = Math.floor(t / 3600);
  const m = Math.floor(t / 60) % 60;
  const s = Math.floor(t) % 60;
  const f = Math.floor(frame % fps);
  return `${pad(h)}:${pad(m)}:${pad(s)}:${pad(f)}`;
}
function clock(sec) {
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec) % 60;
  return `${m}:${pad(s)}`;
}
function secs(sec) {
  if (sec >= 60) return `${Math.floor(sec / 60)}m ${pad(Math.floor(sec % 60))}s`;
  return `${sec.toFixed(1).replace('.', ',')} s`;
}
function shotAt(frame) {
  let found = S.shots[0] || { name: '—', start: 0, length: S.frames || 1 };
  for (const s of S.shots) if (frame >= s.start) found = s;
  return found;
}
function shotIndex(shot) { return Math.max(0, S.shots.indexOf(shot)); }

async function getJSON(url, opt) {
  const r = await fetch(url, opt);
  if (!r.ok) throw new Error((await r.text()).trim() || `HTTP ${r.status}`);
  return r.json();
}

function toast(msg, kind = 'info') {
  const el = document.createElement('div');
  el.className = `toast ${kind}`;
  const icon = kind === 'ok' ? 'check' : kind === 'err' || kind === 'warn' ? 'alert' : 'film';
  el.innerHTML = `<svg><use href="#i-${icon}"/></svg><span></span>`;
  el.querySelector('span').textContent = msg;
  toasts.append(el);
  setTimeout(() => {
    el.classList.add('out');
    setTimeout(() => el.remove(), 200);
  }, 4200);
  while (toasts.children.length > 3) toasts.firstChild.remove();
}

/* ---------- look ---------- */
function lookParams() {
  const p = new URLSearchParams();
  p.set('size', S.size.join('x'));
  if (S.look.ss) p.set('ss', String(S.look.ss));
  if (S.look.style) p.set('style', S.look.style);
  if (S.look.bloom != null && S.look.bloom > 0) {
    p.set('bloom', String(S.look.bloom));
    if (S.look.bt != null) p.set('bt', String(S.look.bt));
  }
  if (S.look.fog != null && S.look.fog > 0) p.set('fog', String(S.look.fog));
  return p;
}

function frameUrl(frame, opts = {}) {
  const p = new URLSearchParams();
  p.set('f', String(frame));
  if (opts.thumb) {
    p.set('size', '64x64');
    p.set('ss', '1');
    if (S.look.style) p.set('style', S.look.style);
  } else {
    const lp = lookParams();
    lp.forEach((v, k) => {
      if (k !== 'size') p.set(k, v);
    });
    p.set('size', S.size.join('x'));
  }
  if (opts.bust) p.set('v', String(Date.now()));
  return `/frame.png?${p.toString()}`;
}

/* ---------- state ---------- */
function applyState(st, keepLook = false) {
  S.film = st.film;
  S.fps = st.fps;
  S.frames = st.frames;
  S.duration = st.duration;
  S.shots = st.shots || [];
  S.size = st.size || S.size;
  S.renderer = st.renderer || S.renderer;
  S.render = st.render || null;
  if (!keepLook) {
    const look = st.look || {};
    S.look = {
      ss: look.ss || 1,
      style: look.style || null,
      bloom: look.bloom,
      bt: look.bt != null ? look.bt : 0.8,
      fog: look.fog,
    };
    S.lookBase = JSON.parse(JSON.stringify(S.look));
  }
  S.frame = clamp(S.frame, 0, Math.max(0, S.frames - 1));
  renderStatus();
}

function buildSizeSelect() {
  const sel = $('#in-size');
  const cur = S.size.join('x');
  const groups = [
    ['Verticale', SIZES.slice(0, 5)],
    ['Orizzontale', SIZES.slice(5, 8)],
    ['Quadrato', SIZES.slice(8)],
  ];
  sel.innerHTML = '';
  const seen = new Set();
  for (const [label, items] of groups) {
    const og = document.createElement('optgroup');
    og.label = label;
    for (const [value, text] of items) {
      const o = document.createElement('option');
      o.value = value;
      o.textContent = text;
      og.append(o);
      seen.add(value);
    }
    sel.append(og);
  }
  if (!seen.has(cur)) {
    const o = document.createElement('option');
    o.value = cur;
    o.textContent = cur.replace('x', ' × ');
    sel.prepend(o);
  }
  sel.value = cur;
}

function fillControls() {
  buildSizeSelect();
  $$('#in-ss button').forEach((b) => {
    b.setAttribute('aria-pressed', String(Number(b.dataset.ss) === (S.look.ss || 1)));
  });
  const style = S.look.style || 'none';
  $('#in-style').value = style;
  const bloom = S.look.bloom == null ? 0 : S.look.bloom;
  const bt = S.look.bt == null ? 0.8 : S.look.bt;
  const fog = S.look.fog == null ? 0 : S.look.fog;
  $('#in-bloom').value = String(bloom);
  $('#in-bt').value = String(bt);
  $('#in-fog').value = String(fog);
  $('#out-bloom').textContent = fmtNum(bloom);
  $('#out-bt').textContent = fmtNum(bt);
  $('#out-fog').textContent = fmtNum(fog);
  $('#in-name').value = S.film;
}

function renderStatus() {
  $('#crumb-film').textContent = S.film || '—';
  const shot = shotAt(S.frame);
  $('#crumb-shot').textContent = shot.name;
  $('#hud-shot').textContent = shot.name;
  $('#hud-size').textContent = S.size.join('×');
  $('#rail-frames').textContent = `${S.frames} fotogrammi`;
  $('#rail-fps').textContent = `${S.fps} fps`;
  $('#read-total').textContent = String(S.frames);
  $('#tl-duration').textContent = secs(S.duration);
  $('#hud-tc').textContent = tc(S.frame);
  $('#read-tc').textContent = tc(S.frame);
  $('#read-frame').textContent = String(S.frame + 1);
  $('#tl-shot').textContent = shot.name;
  const eng = $('#engine');
  const dot = $('#engine-dot');
  const text = $('#engine-text');
  if (S.renderer) {
    const kind = S.renderer.toLowerCase().startsWith('cpu') ? 'cpu' : 'gpu';
    dot.className = `dot ${kind}`;
    text.textContent = S.renderer.replace(/\s*\(.*\)\s*$/, '');
    eng.title = S.renderer;
  } else {
    dot.className = 'dot';
    text.textContent = 'in attesa';
  }
  const note = $('#playback-note');
  note.hidden = !S.render;
  if (S.render) {
    const d = new Date(S.render.mtime * 1000);
    note.title = `Ultimo render completo: ${d.toLocaleString('it-IT')}`;
  }
  $('#btn-play').classList.toggle('is-disabled', !S.render);
  $('#btn-play').setAttribute('aria-label', S.render ? 'Riproduci' : 'Nessun render da riprodurre');
  renderInfo();
}

function renderInfo() {
  const list = $('#info-list');
  if (!list) return;
  list.innerHTML = '';
  const rows = [
    ['Film', S.film],
    ['Durata', secs(S.duration)],
    ['Fotogrammi', String(S.frames)],
    ['FPS', String(S.fps)],
    ['Inquadrature', String(S.shots.length)],
    ['Formato', S.size.join(' × ')],
    ['Motore', S.renderer || 'in attesa'],
    ['Ultimo render', S.render ? new Date(S.render.mtime * 1000).toLocaleString('it-IT') : 'nessuno'],
  ];
  for (const [k, v] of rows) {
    const row = document.createElement('div');
    const dt = document.createElement('dt');
    dt.textContent = k;
    const dd = document.createElement('dd');
    dd.textContent = v;
    row.append(dt, dd);
    list.append(row);
  }
  const cache = $('#info-cache');
  if (cache) cache.textContent = `~/.cache/er0s-editor/${S.film}/<chiave>`;
}

/* ---------- shots, films, timeline ---------- */
function buildShots() {
  const ol = $('#shots');
  ol.innerHTML = '';
  $('#shot-count').textContent = String(S.shots.length);
  S.shots.forEach((s, i) => {
    const li = document.createElement('li');
    const btn = document.createElement('button');
    btn.className = 'shot-btn';
    btn.type = 'button';
    btn.dataset.start = String(s.start);
    btn.setAttribute('aria-current', String(s === shotAt(S.frame)));
    const thumb = document.createElement('span');
    thumb.className = 'shot-thumb';
    const img = document.createElement('img');
    img.alt = '';
    img.loading = 'lazy';
    img.src = frameUrl(s.start, { thumb: true });
    img.addEventListener('load', () => img.classList.add('ready'), { once: true });
    thumb.append(img);
    const body = document.createElement('span');
    body.className = 'shot-body';
    const name = document.createElement('span');
    name.className = 'shot-name';
    name.textContent = s.name;
    const meta = document.createElement('span');
    meta.className = 'shot-meta mono';
    meta.textContent = `${clock(s.start / S.fps)} · ${secs(s.length / S.fps)}`;
    body.append(name, meta);
    btn.append(thumb, body);
    btn.addEventListener('click', () => seek(s.start));
    li.append(btn);
    ol.append(li);
  });
}

function buildFilms() {
  const ul = $('#films');
  ul.innerHTML = '';
  for (const f of S.films) {
    const li = document.createElement('li');
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'film-btn';
    btn.setAttribute('aria-current', String(f.name === S.film));
    btn.innerHTML = '<span class="dot"></span><span class="name"></span><span class="len mono"></span>';
    btn.querySelector('.name').textContent = f.name;
    btn.querySelector('.len').textContent = clock(f.duration);
    btn.addEventListener('click', () => switchFilm(f.name));
    li.append(btn);
    ul.append(li);
  }
}

function rulerStep(width) {
  const pxPerSec = width / Math.max(0.1, S.duration);
  const options = [1, 2, 5, 10, 15, 30, 60, 120, 300];
  return options.find((s) => s * pxPerSec >= 64) || 600;
}

function buildTimeline() {
  const body = $('#tl-body');
  const width = body.clientWidth || 600;
  const ruler = $('#tl-ruler');
  const track = $('#tl-track');
  ruler.innerHTML = '';
  track.innerHTML = '';
  const step = rulerStep(width);
  for (let t = 0; t <= S.duration + 0.001; t += step) {
    const tick = document.createElement('div');
    tick.className = 'tick';
    tick.style.left = `${(t / S.duration) * 100}%`;
    const label = document.createElement('span');
    label.textContent = clock(t);
    tick.append(label);
    ruler.append(tick);
  }
  S.shots.forEach((s, i) => {
    const block = document.createElement('div');
    block.className = 'tl-shot';
    block.dataset.i = String(i);
    block.style.left = `${(s.start / S.frames) * 100}%`;
    block.style.width = `${(s.length / S.frames) * 100}%`;
    const n = document.createElement('span');
    n.className = 'n';
    n.textContent = s.name;
    const t = document.createElement('span');
    t.className = 't';
    t.textContent = `${clock(s.start / S.fps)} · ${secs(s.length / S.fps)}`;
    block.append(n, t);
    track.append(block);
  });
  syncTimeline();
}

function syncTimeline() {
  const left = (S.frame / Math.max(1, S.frames)) * 100;
  $('#tl-playhead').style.left = `${left}%`;
  const active = shotAt(S.frame);
  $$('#shots .shot-btn').forEach((b) => {
    b.setAttribute('aria-current', String(Number(b.dataset.start) === active.start));
  });
  $$('#tl-track .tl-shot').forEach((b) => {
    b.classList.toggle('is-active', S.shots[Number(b.dataset.i)] === active);
  });
}

/* ---------- stills ---------- */
function showOverlay(text) {
  $('#overlay-text').textContent = text;
  $('#screen-overlay').hidden = false;
  $('#screen-error').hidden = true;
}
function hideOverlays() {
  $('#screen-overlay').hidden = true;
  $('#screen-error').hidden = true;
}
function showError(msg) {
  $('#screen-overlay').hidden = true;
  $('#error-text').textContent = msg || 'Il render del fotogramma non è riuscito.';
  $('#screen-error').hidden = false;
}

function loadFrame(frame, opts = {}) {
  const f = clamp(Math.round(frame), 0, Math.max(0, S.frames - 1));
  S.frame = f;
  S.want = f;
  const shot = shotAt(f);
  $('#crumb-shot').textContent = shot.name;
  $('#hud-shot').textContent = shot.name;
  $('#hud-tc').textContent = tc(f);
  $('#read-tc').textContent = tc(f);
  $('#read-frame').textContent = String(f + 1);
  $('#tl-shot').textContent = shot.name;
  syncTimeline();
  if (opts.fromVideo) return;
  if (S.playing) pause();
  showOverlay('Preparo il fotogramma');
  const slot = S.front === 'a' ? 'b' : 'a';
  const img = slot === 'a' ? $('#frame-a') : $('#frame-b');
  img.dataset.want = String(f);
  img.dataset.at = String(performance.now());
  img.src = frameUrl(f, opts);
}

function wireFrames() {
  for (const id of ['frame-a', 'frame-b']) {
    const img = document.getElementById(id);
    img.addEventListener('load', () => {
      if (img.dataset.want !== String(S.frame)) return;
      const ms = performance.now() - Number(img.dataset.at || performance.now());
      S.front = img.dataset.slot;
      $('#frame-a').classList.toggle('front', S.front === 'a');
      $('#frame-b').classList.toggle('front', S.front === 'b');
      $('#clip').hidden = true;
      hideOverlays();
      const secsTaken = ms / 1000;
      $('#look-note').textContent = S.renderer
        ? `Fotogramma in ${secsTaken.toFixed(2).replace('.', ',')} s · ${S.renderer.replace(/\s*\(.*\)\s*$/, '')}`
        : `Fotogramma in ${secsTaken.toFixed(2).replace('.', ',')} s`;
      refreshStatus();
    });
    img.addEventListener('error', () => {
      if (img.dataset.want !== String(S.frame)) return;
      showError('Il render del fotogramma non è riuscito. Controlla il film e riprova.');
    });
  }
}

async function refreshStatus() {
  try {
    const st = await getJSON('/api/status');
    if (st.renderer && st.renderer !== S.renderer) {
      S.renderer = st.renderer;
      renderStatus();
    }
  } catch (_) { /* the console still works without the status line */ }
}

/* ---------- playback ---------- */
function setPlayUI() {
  const playing = S.playing;
  $('#btn-play .ic-play').hidden = playing;
  $('#btn-play .ic-pause').hidden = !playing;
  $('#btn-play').setAttribute('aria-label', playing ? 'Ferma' : 'Riproduci');
}

function togglePlay() {
  if (!S.render) {
    toast('Nessun render completo del film. Lancia un render per riprodurlo.', 'warn');
    return;
  }
  const v = $('#clip');
  if (!v.paused) { v.pause(); return; }
  if (!v.src) v.src = `/api/film.mp4?name=${encodeURIComponent(S.film)}&v=${S.render.mtime}`;
  v.hidden = false;
  const start = Math.min(S.frame / S.fps, Math.max(0, S.duration - 0.04));
  const playNow = () => {
    try { v.currentTime = start; } catch (_) {}
    v.play().catch((e) => {
      toast(`La riproduzione non parte: ${e.message}`, 'err');
      v.hidden = true;
      $('#frame-a').classList.toggle('front', S.front === 'a');
      $('#frame-b').classList.toggle('front', S.front === 'b');
    });
  };
  if (v.readyState >= 1) playNow();
  else v.addEventListener('loadedmetadata', playNow, { once: true });
}

function pause() {
  const v = $('#clip');
  if (!v.paused) v.pause();
  S.playing = false;
  setPlayUI();
}

function wireVideo() {
  const v = $('#clip');
  v.addEventListener('play', () => {
    S.playing = true;
    setPlayUI();
    hideOverlays();
  });
  v.addEventListener('pause', () => {
    if (!S.playing) return;
    S.playing = false;
    setPlayUI();
    loadFrame(S.frame);
  });
  v.addEventListener('timeupdate', () => {
    if (!S.playing) return;
    const f = clamp(Math.round(v.currentTime * S.fps), 0, S.frames - 1);
    if (f !== S.frame) loadFrame(f, { fromVideo: true });
  });
  v.addEventListener('ended', () => {
    S.playing = false;
    setPlayUI();
    loadFrame(S.frame);
  });
  v.addEventListener('error', () => {
    if (!v.hidden) toast('Il render completo non si legge: riprova.', 'err');
  });
}

function seek(frame) {
  const f = clamp(Math.round(frame), 0, Math.max(0, S.frames - 1));
  const v = $('#clip');
  if (S.playing) {
    try { v.currentTime = f / S.fps; } catch (_) {}
    S.frame = f;
    syncTimeline();
    return;
  }
  loadFrame(f);
}

/* ---------- look controls ---------- */
function setLook(patch, opts = {}) {
  Object.assign(S.look, patch);
  fillControls();
  loadFrame(S.frame, opts);
}

function bindLook() {
  $('#in-size').addEventListener('change', (e) => {
    S.size = e.target.value.split('x').map(Number);
    fitScreen();
    loadFrame(S.frame, { force: true });
  });
  $$('#in-ss button').forEach((b) => b.addEventListener('click', () => {
    S.look.ss = Number(b.dataset.ss);
    fillControls();
    loadFrame(S.frame);
  }));
  $('#in-style').addEventListener('change', (e) => {
    S.look.style = e.target.value === 'none' ? null : e.target.value;
    loadFrame(S.frame);
    buildShots();
  });
  let timer = 0;
  const slider = (id, key, out) => {
    const el = $(id);
    el.addEventListener('input', () => {
      $(out).textContent = fmtNum(el.value);
      clearTimeout(timer);
      timer = setTimeout(() => {
        S.look[key] = Number(el.value);
        loadFrame(S.frame);
      }, 240);
    });
    el.addEventListener('change', () => {
      clearTimeout(timer);
      S.look[key] = Number(el.value);
      loadFrame(S.frame);
    });
  };
  slider('#in-bloom', 'bloom', '#out-bloom');
  slider('#in-bt', 'bt', '#out-bt');
  slider('#in-fog', 'fog', '#out-fog');

  $('#btn-look-reset').addEventListener('click', () => {
    S.look = JSON.parse(JSON.stringify(S.lookBase));
    S.look.bloom = S.look.bloom == null ? 0 : S.look.bloom;
    S.look.bt = S.look.bt == null ? 0.8 : S.look.bt;
    S.look.fog = S.look.fog == null ? 0 : S.look.fog;
    fillControls();
    loadFrame(S.frame, { force: true });
    toast('Aspetto riportato ai valori di partenza.', 'ok');
  });
  $('#btn-reload').addEventListener('click', () => loadFrame(S.frame, { bust: true }));
  $('#btn-retry').addEventListener('click', () => loadFrame(S.frame, { bust: true }));
}

/* ---------- render ---------- */
function statusLabel(s) {
  return s === 'in corso' ? 'In corso' : s === 'fatto' ? 'Fatto' : s === 'fallito' ? 'Fallito' : s === 'annullato' ? 'Annullato' : s;
}

function paintJob(job) {
  S.job = job;
  const card = $('#job-card');
  const mini = $('#job-mini');
  if (!job) {
    card.hidden = true;
    mini.hidden = true;
    return;
  }
  card.hidden = false;
  mini.hidden = false;
  const pct = Math.round((job.progress || 0) * 100);
  const label = statusLabel(job.status);
  $('#job-status').textContent = label;
  $('#job-elapsed').textContent = secs(job.elapsed || 0);
  $('#job-bar').style.width = `${pct}%`;
  $('#job-out').textContent = job.out || '';
  $('#job-log').hidden = job.status !== 'fallito';
  if (job.status === 'fallito') $('#job-log').textContent = job.log || 'Nessun dettaglio dal motore.';
  const dot = $('#job-dot');
  dot.className = 'dot ' + (job.status === 'in corso' ? 'busy' : job.status === 'fatto' ? 'ok' : job.status === 'fallito' ? 'err' : '');
  const running = job.status === 'in corso';
  $('#btn-cancel').hidden = !running;
  $('#btn-render-job').disabled = running;
  $('#btn-render-shot').disabled = running;
  $('#btn-render-top').disabled = running;
  $('#job-mini-dot').className = dot.className;
  $('#job-mini-status').textContent = label;
  $('#job-mini-pct').textContent = `${pct}%`;
  $('#job-mini-bar').style.width = `${pct}%`;
  const key = `${job.id}:${job.status}`;
  if (key !== S.lastJob && (job.status === 'fatto' || job.status === 'fallito' || job.status === 'annullato')) {
    S.lastJob = key;
    if (job.status === 'fatto') {
      toast('Render fatto. Il film è in renders/.', 'ok');
      reloadState();
    } else if (job.status === 'fallito') {
      toast('Render fallito: il motivo è nel pannello Render.', 'err');
    } else {
      toast('Render annullato.', 'warn');
    }
  }
}

async function pollJob() {
  try {
    const st = await getJSON('/api/render');
    paintJob(st.job);
    if (st.job && st.job.status === 'in corso') startPolling();
    else stopPolling();
  } catch (_) { stopPolling(); }
}

function startPolling() {
  if (S.pollTimer) return;
  S.pollTimer = setInterval(pollJob, 900);
}
function stopPolling() {
  clearInterval(S.pollTimer);
  S.pollTimer = 0;
}

async function startRender(range = 'shot') {
  if (S.job && S.job.status === 'in corso') {
    toast('Un render è già in corso.', 'warn');
    switchTab('render');
    return;
  }
  switchTab('render');
  const shot = shotAt(S.frame);
  const start = range === 'film' ? 0 : shot.start;
  const frames = range === 'film' ? S.frames : shot.length;
  const q = lookParams();
  q.set('start', String(start));
  q.set('frames', String(frames));
  q.set('name', ($('#in-name').value || S.film).trim());
  try {
    const st = await getJSON(`/api/render?${q.toString()}`, { method: 'POST' });
    paintJob(st.job);
    startPolling();
    toast(`Render avviato: ${frames} fotogrammi a ${S.size.join('×')}.`, 'ok');
  } catch (e) {
    toast(`Render non avviato: ${e.message}`, 'err');
  }
}

async function cancelRender() {
  try {
    await getJSON('/api/render/cancel', { method: 'POST' });
    pollJob();
  } catch (e) {
    toast(`Annullamento non riuscito: ${e.message}`, 'err');
  }
}

async function reveal() {
  try {
    await getJSON('/api/reveal', { method: 'POST' });
    toast('Cartella renders/ aperta.', 'ok');
  } catch (e) {
    toast(`Cartella non aperta: ${e.message}`, 'err');
  }
}

function refreshRenderNote() {
  const note = $('#playback-note');
  note.hidden = !S.render;
  if (S.render) {
    const d = new Date(S.render.mtime * 1000);
    note.title = `Ultimo render completo: ${d.toLocaleString('it-IT')}`;
  }
}

async function reloadState() {
  try {
    const st = await getJSON('/api/state');
    applyState(st, true);
    fillControls();
    buildFilms();
    refreshRenderNote();
    const v = $('#clip');
    if (S.render) v.removeAttribute('src');
  } catch (_) {}
}

/* ---------- film switch ---------- */
async function switchFilm(name) {
  if (!name || name === S.film) return;
  pause();
  try {
    const st = await getJSON(`/api/film?name=${encodeURIComponent(name)}`, { method: 'POST' });
    S.frame = 0;
    applyState(st);
    fillControls();
    buildShots();
    buildFilms();
    buildTimeline();
    fitScreen();
    loadFrame(0, { force: true });
    $('#clip').removeAttribute('src');
    $('#clip').hidden = true;
    toast(`Film: ${name}`, 'ok');
  } catch (e) {
    toast(`Film non cambiato: ${e.message}`, 'err');
  }
}

async function loadFilms() {
  try {
    S.films = await getJSON('/api/films');
    buildFilms();
  } catch (_) {}
}

/* ---------- timeline input ---------- */
function frameFromX(x) {
  const r = $('#tl-body').getBoundingClientRect();
  const t = clamp((x - r.left) / Math.max(1, r.width), 0, 1);
  return Math.round(t * S.frames);
}

function bindTimeline() {
  const body = $('#tl-body');
  let down = false;
  let raf = 0;
  body.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    down = true;
    body.setPointerCapture(e.pointerId);
    seek(frameFromX(e.clientX));
  });
  body.addEventListener('pointermove', (e) => {
    if (down) {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => seek(frameFromX(e.clientX)));
      return;
    }
    hoverFrame(e);
  });
  body.addEventListener('pointerup', (e) => {
    down = false;
    try { body.releasePointerCapture(e.pointerId); } catch (_) {}
  });
  body.addEventListener('pointerleave', () => {
    down = false;
    $('#tl-hover').hidden = true;
  });
  window.addEventListener('resize', () => buildTimeline());
}

const hoverCache = new Map();
function hoverFrame(e) {
  const f = frameFromX(e.clientX);
  const body = $('#tl-body');
  const r = body.getBoundingClientRect();
  const box = $('#tl-hover');
  const img = $('#tl-hover-img');
  const left = clamp(e.clientX - r.left - 42, 0, r.width - 84);
  box.style.left = `${left}px`;
  box.style.top = '-142px';
  $('#tl-hover-tc').textContent = tc(clamp(f, 0, S.frames - 1));
  box.hidden = false;
  const key = `${S.film}|${S.look.style || 'none'}|${f}`;
  if (hoverCache.has(key)) {
    img.src = hoverCache.get(key);
    return;
  }
  clearTimeout(hoverFrame.timer);
  hoverFrame.timer = setTimeout(() => {
    const url = frameUrl(clamp(f, 0, S.frames - 1), { thumb: true });
    const probe = new Image();
    probe.onload = () => {
      hoverCache.set(key, url);
      if (hoverCache.size > 48) hoverCache.delete(hoverCache.keys().next().value);
      img.src = url;
    };
    probe.src = url;
  }, 80);
}

/* ---------- fit ---------- */
function fitScreen() {
  const area = $('#screen-area');
  const screen = $('#screen');
  const pad = 32;
  const w = Math.max(80, area.clientWidth - pad);
  const h = Math.max(80, area.clientHeight - pad);
  const ar = (S.size[0] || 9) / (S.size[1] || 16);
  let sw = w;
  let sh = sw / ar;
  if (sh > h) { sh = h; sw = sh * ar; }
  screen.style.width = `${Math.round(sw)}px`;
  screen.style.height = `${Math.round(sh)}px`;
}

/* ---------- tabs ---------- */
function switchTab(name) {
  $$('.tabs button[role="tab"]').forEach((b) => {
    const on = b.dataset.tab === name;
    b.setAttribute('aria-selected', String(on));
  });
  $$('.tab-panel').forEach((p) => { p.hidden = p.id !== `panel-${name}`; });
  if (window.matchMedia('(max-width: 1280px)').matches) app.classList.add('show-inspector');
}

/* ---------- command palette ---------- */
let paletteItems = [];
let paletteIndex = 0;
let paletteOpen = false;

function paletteActions() {
  const acts = [];
  S.shots.forEach((s, i) => acts.push({
    group: 'Vai a', label: s.name, hint: clock(s.start / S.fps), icon: 'film',
    run: () => seek(s.start),
  }));
  acts.push(
    { group: 'Trasporto', label: S.playing ? 'Ferma' : 'Riproduci l’ultimo render', hint: 'Spazio', icon: 'play', run: togglePlay },
    { group: 'Trasporto', label: 'Inizio del film', hint: 'Home', icon: 'step-back', run: () => seek(0) },
    { group: 'Trasporto', label: 'Fine del film', hint: 'End', icon: 'step-fwd', run: () => seek(S.frames - 1) },
    { group: 'Render', label: 'Render dell’inquadratura', hint: 'R', icon: 'render', run: () => startRender('shot') },
    { group: 'Render', label: 'Render del film intero', hint: 'Shift R', icon: 'render', run: () => startRender('film') },
    { group: 'Render', label: 'Apri la cartella renders/', icon: 'folder', run: reveal },
    { group: 'Pannello', label: 'Immagine', icon: 'panel', run: () => switchTab('image') },
    { group: 'Pannello', label: 'Render', icon: 'panel', run: () => switchTab('render') },
    { group: 'Pannello', label: 'Info e scorciatoie', icon: 'keyboard', run: () => switchTab('info') },
    { group: 'Pannello', label: 'Schermo intero', hint: 'F', icon: 'full', run: fullscreenScreen },
    { group: 'Pannello', label: 'Ricarica il fotogramma', icon: 'refresh', run: () => loadFrame(S.frame, { bust: true }) },
  );
  for (const [id, label] of Object.entries(STYLE_LABELS)) {
    acts.push({ group: 'Stile', label, icon: 'film', run: () => { $('#in-style').value = id; $('#in-style').dispatchEvent(new Event('change')); } });
  }
  for (const [size, label] of SIZES) {
    acts.push({ group: 'Dimensioni', label, icon: 'full', run: () => { $('#in-size').value = size; $('#in-size').dispatchEvent(new Event('change')); } });
  }
  return acts;
}

function buildPalette(query = '') {
  const q = query.trim().toLowerCase();
  const all = paletteActions();
  paletteItems = q ? all.filter((a) => `${a.group} ${a.label}`.toLowerCase().includes(q)) : all;
  paletteIndex = clamp(paletteIndex, 0, Math.max(0, paletteItems.length - 1));
  const list = $('#palette-list');
  list.innerHTML = '';
  if (!paletteItems.length) {
    const li = document.createElement('li');
    li.className = 'empty';
    li.textContent = 'Nessun comando con questo nome.';
    list.append(li);
    return;
  }
  let group = '';
  paletteItems.forEach((a, i) => {
    if (a.group !== group) {
      group = a.group;
      const h = document.createElement('li');
      h.className = 'group';
      h.textContent = group;
      h.setAttribute('role', 'presentation');
      list.append(h);
    }
    const li = document.createElement('li');
    li.setAttribute('role', 'option');
    li.setAttribute('aria-selected', String(i === paletteIndex));
    li.dataset.i = String(i);
    li.innerHTML = `<svg><use href="#i-${a.icon}"/></svg><span></span>${a.hint ? `<span class="hint"></span>` : ''}`;
    li.querySelector('span').textContent = a.label;
    if (a.hint) li.querySelector('.hint').textContent = a.hint;
    li.addEventListener('click', () => runPalette(i));
    li.addEventListener('pointermove', () => setPaletteIndex(i));
    list.append(li);
  });
  const active = list.querySelector('li[aria-selected="true"]');
  if (active) active.scrollIntoView({ block: 'nearest' });
}

function setPaletteIndex(i) {
  paletteIndex = clamp(i, 0, Math.max(0, paletteItems.length - 1));
  $$('#palette-list li[role="option"]').forEach((li) => {
    li.setAttribute('aria-selected', String(Number(li.dataset.i) === paletteIndex));
  });
  const active = $('#palette-list li[aria-selected="true"]');
  if (active) active.scrollIntoView({ block: 'nearest' });
}

function openPalette() {
  paletteOpen = true;
  paletteIndex = 0;
  $('#palette').hidden = false;
  const input = $('#palette-q');
  input.value = '';
  buildPalette('');
  input.focus();
}

function closePalette() {
  paletteOpen = false;
  $('#palette').hidden = true;
}

function runPalette(i) {
  const a = paletteItems[i];
  if (!a) return;
  closePalette();
  a.run();
}

/* ---------- fullscreen ---------- */
function fullscreenScreen() {
  const el = $('#screen');
  if (document.fullscreenElement) document.exitFullscreen();
  else el.requestFullscreen?.().catch(() => toast('Schermo intero non disponibile in questa finestra.', 'warn'));
}

/* ---------- keyboard ---------- */
function typing(e) {
  return e.target.closest('input, select, textarea, [contenteditable="true"]');
}

function bindKeys() {
  document.addEventListener('keydown', (e) => {
    if (paletteOpen) {
      const list = paletteItems.length;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); closePalette(); }
      else if (e.key === 'Escape') { e.preventDefault(); closePalette(); }
      else if (e.key === 'ArrowDown') { e.preventDefault(); setPaletteIndex(paletteIndex + 1); }
      else if (e.key === 'ArrowUp') { e.preventDefault(); setPaletteIndex(paletteIndex - 1); }
      else if (e.key === 'Home') { e.preventDefault(); setPaletteIndex(0); }
      else if (e.key === 'End') { e.preventDefault(); setPaletteIndex(list - 1); }
      else if (e.key === 'Enter') { e.preventDefault(); runPalette(paletteIndex); }
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      openPalette();
      return;
    }
    if (typing(e)) {
      if (e.key === 'Escape') e.target.blur();
      return;
    }
    if (e.key === '/') { e.preventDefault(); openPalette(); return; }
    if (e.key === ' ') { e.preventDefault(); togglePlay(); return; }
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      const d = (e.shiftKey ? 10 : 1) * (e.key === 'ArrowRight' ? 1 : -1);
      seek(S.frame + d);
      return;
    }
    if (e.key === 'Home') { e.preventDefault(); seek(0); return; }
    if (e.key === 'End') { e.preventDefault(); seek(S.frames - 1); return; }
    if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      const i = shotIndex(shotAt(S.frame)) + (e.key === ']' ? 1 : -1);
      const s = S.shots[clamp(i, 0, S.shots.length - 1)];
      if (s) seek(s.start);
      return;
    }
    if (e.key.toLowerCase() === 'r') {
      e.preventDefault();
      startRender(e.shiftKey ? 'film' : 'shot');
      return;
    }
    if (e.key.toLowerCase() === 'f') { e.preventDefault(); fullscreenScreen(); return; }
    if (e.key.toLowerCase() === 'i') { e.preventDefault(); app.classList.toggle('show-inspector'); return; }
    if (/^[1-9]$/.test(e.key)) {
      const s = S.shots[Number(e.key) - 1];
      if (s) seek(s.start);
    }
  });
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !paletteOpen) {
      app.classList.remove('show-inspector', 'show-rail');
    }
  });
}

/* ---------- wiring ---------- */
function bind() {
  wireFrames();
  wireVideo();
  bindLook();
  bindTimeline();
  bindKeys();

  $('#btn-play').addEventListener('click', togglePlay);
  $('#btn-step-back').addEventListener('click', () => seek(S.frame - 1));
  $('#btn-step-fwd').addEventListener('click', () => seek(S.frame + 1));
  $('#btn-prev-shot').addEventListener('click', () => {
    const s = S.shots[clamp(shotIndex(shotAt(S.frame)) - 1, 0, S.shots.length - 1)];
    if (s) seek(s.start);
  });
  $('#btn-next-shot').addEventListener('click', () => {
    const cur = shotAt(S.frame);
    const atStart = S.frame <= cur.start + 1;
    const i = clamp(shotIndex(cur) + (atStart ? 0 : 1), 0, S.shots.length - 1);
    if (S.shots[i]) seek(S.shots[i].start);
  });
  $('#btn-full').addEventListener('click', fullscreenScreen);
  $('#btn-render-shot').addEventListener('click', () => startRender('shot'));
  $('#btn-render-top').addEventListener('click', () => startRender('shot'));
  $('#btn-render-job').addEventListener('click', () => {
    const range = $('#in-range button[aria-pressed="true"]')?.dataset.range || 'shot';
    startRender(range);
  });
  $('#btn-cancel').addEventListener('click', cancelRender);
  $('#btn-reveal').addEventListener('click', reveal);
  $('#job-mini').addEventListener('click', () => switchTab('render'));

  $$('.tabs button[role="tab"]').forEach((b) => b.addEventListener('click', () => switchTab(b.dataset.tab)));
  $$('#in-range button').forEach((b) => b.addEventListener('click', () => {
    $$('#in-range button').forEach((x) => x.setAttribute('aria-pressed', String(x === b)));
  }));
  $('#btn-inspector').addEventListener('click', () => app.classList.toggle('show-inspector'));
  $('#btn-inspector-close').addEventListener('click', () => app.classList.remove('show-inspector'));
  $('#btn-rail').addEventListener('click', () => app.classList.toggle('show-rail'));
  $('#btn-films-refresh').addEventListener('click', async () => {
    await loadFilms();
    toast('Elenco film aggiornato.', 'ok');
  });

  $('#open-palette').addEventListener('click', openPalette);
  $('#palette-q').addEventListener('input', (e) => { paletteIndex = 0; buildPalette(e.target.value); });
  $$('#palette [data-close]').forEach((el) => el.addEventListener('click', closePalette));

  window.addEventListener('resize', () => { fitScreen(); });
  new ResizeObserver(() => fitScreen()).observe($('#screen-area'));
}

/* ---------- boot ---------- */
async function boot() {
  bind();
  fillControlsStatic();
  try {
    const st = await getJSON('/api/state');
    applyState(st);
    fillControls();
    buildShots();
    buildFilms();
    buildTimeline();
    fitScreen();
    loadFrame(0, { force: true });
    S.ready = true;
    app.dataset.ready = 'true';
    await loadFilms();
    await pollJob();
    refreshStatus();
  } catch (e) {
    showError(`La console non ha letto lo stato del motore: ${e.message}`);
    toast('La console non è partita. Controlla che il server sia acceso.', 'err');
  }
}

function fillControlsStatic() {
  const sel = $('#in-style');
  for (const [id, label] of Object.entries(STYLE_LABELS)) {
    const o = document.createElement('option');
    o.value = id;
    o.textContent = label;
    sel.append(o);
  }
  buildSizeSelect();
}

boot();
