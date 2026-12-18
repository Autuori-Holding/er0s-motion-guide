---
modello: auto
tipo: file
file:
  - assets/editor.html
---
GOAL: Create assets/editor.html: the page of the local preview editor, served by `src/editor.rs`.

It talks to two endpoints on the same origin:
- `GET /shots.json` returns `{"film":"name","fps":30,"frames":2306,"duration":76.86,"shots":[{"name":"Cloud","start":0,"length":240}]}` where `start` and `length` are frames.
- `GET /frame.png?t=<seconds>` returns a PNG of that moment (the server renders it; it can take a second).

1. Create `assets/editor.html` with exactly this code:

```html
<!doctype html>
<html lang="it">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>er0s motion guide · editor</title>
<style>
  :root {
    --bg: #0a0c11;
    --panel: #11151d;
    --line: #1f2733;
    --ink: #e7ecf5;
    --dim: #7c8798;
    --accent: #7fb2ff;
    --warm: #ffb27f;
  }
  * { box-sizing: border-box; }
  html, body { height: 100%; margin: 0; }
  body {
    background: var(--bg);
    color: var(--ink);
    font: 13px/1.45 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    display: grid;
    grid-template-rows: auto 1fr auto;
    height: 100vh;
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 14px;
    padding: 12px 18px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
  }
  header h1 { font-size: 13px; font-weight: 600; margin: 0; letter-spacing: .02em; }
  header .film { color: var(--accent); }
  header .time { margin-left: auto; color: var(--dim); font-variant-numeric: tabular-nums; }
  header .time b { color: var(--ink); font-weight: 600; }
  main { display: grid; grid-template-columns: 1fr 240px; min-height: 0; }
  .stage {
    position: relative;
    display: grid;
    place-items: center;
    min-height: 0;
    padding: 14px;
    background:
      radial-gradient(1200px 600px at 50% 0%, #10151f 0%, #0a0c11 60%);
  }
  .stage img {
    max-width: 100%;
    max-height: 100%;
    height: auto;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: #000;
    box-shadow: 0 18px 60px rgba(0, 0, 0, .55);
    image-rendering: auto;
  }
  .stage.busy img { opacity: .55; }
  .badge {
    position: absolute;
    top: 22px;
    left: 22px;
    padding: 3px 8px;
    border: 1px solid var(--line);
    border-radius: 999px;
    color: var(--dim);
    background: rgba(10, 12, 17, .72);
    font-size: 11px;
    letter-spacing: .04em;
    text-transform: uppercase;
    opacity: 0;
    transition: opacity .18s ease;
  }
  .stage.busy .badge { opacity: 1; }
  aside {
    border-left: 1px solid var(--line);
    background: var(--panel);
    padding: 12px;
    overflow: auto;
  }
  aside h2 {
    margin: 4px 4px 10px;
    font-size: 11px;
    font-weight: 600;
    color: var(--dim);
    letter-spacing: .12em;
    text-transform: uppercase;
  }
  .shot {
    display: block;
    width: 100%;
    text-align: left;
    padding: 7px 9px;
    margin-bottom: 4px;
    border: 1px solid transparent;
    border-radius: 4px;
    background: transparent;
    color: var(--ink);
    font: inherit;
    cursor: pointer;
  }
  .shot small { display: block; color: var(--dim); font-size: 11px; }
  .shot:hover { background: #161c26; }
  .shot.on { border-color: var(--accent); background: #131b28; }
  footer {
    border-top: 1px solid var(--line);
    background: var(--panel);
    padding: 10px 18px 14px;
    display: grid;
    gap: 8px;
  }
  .row { display: flex; align-items: center; gap: 10px; }
  button.ctl {
    min-width: 34px;
    height: 30px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: #151b25;
    color: var(--ink);
    font: inherit;
    cursor: pointer;
  }
  button.ctl:hover { border-color: #34435a; }
  button.ctl:active { background: #1b2331; }
  input[type="range"] {
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    height: 26px;
    background: transparent;
    cursor: pointer;
  }
  input[type="range"]::-webkit-slider-runnable-track {
    height: 3px;
    background: #2a3547;
    border-radius: 2px;
  }
  input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 13px;
    height: 13px;
    margin-top: -5px;
    border-radius: 50%;
    background: var(--accent);
    border: 2px solid #0a0c11;
  }
  input[type="range"]::-moz-range-track { height: 3px; background: #2a3547; border-radius: 2px; }
  input[type="range"]::-moz-range-thumb {
    width: 11px; height: 11px; border-radius: 50%;
    background: var(--accent); border: 2px solid #0a0c11;
  }
  .hint { color: var(--dim); font-size: 11px; }
  .hint kbd {
    border: 1px solid var(--line);
    border-bottom-width: 2px;
    border-radius: 3px;
    padding: 0 4px;
    color: var(--ink);
    font: inherit;
    font-size: 10px;
  }
  .error { color: var(--warm); }
</style>
</head>
<body>
<header>
  <h1>er0s motion guide <span class="film" id="film">film</span></h1>
  <span class="time"><b id="tc">00:00.00</b> · frame <b id="frame">0</b> / <span id="last">0</span></span>
</header>
<main>
  <div class="stage" id="stage">
    <span class="badge">disegno</span>
    <img id="still" alt="anteprima del fotogramma" src="">
  </div>
  <aside>
    <h2>Inquadrature</h2>
    <div id="shots"></div>
  </aside>
</main>
<footer>
  <div class="row">
    <button class="ctl" id="first" title="Inizio">|&lt;</button>
    <button class="ctl" id="back" title="Un secondo indietro">&minus;1s</button>
    <button class="ctl" id="play" title="Riproduci">&#9654;</button>
    <button class="ctl" id="fwd" title="Un secondo avanti">+1s</button>
    <button class="ctl" id="end" title="Fine">&gt;|</button>
    <span class="hint"><kbd>&larr;</kbd> <kbd>&rarr;</kbd> fotogramma · <kbd>spazio</kbd> play · <kbd>shift</kbd> un secondo</span>
  </div>
  <input type="range" id="scrub" min="0" max="0" value="0" step="1">
</footer>
<script>
(() => {
  const stage = document.getElementById("stage");
  const still = document.getElementById("still");
  const scrub = document.getElementById("scrub");
  const film = document.getElementById("film");
  const tc = document.getElementById("tc");
  const frameLabel = document.getElementById("frame");
  const last = document.getElementById("last");
  const shotsBox = document.getElementById("shots");
  const playBtn = document.getElementById("play");

  let fps = 30;
  let frames = 1;
  let current = 0;
  let playing = false;
  let timer = 0;
  let pending = 0;
  let cache = new Map();

  const clamp = (n, a, b) => Math.max(a, Math.min(b, n));
  const seconds = (f) => f / fps;

  function timecode(f) {
    const s = seconds(f);
    const m = Math.floor(s / 60);
    const rest = s - m * 60;
    return String(m).padStart(2, "0") + ":" + rest.toFixed(2).padStart(5, "0");
  }

  function show(f, immediate) {
    current = clamp(Math.round(f), 0, frames - 1);
    scrub.value = String(current);
    frameLabel.textContent = String(current);
    tc.textContent = timecode(current);
    clearTimeout(pending);
    const key = current;
    if (cache.has(key)) {
      still.src = cache.get(key);
      stage.classList.remove("busy");
      markShot();
      return;
    }
    stage.classList.add("busy");
    pending = setTimeout(() => {
      const src = "/frame.png?t=" + seconds(key).toFixed(3) + "&f=" + key;
      cache.set(key, src);
      still.src = src;
      markShot();
    }, immediate ? 0 : 140);
  }

  function markShot() {
    const t = seconds(current);
    document.querySelectorAll(".shot").forEach((el) => {
      const a = Number(el.dataset.start);
      const b = a + Number(el.dataset.length);
      el.classList.toggle("on", t >= a && t < b);
    });
  }

  still.addEventListener("load", () => stage.classList.remove("busy"));
  still.addEventListener("error", () => {
    stage.classList.remove("busy");
    tc.classList.add("error");
  });

  function play() {
    if (playing) return stop();
    playing = true;
    playBtn.innerHTML = "&#10074;&#10074;";
    const started = performance.now();
    const from = current;
    timer = setInterval(() => {
      const f = from + ((performance.now() - started) / 1000) * fps;
      if (f >= frames - 1) {
        show(frames - 1);
        stop();
      } else {
        show(f);
      }
    }, Math.max(16, 1000 / fps));
  }

  function stop() {
    playing = false;
    clearInterval(timer);
    playBtn.innerHTML = "&#9654;";
  }

  function step(d) {
    stop();
    show(current + d, true);
  }

  document.getElementById("play").onclick = play;
  document.getElementById("back").onclick = () => step(-fps);
  document.getElementById("fwd").onclick = () => step(fps);
  document.getElementById("first").onclick = () => { stop(); show(0, true); };
  document.getElementById("end").onclick = () => { stop(); show(frames - 1, true); };
  scrub.oninput = () => { stop(); show(Number(scrub.value)); };

  addEventListener("keydown", (e) => {
    if (e.target === scrub) return;
    const d = e.shiftKey ? fps : 1;
    if (e.key === "ArrowLeft") { e.preventDefault(); step(-d); }
    else if (e.key === "ArrowRight") { e.preventDefault(); step(d); }
    else if (e.key === " ") { e.preventDefault(); play(); }
  });

  fetch("/shots.json")
    .then((r) => r.json())
    .then((data) => {
      fps = data.fps || 30;
      frames = Math.max(1, data.frames || 1);
      film.textContent = data.film || "";
      last.textContent = String(frames - 1);
      scrub.max = String(frames - 1);
      (data.shots || []).forEach((s) => {
        const b = document.createElement("button");
        b.className = "shot";
        b.dataset.start = String(seconds(s.start));
        b.dataset.length = String(seconds(s.length));
        b.innerHTML = "<span></span><small></small>";
        b.firstChild.textContent = s.name;
        b.lastChild.textContent = timecode(s.start) + " → " + timecode(s.start + s.length);
        b.onclick = () => { stop(); show(s.start, true); };
        shotsBox.appendChild(b);
      });
      show(0, true);
    })
    .catch((e) => {
      film.textContent = "errore";
      tc.textContent = String(e);
    });
})();
</script>
</body>
</html>
```

2. Do nothing else. Do not create any other file and do not edit any other file.

CHECK:
- `assets/editor.html` exists with the code above
- it fetches `/shots.json` and sets the image to `/frame.png?t=...`
- the only file touched is `assets/editor.html`
