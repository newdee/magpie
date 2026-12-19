"use strict";
// Language: ?lang= wins, then a stored choice, then the OS language.
// Switching only swaps text nodes — no reload, no second page to drift.
const STORE_KEY = "magpie.site.lang";

// Storage can be blocked (cookies off): then a choice lasts for this visit only.
const store = {
  get(k) {
    try {
      return localStorage.getItem(k);
    } catch {
      return null;
    }
  },
  set(k, v) {
    try {
      localStorage.setItem(k, v);
    } catch {
      /* blocked: nothing to keep it in */
    }
  },
  remove(k) {
    try {
      localStorage.removeItem(k);
    } catch {
      /* blocked: nothing was kept */
    }
  },
};

// Star curve state, declared up here because apply() draws the chart and runs
// before the fetch below: a `let` further down would still be in its temporal
// dead zone at that point.
let starData = null;
let starTotal = null;

function initialLang() {
  const q = new URLSearchParams(location.search).get("lang");
  if (q === "en" || q === "zh") return q;
  const saved = store.get(STORE_KEY);
  if (saved === "en" || saved === "zh") return saved;
  return (navigator.language || "en").toLowerCase().startsWith("zh") ? "zh" : "en";
}

const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const seg = (p, a, b) => clamp((p - a) / (b - a));
const ease = (t) => (t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2);
const lerp = (a, b, t) => a + (b - a) * t;
const $ = (id) => document.getElementById(id);
const motion = matchMedia("(prefers-reduced-motion: reduce)");
const shortScreen = matchMedia("(max-height: 480px)");
let reduce = motion.matches || shortScreen.matches;
const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");

// ---------- feature rows ----------

/** Stable anchor for a feature row: its screenshot name, or an explicit id
 *  for a row whose visual is a terminal transcript instead of a screenshot. */
const anchorOf = (f) => "f-" + (f.id ?? f.img.replace(/\.png$/, ""));

/** Red-pen notes drawn over a screenshot, in the screenshot's own pixels. */
function noteOf(f, lang) {
  if (!f.note) return "";
  const [w, h] = f.size;
  const texts = f.note.texts
    .map((t) => `<text x="${t.x}" y="${t.y}" font-size="52"${t.end ? ' text-anchor="end"' : ""}>${esc(t[lang])}</text>`)
    .join("");
  return `<svg class="note" viewBox="0 0 ${w} ${h}" aria-hidden="true"><g class="rg pens">${f.note.marks}</g>${texts}</svg>`;
}

/** A row's visual: the taped screenshot, or a terminal transcript for a
 *  feature that is a command rather than a screen. Lines starting with "$ "
 *  are prompts; a line carrying a check mark is a result. */
function visualOf(f, title, lang) {
  if (!f.code) {
    const [w, h] = f.size;
    return `<img src="shots/${f.img}" width="${w}" height="${h}" alt="${esc(title)}" loading="lazy" />${noteOf(f, lang)}`;
  }
  const lines = f.code.map((l) => {
    if (l.startsWith("$ ")) return `<span class="p">$</span> ${esc(l.slice(2))}`;
    if (l.includes("✔")) return `<span class="ok">${esc(l)}</span>`;
    return esc(l);
  });
  return `<pre class="term" aria-label="${esc(title)}">${lines.join("\n")}</pre>`;
}

// a small, steady tilt per row so the page looks pasted in by hand
const TILT = [-0.7, 0.6, -0.4, 0.8, -0.6, 0.5, -0.8];

function renderRows(lang) {
  for (const [section, items] of Object.entries(window.FEATURES)) {
    const host = $(section);
    if (!host || !Array.isArray(items)) continue;
    host.innerHTML = items
      .map(
        (f, i) => `
        <article class="row reveal${f.note ? " noted" : ""}" id="${anchorOf(f)}">
          <div class="row-copy">
            <span class="label">${lang === "zh" ? (f.tagZh ?? f.tag) : f.tag}</span>
            <h3>${f[lang].t}</h3>
            <p>${f[lang].d}</p>
          </div>
          <figure class="shot" style="--r:${TILT[i % TILT.length]}deg">${visualOf(f, f[lang].t, lang)}</figure>
        </article>`,
      )
      .join("");
  }
  // the pen strokes of the notes draw in with their row
  for (const pen of document.querySelectorAll(".note .pens > *")) {
    pen.setAttribute("class", "pen sk");
    pen.setAttribute("pathLength", "1");
  }
  renderRest(lang);
  for (const cap of document.querySelectorAll("[data-claim]")) {
    cap.innerHTML = window.FEATURES.g5[lang][+cap.dataset.claim];
  }
}

// ---------- more features: the list, and a filter over it ----------

/** Lower-case text of an HTML snippet, for matching. */
const plain = (html) => html.replace(/<[^>]+>/g, "").replace(/&gt;/g, ">").replace(/&lt;/g, "<").replace(/&amp;/g, "&").toLowerCase();

function renderRest(lang) {
  const rest = $("rest");
  if (!rest) return;
  rest.innerHTML = window.FEATURES.rest[lang]
    .map(([term, desc]) => `<div class="rest-item reveal"><dt>${term}</dt><dd>${desc}</dd></div>`)
    .join("");
  filterRest();
}

/** Show the items whose term or text holds every word of the filter. */
function filterRest() {
  const words = $("restq").value.toLowerCase().split(/\s+/).filter(Boolean);
  let shown = 0;
  for (const item of $("rest").children) {
    const text = plain(item.innerHTML);
    const hit = words.every((w) => text.includes(w));
    item.hidden = !hit;
    if (hit) shown++;
  }
  $("rest-none").hidden = shown > 0;
  sweepReveals();
}
$("restq").addEventListener("input", filterRest);

// ---------- chapter index ----------
// Listing every entry at once would out-weigh the page, so only the chapter
// you're reading unfolds its features.
const CHAPTERS = [
  { id: "c1", key: "g1.title", features: "g1" },
  { id: "c2", key: "g2.title", features: "g2" },
  { id: "c3", key: "g3.title", features: "g3" },
  { id: "c4", key: "g4.title", features: "g4" },
  { id: "c7", key: "g6.title", features: "g6" },
  { id: "c5", key: "rest.title", features: null },
  { id: "c6", key: "g5.title", features: null },
];

function renderRail(lang) {
  const rail = $("rail");
  const dict = window.CONTENT[lang];
  rail.innerHTML = CHAPTERS.map((ch, i) => {
    const subs = ch.features
      ? window.FEATURES[ch.features].map((f) => `<a class="rail-sub" href="#${anchorOf(f)}">${f[lang].t}</a>`).join("")
      : "";
    return `<div class="rail-chapter" data-target="${ch.id}">
      <a class="rail-link" href="#${ch.id}"><span class="rail-num">${String(i + 1).padStart(2, "0")}</span>${dict[ch.key]}</a>
      <div class="rail-subs"><div>${subs}</div></div>
    </div>`;
  }).join("");
}

/** Highlight the chapter whose section owns the upper viewport; hide the
 *  index while no chapter is on screen. */
function syncRail() {
  const rail = $("rail");
  // near the top of the viewport: a jump lands its target just under the
  // header, and the index should name the chapter that target belongs to
  const probe = Math.max(80, innerHeight * 0.15);
  let active = null;
  for (const ch of CHAPTERS) {
    const r = $(ch.id).getBoundingClientRect();
    if (r.top <= probe && r.bottom > probe) {
      active = ch.id;
      break;
    }
  }
  const first = $(CHAPTERS[0].id).getBoundingClientRect();
  const last = $(CHAPTERS[CHAPTERS.length - 1].id).getBoundingClientRect();
  const inTour = first.top < innerHeight * 0.35 && last.bottom > innerHeight * 0.3;
  for (const node of rail.querySelectorAll(".rail-chapter")) {
    node.classList.toggle("active", node.dataset.target === active);
  }
  rail.classList.toggle("off", !inTour);
}

// ---------- language ----------
const EN_TITLE = document.querySelector('[data-i18n="hero.title"]').innerHTML;

function apply(lang) {
  const dict = window.CONTENT[lang];
  document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  for (const el of document.querySelectorAll("[data-i18n]")) {
    const k = el.dataset.i18n;
    if (k === "hero.title") {
      el.innerHTML = lang === "zh" ? dict[k] : EN_TITLE;
      continue;
    }
    const v = dict[k];
    if (v == null) continue;
    if (el instanceof SVGElement) el.textContent = v;
    else el.innerHTML = v;
  }
  for (const el of document.querySelectorAll("[data-i18n-label]")) el.setAttribute("aria-label", dict[el.dataset.i18nLabel]);
  for (const el of document.querySelectorAll("[data-i18n-ph]")) el.setAttribute("placeholder", dict[el.dataset.i18nPh]);
  renderRows(lang);
  renderRail(lang);
  syncRail();
  drawStarChart(); // no-op until the data lands; redraws dates on a switch
  document.querySelector("#lang span").textContent = lang === "zh" ? "EN" : "中文";
  document.title = dict["page.title"];
  shownCap = -1;
  render(cur);
  calcShow();
  observeArrivals();
}

// ---------- comic ----------
// Five steps share p in [0,1]. Each step draws in during its first part; the caption follows the step.
const S = 5;
const el = {
  comic: $("comic"),
  thought: $("thought"),
  cloud: $("cloud"),
  keys: $("keys"),
  keysdown: $("keysdown"),
  presslbl: $("presslbl"),
  box: $("box"),
  boxr: $("boxr"),
  typed: $("typed"),
  caret: $("caret"),
  results: $("results"),
  bird: $("bird"),
  birdflip: $("birdflip"),
  wing: $("wing"),
  photo: $("photo"),
  found: $("found"),
  mouth: $("mouth"),
  brows: $("brows"),
  bound: $("bound"),
  boundlbl: $("boundlbl"),
  cap: $("cap"),
  capsub: $("capsub"),
  capw: $("capw"),
  steps: [...document.querySelectorAll("#steps i")],
  hint: $("hint"),
};
const pile = [...document.querySelectorAll("#pile .pi")];
for (const g of pile) g.setAttribute("transform", `translate(${g.dataset.x} ${g.dataset.y}) rotate(${g.dataset.r})`);
const PH = { x: +el.photo.dataset.x, y: +el.photo.dataset.y, r: +el.photo.dataset.r };
const SLOT = { x: 461, y: 137 }; // the thumbnail slot in the first result row
const PERCH = { x: 950, y: 16 }; // where magpie sits at the end, on the box
const START = { x: 1160, y: -40 };

// On a narrow screen a camera follows the action instead of showing the whole
// 1080×420 scene at a third of its size: keyframes of the view's centre and
// width over p, eased between. The last one is the whole scene, for the
// boundary drawn around everything.
const CAM = [
  { p: 0, cx: 220, cy: 230, w: 460 },
  { p: 0.18, cx: 220, cy: 230, w: 460 },
  { p: 0.24, cx: 450, cy: 270, w: 520 },
  { p: 0.36, cx: 450, cy: 270, w: 520 },
  { p: 0.42, cx: 700, cy: 110, w: 660 },
  { p: 0.58, cx: 700, cy: 110, w: 660 },
  { p: 0.64, cx: 760, cy: 230, w: 640 },
  { p: 0.8, cx: 760, cy: 230, w: 640 },
  { p: 0.88, cx: 690, cy: 160, w: 700 },
  { p: 0.92, cx: 690, cy: 160, w: 700 },
  { p: 1, cx: 540, cy: 210, w: 1080 },
];
const SCENE = "0 0 1080 420";
const narrow = matchMedia("(max-width: 700px)");

function camera(p) {
  if (!narrow.matches) return SCENE;
  let i = 0;
  while (i < CAM.length - 2 && p > CAM[i + 1].p) i++;
  const a = CAM[i];
  const b = CAM[i + 1];
  const t = ease(seg(p, a.p, b.p));
  const w = lerp(a.w, b.w, t);
  const h = w * 0.8; // the frame is 5:4 on narrow screens (style.css)
  return `${(lerp(a.cx, b.cx, t) - w / 2).toFixed(1)} ${(lerp(a.cy, b.cy, t) - h / 2).toFixed(1)} ${w.toFixed(1)} ${h.toFixed(1)}`;
}

function cubic(a, b, c, d, t) {
  const u = 1 - t;
  return u * u * u * a + 3 * u * u * t * b + 3 * u * t * t * c + t * t * t * d;
}

let lang = initialLang();
let shownCap = -1;
let capTimer = 0;
function setCap(i) {
  if (i === shownCap) return;
  shownCap = i;
  clearTimeout(capTimer);
  el.capw.classList.add("swap");
  capTimer = setTimeout(
    () => {
      const [c, s] = window.CONTENT[lang].caps[i];
      el.cap.textContent = c;
      el.cap.className = "cap" + (i === S - 1 ? " f" : "");
      el.capsub.textContent = s;
      el.capw.classList.remove("swap");
    },
    reduce ? 0 : 160,
  );
  el.steps.forEach((d, k) => {
    d.className = k < i ? "on" : k === i ? "now" : "";
  });
}

function render(p) {
  const st = Math.min(S - 1, Math.floor(p * S));
  setCap(st);
  el.comic.setAttribute("viewBox", camera(p));

  // 1. the thought draws in as the section arrives
  const t1 = ease(seg(p, 0, 0.1));
  el.cloud.style.strokeDasharray = 1;
  el.cloud.style.strokeDashoffset = 1 - t1;
  el.thought.style.opacity = (0.25 + 0.75 * t1) * (1 - seg(p, 0.84, 0.9));

  // 2. the keys: appear, get pressed, leave
  const k = seg(p, 0.2, 0.27);
  const press = seg(p, 0.3, 0.33) - seg(p, 0.35, 0.38);
  el.keys.setAttribute("opacity", k * (1 - seg(p, 0.6, 0.66)));
  el.keysdown.setAttribute("transform", `translate(0 ${5 * press})`);
  el.presslbl.setAttribute("opacity", seg(p, 0.3, 0.32) * (1 - seg(p, 0.4, 0.44)));

  // 3. the box opens, the words get typed
  const b = ease(seg(p, 0.36, 0.43));
  el.box.setAttribute("opacity", b > 0 ? 1 : 0);
  el.boxr.style.strokeDasharray = 1;
  el.boxr.style.strokeDashoffset = 1 - b;
  const q = window.CONTENT[lang]["how.query"];
  const n = Math.round(q.length * seg(p, 0.44, 0.56));
  el.typed.textContent = q.slice(0, n);
  let tw = 0;
  try {
    tw = n ? el.typed.getComputedTextLength() : 0;
  } catch {
    tw = 0;
  }
  el.caret.setAttribute("x", 462 + tw);
  el.caret.setAttribute("opacity", b >= 1 && p < 0.82 ? (Math.floor(p * 160) % 2 ? 1 : 0.15) : 0);

  // 4. magpie flies in over the pile and lands on the photo
  const f = ease(seg(p, 0.6, 0.76));
  let bx;
  let by;
  let flap = 0;
  let faceRight = false;
  const show = seg(p, 0.58, 0.6);
  if (p < 0.8) {
    bx = cubic(START.x, 820, 1080, PH.x, f);
    by = cubic(START.y, 60, 180, PH.y - 52, f);
    flap = f < 1 ? Math.sin(p * 260) : 0;
  } else {
    // 5. ...and carries it to the first result row, then perches on the box
    const c = ease(seg(p, 0.8, 0.9));
    const r = ease(seg(p, 0.9, 0.96));
    bx = lerp(cubic(PH.x, PH.x - 60, SLOT.x + 160, SLOT.x, c), PERCH.x, r);
    by = lerp(cubic(PH.y - 52, PH.y - 200, SLOT.y - 160, SLOT.y - 52, c), PERCH.y, r);
    flap = (c > 0 && c < 1) || (r > 0 && r < 1) ? Math.sin(p * 260) : 0;
    faceRight = r > 0 && r < 1;
  }
  el.bird.setAttribute("opacity", show);
  el.bird.setAttribute("transform", `translate(${bx.toFixed(1)} ${by.toFixed(1)})`);
  el.birdflip.setAttribute("transform", faceRight ? "scale(-1 1)" : "");
  el.wing.setAttribute("transform", `rotate(${(flap * 34).toFixed(1)} 6 -6)`);

  // the pile: other things fade, the photo gets circled
  const look = seg(p, 0.7, 0.78);
  for (const g of pile) g.style.opacity = 1 - 0.62 * look;
  el.found.style.strokeDashoffset = 1 - ease(seg(p, 0.72, 0.78));
  el.found.style.opacity = 1 - seg(p, 0.8, 0.83);

  // the photo travels with magpie, then settles into the slot
  const c = ease(seg(p, 0.8, 0.9));
  const px = p < 0.8 ? PH.x : cubic(PH.x, PH.x - 60, SLOT.x + 160, SLOT.x, c);
  const py = p < 0.8 ? PH.y : cubic(PH.y, PH.y - 200, SLOT.y - 160, SLOT.y, c);
  el.photo.setAttribute(
    "transform",
    `translate(${px.toFixed(1)} ${py.toFixed(1)}) rotate(${lerp(PH.r, 0, c).toFixed(1)}) scale(${lerp(1, 0.62, c).toFixed(3)})`,
  );

  // results, the smile, and the line around it all
  el.results.setAttribute("opacity", seg(p, 0.86, 0.9));
  const sm = ease(seg(p, 0.88, 0.93));
  el.mouth.setAttribute("d", `M114 ${268 - 4 * sm} Q130 ${266 + 16 * sm} 146 ${268 - 4 * sm}`);
  el.brows.style.opacity = 1 - sm;
  el.bound.style.strokeDashoffset = 1 - ease(seg(p, 0.9, 0.98));
  el.boundlbl.setAttribute("opacity", seg(p, 0.95, 0.98));
}

// A wheel moves the page in steps; the drawing eases towards the scroll position instead of jumping.
const pin = document.querySelector(".pin");
let cur = 0;
let target = 0;
let raf = 0;
function progress() {
  const r = pin.getBoundingClientRect();
  const span = r.height - innerHeight;
  return span > 0 ? clamp(-r.top / span) : 1;
}
function frame() {
  cur += (target - cur) * 0.2;
  if (Math.abs(target - cur) < 0.0008) cur = target;
  render(cur);
  raf = cur === target ? 0 : requestAnimationFrame(frame);
}
function onScroll() {
  el.hint.style.opacity = scrollY > 40 ? 0 : 1;
  syncRail();
  sweepReveals();
  if (reduce) {
    // no motion: the finished drawing, at once
    if (cur !== 1) render((cur = target = 1));
    return;
  }
  target = progress();
  if (!raf) raf = requestAnimationFrame(frame);
}
addEventListener("scroll", onScroll, { passive: true });
addEventListener("resize", onScroll);
// a camera that changes with the width needs a redraw even when p stands still
narrow.addEventListener?.("change", () => render(cur));

// ---------- things that draw in or rise as they arrive ----------
// The observer handles the common case; a sweep on scroll is the safety net,
// because a jump (or a browser restoring a scroll position) can land past
// elements before the observer's first callback runs — those would sit
// invisible forever.
const ARRIVE = "h2, .chap h3, .reveal, #notes li, #nums, .shot, #lesson figure";
let io;
function arrive(t) {
  if (t.classList.contains("in")) return;
  t.classList.add("in");
  if (t.id === "nums") countUp();
}
function sweepReveals() {
  for (const t of document.querySelectorAll(ARRIVE)) {
    if (t.classList.contains("in") || t.hidden) continue;
    const b = t.getBoundingClientRect();
    if (b.top < innerHeight * 0.94 && b.bottom > 0) arrive(t);
  }
}
function observeArrivals() {
  io?.disconnect();
  io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        arrive(e.target);
        io.unobserve(e.target);
      }
    },
    { rootMargin: "0px 0px -6% 0px", threshold: 0.2 },
  );
  for (const t of document.querySelectorAll(ARRIVE)) if (!t.classList.contains("in")) io.observe(t);
  // rows already on screen must not sit at opacity 0 waiting for a scroll.
  // Wait a frame first: adding the class in the same frame as the insert
  // merges both styles into one paint and the transition never runs.
  requestAnimationFrame(() => requestAnimationFrame(sweepReveals));
}
// stagger the six notes
document.querySelectorAll("#notes li").forEach((li, i) => {
  for (const s of li.querySelectorAll(".sk")) s.style.transitionDelay = (i % 3) * 0.15 + "s";
});
// a browser restoring a scroll position lands mid-page without firing a
// scroll event; one late sweep covers that without polling
addEventListener("load", () => setTimeout(sweepReveals, 120));

const counterFrames = new Set();
function updateMotion() {
  reduce = motion.matches || shortScreen.matches;
  cancelAnimationFrame(raf);
  raf = 0;
  for (const id of counterFrames) cancelAnimationFrame(id);
  counterFrames.clear();
  if (reduce) countUp();
  onScroll();
}
motion.addEventListener("change", updateMotion);
shortScreen.addEventListener("change", updateMotion);

function countUp() {
  for (const b of document.querySelectorAll("#nums b")) {
    const n = +b.dataset.n;
    const pre = b.dataset.pre || "";
    const post = b.dataset.post || "";
    if (reduce) {
      b.textContent = pre + n + post;
      continue;
    }
    const t0 = performance.now();
    const dur = 1100;
    (function tick(t) {
      const k = clamp((t - t0) / dur);
      b.textContent = pre + Math.round(n * (1 - Math.pow(1 - k, 3))) + post;
      if (k < 1) {
        const id = requestAnimationFrame((now) => {
          counterFrames.delete(id);
          tick(now);
        });
        counterFrames.add(id);
      }
    })(t0);
  }
}

// ---------- the box: a port of magpie's core/src/calc.rs (arithmetic and unit conversion) ----------
// Rust prints a whole f64 with all its digits ("{:.6}" then trimmed); BigInt gives the same digits past 1e21.
function fmtNum(v) {
  if (Number.isInteger(v)) return BigInt(v).toString();
  return v.toFixed(6).replace(/0+$/, "").replace(/\.$/, "");
}
const round6 = (v) => Math.abs(v) >= 1e16 ? v : Math.sign(v) * Math.round(Math.abs(v) * 1e6) / 1e6;
function evalExpr(q) {
  if (q.length < 2 || q.length > 200) return null;
  const conv = evalConversion(q);
  if (conv) return conv;
  if (readsAsIdentifier(q)) return null;
  if (![...q].every((c) => /[0-9a-fA-F]/.test(c) || " .+-*/%^()xXbB_".includes(c))) return null;
  const hasOp = /[+*/%^]/.test(q) || q.includes("-", 1) || q.startsWith("0x") || q.startsWith("0b");
  if (!hasOp) return null;
  const P = { s: q, i: 0, base: false };
  const ws = () => {
    while (P.s[P.i] === " ") P.i++;
  };
  const number = () => {
    ws();
    const start = P.i;
    const rest = P.s.slice(P.i);
    for (const [pre, re] of [
      ["0x", /[0-9a-fA-F_]/],
      ["0b", /[01_]/],
    ]) {
      if (rest.toLowerCase().startsWith(pre)) {
        P.i += 2;
        const d0 = P.i;
        while (P.i < P.s.length && re.test(P.s[P.i])) P.i++;
        const txt = P.s.slice(d0, P.i).replace(/_/g, "");
        if (!txt) return null;
        P.base = true;
        const literal = BigInt(pre + txt);
        return literal <= 0x7fffffffffffffffn ? Number(literal) : null;
      }
    }
    while (P.i < P.s.length && /[0-9.]/.test(P.s[P.i])) P.i++;
    if (P.i === start) return null;
    const t = P.s.slice(start, P.i);
    return /^(\d+\.?\d*|\.\d+)$/.test(t) ? parseFloat(t) : null;
  };
  const BP = { "+": [1, 2], "-": [1, 2], "*": [3, 4], "/": [3, 4], "%": [3, 4], "^": [6, 5] };
  const expr = (minBp) => {
    ws();
    let lhs;
    const ch = P.s[P.i];
    if (ch === undefined) return null;
    if (ch === "(") {
      P.i++;
      lhs = expr(0);
      if (lhs === null) return null;
      ws();
      if (P.s[P.i] !== ")") return null;
      P.i++;
    } else if (ch === "-") {
      P.i++;
      const v = expr(7);
      if (v === null) return null;
      lhs = -v;
    } else {
      lhs = number();
      if (lhs === null) return null;
    }
    for (;;) {
      ws();
      const op = P.s[P.i];
      if (!(op in BP)) break;
      const [l, r] = BP[op];
      if (l < minBp) break;
      P.i++;
      const rhs = expr(r);
      if (rhs === null) return null;
      if (op === "%" && rhs === 0) return null;
      lhs =
        op === "+" ? lhs + rhs
        : op === "-" ? lhs - rhs
        : op === "*" ? lhs * rhs
        : op === "/" ? lhs / rhs
        : op === "%" ? lhs % rhs
        : Math.pow(lhs, rhs);
    }
    return lhs;
  };
  const v = expr(0);
  ws();
  if (v === null || P.i !== P.s.length || !Number.isFinite(v)) return null;
  // `{:X}` of an i64 prints a negative number in two's complement
  const alt =
    P.base && Number.isInteger(v) && Math.abs(v) < 9e15 ? "0x" + BigInt.asUintN(64, BigInt(v)).toString(16).toUpperCase() : null;
  return { value: fmtNum(v), alt };
}
function readsAsIdentifier(q) {
  if (q.includes(" ")) return false;
  const dash = q.includes("-");
  const slash = q.includes("/");
  if (dash === slash) return false;
  const groups = q.split(dash ? "-" : "/");
  if (!groups.every((g) => g && /^\d+$/.test(g))) return false;
  return groups.length >= 3 || groups.some((g) => g.length > 1 && g.startsWith("0"));
}
const UNITS = [
  [
    ["B", ["b", "byte", "bytes"], 1],
    ["KB", ["kb"], 1024],
    ["MB", ["mb"], 1048576],
    ["GB", ["gb"], 1073741824],
    ["TB", ["tb"], 1099511627776],
  ],
  [
    ["mm", ["mm"], 0.001],
    ["cm", ["cm"], 0.01],
    ["m", ["m", "meter", "meters"], 1],
    ["km", ["km"], 1000],
    ["in", ["in", "inch", "inches"], 0.0254],
    ["ft", ["ft", "foot", "feet"], 0.3048],
    ["mi", ["mi", "mile", "miles"], 1609.344],
  ],
  [
    ["g", ["g", "gram", "grams"], 1],
    ["kg", ["kg"], 1000],
    ["lb", ["lb", "lbs", "pound", "pounds"], 453.59237],
    ["oz", ["oz", "ounce", "ounces"], 28.349523],
  ],
];
function evalConversion(q) {
  const parts = q.toLowerCase().split(/\s+/).filter(Boolean);
  let num;
  let from;
  let to;
  if (parts.length === 4 && (parts[2] === "to" || parts[2] === "in")) [num, from, , to] = parts;
  else if (parts.length === 3 && (parts[1] === "to" || parts[1] === "in")) {
    const k = parts[0].search(/[a-z]/);
    if (k < 0) return null;
    num = parts[0].slice(0, k);
    from = parts[0].slice(k);
    to = parts[2];
  } else return null;
  if (!/^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/.test(num) && !/^[+-]?(inf|infinity|nan)$/.test(num)) return null;
  const n = parseFloat(num.replace(/^(\+?)inf(inity)?$/, "$1Infinity"));
  const temp = (s) => ["c", "f", "celsius", "fahrenheit", "°c", "°f"].includes(s);
  if (temp(from) && temp(to)) {
    const fc = from.startsWith("c") || from === "°c" || from === "celsius";
    const tc = to.startsWith("c") || to === "°c" || to === "celsius";
    const v = fc && !tc ? (n * 9) / 5 + 32 : !fc && tc ? ((n - 32) * 5) / 9 : n;
    return { value: fmtNum(round6(v)) + (tc ? " °C" : " °F"), alt: null };
  }
  for (const table of UNITS) {
    const a = table.find((u) => u[1].includes(from));
    const b = table.find((u) => u[1].includes(to));
    if (a && b) return { value: fmtNum(round6((n * a[2]) / b[2])) + " " + b[0], alt: null };
  }
  return null;
}

const qi = $("q");
const res = $("res");
const copied = $("copied");
let lastValue = null;
function calcShow() {
  const r = evalExpr(qi.value.trim());
  const d = window.CONTENT[lang];
  lastValue = r ? r.value : null;
  res.innerHTML = r
    ? `<span class="bar"></span><div><b>= ${r.value}${r.alt ? `  <span>${r.alt}</span>` : ""}</b><small>${d["try.enter"]}</small></div>`
    : qi.value.trim()
      ? `<p class="none">${d["try.none"]}</p>`
      : "";
}
qi.addEventListener("input", calcShow);
async function copyText(t) {
  try {
    await navigator.clipboard.writeText(t);
    return true;
  } catch {
    const ta = Object.assign(document.createElement("textarea"), { value: t });
    document.body.append(ta);
    ta.select();
    const ok = document.execCommand("copy");
    ta.remove();
    return ok;
  }
}
let copiedTimer = 0;
qi.addEventListener("keydown", async (e) => {
  // Enter that confirms an input-method candidate is not a copy
  if (e.key !== "Enter" || e.isComposing || e.keyCode === 229 || lastValue === null) return;
  if (await copyText(lastValue)) {
    copied.classList.add("on");
    clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => copied.classList.remove("on"), 1200);
  }
});
$("chips").addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b) return;
  qi.value = b.textContent;
  calcShow();
  qi.focus();
});
let brewTimer = 0;
$("brewcopy").addEventListener("click", async (e) => {
  if (await copyText($("brewcmd").textContent)) {
    e.target.textContent = window.CONTENT[lang]["end.copied"];
    clearTimeout(brewTimer);
    brewTimer = setTimeout(() => (e.target.textContent = window.CONTENT[lang]["end.copy"]), 1400);
  }
});

// ---------- star history ----------
/** Draw the baked star curve in pencil, extending it to `starTotal` when we have one. */
function drawStarChart() {
  const host = $("sc-plot");
  const section = $("starchart");
  if (!Array.isArray(starData?.series)) return;
  // a hand-edited or truncated stars.json should leave the page alone rather
  // than throw halfway through the load
  const pts = starData.series.filter((p) => Array.isArray(p) && Number.isFinite(p[0]) && Number.isFinite(p[1]));
  if (!pts.length) return;
  // Only extend to the live count when the clock agrees that now is later than
  // the last recorded star. A viewer whose clock runs behind would otherwise
  // put the final point before the first one and mirror the whole axis.
  const now = Date.now();
  if (starTotal && starTotal > pts[pts.length - 1][1] && now > pts[pts.length - 1][0]) {
    pts.push([now, starTotal]);
  }

  const W = 900;
  const H = 190;
  const P = { l: 8, r: 8, t: 14, b: 12 };
  const t0 = pts[0][0];
  const t1 = pts[pts.length - 1][0];
  const total = pts[pts.length - 1][1]; // the label: where the count stands now
  // the scale: max rather than last, so a non-monotonic file draws inside the
  // box instead of running off the top
  const nMax = pts.reduce((m, p) => (p[1] > m ? p[1] : m), 0);
  const x = (t) => P.l + ((t - t0) / Math.max(1, t1 - t0)) * (W - P.l - P.r);
  const y = (n) => H - P.b - (n / Math.max(1, nMax)) * (H - P.t - P.b);

  const line = pts.map((p, i) => (i ? "L" : "M") + x(p[0]).toFixed(1) + " " + y(p[1]).toFixed(1)).join(" ");
  const area = `${line} L${x(t1).toFixed(1)} ${H - P.b} L${x(t0).toFixed(1)} ${H - P.b} Z`;
  const fmt = (t) =>
    new Date(t).toLocaleDateString(document.documentElement.lang === "zh-CN" ? "zh-CN" : "en-US", {
      month: "short",
      day: "numeric",
    });

  host.innerHTML = `
    <svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(window.CONTENT[lang]["stars.aria"].replace("{n}", total.toLocaleString()).replace("{d}", fmt(t0)))}">
      <path d="${area}" fill="var(--area)" />
      <g class="rg">
        <path class="pen mu" d="M${P.l} ${H - P.b} H${W - P.r}" style="stroke-width:1.6" />
        <path class="pen" d="${line}" style="stroke-width:2.6" vector-effect="non-scaling-stroke" />
        <circle class="pen red" cx="${x(t1).toFixed(1)}" cy="${y(total).toFixed(1)}" r="9" style="stroke-width:2.4" />
      </g>
    </svg>
    <div class="sc-axis"><span>${fmt(t0)}</span><span>${total.toLocaleString()} ★</span></div>`;
  section.hidden = false;
}

// Live star count. GitHub allows 60 unauthenticated calls an hour per IP, so
// the answer is cached for an hour; a failed or rate-limited call just leaves
// the link reading "Star".
(async () => {
  const count = $("star-count");
  const KEY = "magpie.site.stars";
  const HOUR = 3600_000;

  const history = await fetch("stars.json")
    .then((r) => (r.ok ? r.json() : null))
    .catch(() => null);

  let live = null;
  try {
    const cached = JSON.parse(store.get(KEY) || "null");
    if (cached && Date.now() - cached.at < HOUR) live = cached.n;
  } catch {
    /* unreadable cache: fetch a fresh count below */
  }
  if (live == null) {
    try {
      const r = await fetch("https://api.github.com/repos/newdee/magpie");
      if (r.ok) {
        const n = (await r.json()).stargazers_count;
        if (typeof n === "number") {
          live = n;
          store.set(KEY, JSON.stringify({ n, at: Date.now() }));
        }
      }
    } catch {
      /* offline or blocked: fall back to the baked total */
    }
  }

  starData = history;
  starTotal = live ?? history?.total ?? null;
  if (starTotal != null) count.textContent = starTotal.toLocaleString();
  drawStarChart();
})();

// ---------- light or dark ----------
// The inline script in index.html set data-theme before the first paint. A
// stored choice wins; with none, the page follows the OS, live. Choosing what
// the OS already shows forgets the choice, so the page follows the OS again.
const THEME_KEY = "magpie.site.theme";
let themeOverride = store.get(THEME_KEY);
const osDark = matchMedia("(prefers-color-scheme: dark)");
const osTheme = () => (osDark.matches ? "dark" : "light");
function setTheme(t) {
  document.documentElement.dataset.theme = t;
  $("theme").setAttribute("aria-pressed", String(t === "dark"));
}
$("theme").addEventListener("click", () => {
  const next = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
  themeOverride = next === osTheme() ? null : next;
  if (!themeOverride) store.remove(THEME_KEY);
  else store.set(THEME_KEY, next);
  setTheme(next);
});
osDark.addEventListener?.("change", () => {
  if (themeOverride !== "dark" && themeOverride !== "light") setTheme(osTheme());
});
setTheme(document.documentElement.dataset.theme === "dark" ? "dark" : "light");

// ---------- start ----------
$("lang").addEventListener("click", () => {
  lang = lang === "zh" ? "en" : "zh";
  store.set(STORE_KEY, lang);
  // keep the reader where they were: re-render swaps every row node, so
  // without this the page would jump as the new content settles
  const y = scrollY;
  apply(lang);
  scrollTo({ top: y, behavior: "instant" });
});

apply(lang);
onScroll();
