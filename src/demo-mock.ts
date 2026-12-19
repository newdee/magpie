// Dev-only IPC mock: lets the real UI run in a plain browser (no Tauri shell)
// with fixture data mirroring a real backend. Loaded only when VITE_DEMO=1.
// Also used to produce README screenshots — the fixtures below are styled
// after real data so the shots look like the shipped app.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
// the version the fixture reports comes from the manifest, not a literal: a
// hardcoded one goes stale on the next release and the footer of every
// screenshot keeps showing the old number
import pkg from "../package.json";

// stub the Tauri window/webview singletons so getCurrentWindow()/
// getCurrentWebview() don't throw in a plain browser
mockWindows("main");
const internals = (window as unknown as { __TAURI_INTERNALS__?: Record<string, unknown> })
  .__TAURI_INTERNALS__;
if (internals && typeof internals.invoke !== "function") {
  internals.invoke = () => Promise.resolve();
}

// screenshot backdrop: float the palette over a wallpaper-ish gradient so the
// frosted panel reads the way it does on a real desktop. Warm black with a
// cinnabar corner, the brand's colours. The promo film draws the same
// gradient behind its textures (magpie-promo theme.ts WALLPAPER; its
// magpie-capture.mjs refuses to run when the two differ).
const style = document.createElement("style");
style.textContent = `
  body { background: linear-gradient(135deg, #24201d 0%, #0a0a09 55%, #301816 100%); min-height: 100vh; }
  #root { max-width: 740px; margin: 42px auto; }
`;
document.head.appendChild(style);

// countdowns started in the demo (`timer 25m …`), for `timer` to list
const demoTimers: { id: number; label: string; ends_at: number }[] = [];
const demoVolume = { level: 38, muted: false };

// "Editing apps" (#14): a fresh install's table, and a few installed apps
let demoEditRules: { exts: string[]; app: string }[] = [
  { exts: ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "psd"], app: "" },
];
const demoRecallSkipped = new Set<string>();
let demoPins: string[] = [];
// the folders scope (#24): the folders that hold indexed files, with how many
const demoDirs: { path: string; files: number }[] = [
  { path: "C:\\Users\\dfine\\Documents\\projects", files: 1284 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\notes", files: 40 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\notes\\drafts", files: 1 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\magpie", files: 812 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\magpie\\docs", files: 24 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\paper", files: 31 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\paper\\docs", files: 6 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\slides", files: 12 },
  { path: "C:\\Users\\dfine\\Documents\\projects\\clips", files: 9 },
  { path: "C:\\Users\\dfine\\Pictures\\screenshots", files: 411 },
];
// the notes file (notes.rs): two kept before, `note …` adds to the end
const DEMO_NOTES_PATH = "C:\\Users\\demo\\AppData\\Roaming\\com.dfine.magpie\\notes.md";
const demoNotes: { stamp: string; text: string }[] = [
  { stamp: "2026-11-02 09:14", text: "call the landlord about the heating" },
  { stamp: "2026-11-05 18:40", text: "invoice number INV-2026-0117" },
];
let demoWorkspaces: { name: string; items: { kind: string; target: string; title: string }[]; updated: number }[] = [
  {
    name: "Paper",
    items: [
      { kind: "file", target: "C:\\Users\\dfine\\Documents\\projects\\paper\\rag-survey.pdf", title: "rag-survey.pdf" },
      { kind: "file", target: "C:\\Users\\dfine\\Documents\\projects\\notes\\vector-search.md", title: "vector-search.md" },
      { kind: "url", target: "https://sqlite.org/fts5.html", title: "SQLite FTS5 Extension" },
    ],
    updated: 1,
  },
];

/// like edit.rs `view`: per row, the extensions another row decides
function demoRuleView() {
  const winner = (ext: string) => demoEditRules.findIndex((r) => r.app && r.exts.includes(ext));
  return demoEditRules.map((r, i) => ({
    ...r,
    shadowed: r.exts.flatMap((ext) => {
      const by = winner(ext);
      return by >= 0 && by !== i ? [{ ext, by }] : [];
    }),
  }));
}
const demoEditApps = [
  { name: "Adobe Photoshop 2026", target: "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Adobe Photoshop 2026.lnk" },
  { name: "Paint", target: "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Paint.lnk" },
  { name: "Typora", target: "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Typora.lnk" },
];

const folders = [
  { id: 1, path: "C:\\Users\\dfine\\Documents\\projects", file_count: 1284 },
  { id: 2, path: "C:\\Users\\dfine\\Pictures\\screenshots", file_count: 411 },
];

const status = {
  version: pkg.version,
  // the selection-search chord ships with a default; the settings row shows
  // it and offers a reset only when the user changed it
  hotkey_selection: "Ctrl+Alt+Space",
  hotkey_selection_default: "Ctrl+Alt+Space",
  repo_count: 1778,
  file_count: 1695,
  folder_count: 2,
  bookmark_count: 128,
  history_count: 1515,
  clip_count: 42,
  clipboard_enabled: true,
  clip_retention_days: 30,
  clip_max_entries: 2000,
  app_aliases: "proxy = clash",
  app_folders: ["D:\\Portable"] as string[],
  video_count: 12,
  video_shot_count: 486,
  video_indexing_enabled: true,
  video_indexing: false,
  video_note: "",
  ffmpeg_status: "system",
  video_decode_threads: 2,
  video_hwaccel: false,
  index_threads: 4,
  cpu_cores: 8,
  mcp_enabled: false,
  mcp_status: "",
  mcp_url: "",
  mcp_command: "",
  watch_enabled: true,
  watch_status: "watching",
  watched_folders: 2,
  rescan_minutes: 30,
  max_file_mb: 16,
  hotkey: "Alt+Space",
  hf_endpoint: "https://huggingface.co",
  embedded_count: 1778,
  last_sync: new Date().toISOString(),
  username: "newdee",
  has_token: true,
  // ?welcome=1 opens on the first-start screen
  semantic: (new URLSearchParams(location.search).has("welcome") ? "undecided" : "on") as string,
  semantic_paused: false,
  image_semantic: true,
  model: "ready",
  image_model: "ready",
  models: {
    text: [
      { key: "e5-small", label: "Multilingual E5 Small", dim: 384, download_mb: 470, downloaded: false },
      { key: "e5-base-int8", label: "Multilingual E5 Base INT8", dim: 768, download_mb: 278, downloaded: true },
      { key: "e5-large-int8", label: "Multilingual E5 Large INT8", dim: 1024, download_mb: 561, downloaded: false },
    ],
    image: [
      { key: "siglip2-base-224-int8", label: "SigLIP 2 Base 224 INT8", dim: 768, download_mb: 377, downloaded: true },    ],
    text_selected: "e5-base-int8",
    image_selected: "siglip2-base-224-int8",
  },
  ocr_enabled: false,
  ocr_model: "pp-ocr-v4",
  ocr_status: "",
  ocr_pdf: false,
  term_notify: true,
  term_notified: "",
  // ?termday: the demo is on the first day of 寒露 (its couplet joins the tips)
  term_today: new URLSearchParams(location.search).has("termday")
    ? { term: "寒露", line: "秋阴不散霜飞晚，留得枯荷听雨声。", source: "唐·李商隐《宿骆氏亭寄怀崔雍崔衮》" }
    : null,
  // ?wayland=sway|hyprland|niri|gnome|kde, plus ,bound or ,failed: the
  // Settings note about the summon key on a Wayland desktop (#15)
  wayland_hotkey: demoWayland(new URLSearchParams(location.search).get("wayland")),
  syncing: false,
  local_indexing: false,
};

function demoWayland(param: string | null) {
  if (!param) return null;
  const [desktop, state] = param.split(",");
  const exe = "/home/you/Applications/magpie_0.5.5_amd64.AppImage";
  const sh =
    "dbus-send --session --print-reply --dest=com.dfine.magpie.SingleInstance /com/dfine/magpie/SingleInstance " +
    `org.SingleInstance.DBus.ExecuteCallback array:string:--toggle string: >/dev/null 2>&1 || exec ${exe} --toggle`;
  return {
    desktop,
    hotkey: "Alt+Space",
    registered: state === "bound",
    command: `sh -c "${sh}"`,
    snippet:
      desktop === "niri"
        ? `binds {\n    Alt+space allow-inhibiting=false { spawn "sh" "-c" "${sh}"; }\n}\n\nwindow-rule {\n    match app-id="^(magpie|com\\\\.dfine\\\\.magpie)$"\n    open-floating true\n}\n`
        : null,
    error: state === "failed" ? "swaymsg: Error: Unknown/invalid command" : null,
  };
}

const now = Math.floor(Date.now() / 1000);
const day = 86_400;

const repoHits = [
  { id: 1, full_name: "k4yt3x/video2x", description: "A machine learning-based video super resolution and frame interpolation framework.", language: "C++", stars: 21432, html_url: "https://github.com/k4yt3x/video2x", archived: false, pushed_at: new Date((now - 5 * day) * 1000).toISOString(), score: 0.09 },
  { id: 2, full_name: "Lightricks/LTX-Video", description: "Official repository for LTX-Video", language: "Python", stars: 11020, html_url: "https://github.com/Lightricks/LTX-Video", archived: false, pushed_at: new Date((now - 12 * day) * 1000).toISOString(), score: 0.08 },
  { id: 3, full_name: "OpenTalker/video-retalking", description: "[SIGGRAPH Asia 2022] VideoReTalking: Audio-based Lip Synchronization for Talking Head Video Editing", language: "Python", stars: 7310, html_url: "https://github.com/OpenTalker/video-retalking", archived: false, pushed_at: new Date((now - 400 * day) * 1000).toISOString(), score: 0.07 },
  { id: 4, full_name: "HKUDS/VideoRAG", description: "[KDD'2026] \"VideoRAG: Chat with Your Videos\"", language: "Python", stars: 3355, html_url: "https://github.com/HKUDS/VideoRAG", archived: false, pushed_at: new Date((now - 60 * day) * 1000).toISOString(), score: 0.07 },
  { id: 5, full_name: "abhiTronix/vidgear", description: "A High-performance cross-platform Video Processing Python framework powerpacked with unique tricks", language: "Python", stars: 3712, html_url: "https://github.com/abhiTronix/vidgear", archived: false, pushed_at: new Date((now - 90 * day) * 1000).toISOString(), score: 0.06 },
  { id: 6, full_name: "williamyang1991/Rerender_A_Video", description: "[SIGGRAPH Asia 2023] Rerender A Video: Zero-Shot Text-Guided Video-to-Video Translation", language: "Jupyter Notebook", stars: 3020, html_url: "https://github.com/williamyang1991/Rerender_A_Video", archived: false, pushed_at: new Date((now - 700 * day) * 1000).toISOString(), score: 0.06 },
];

const fileHits = [
  { id: 1, path: "C:\\Users\\dfine\\Documents\\projects\\notes\\vector-search.md", name: "vector-search.md", ext: "md", size: 8210, mtime: now - day, score: 12.5, thumb: null, snippet: "brute-force dot product over L2-normalized \u0001vectors\u0002 stays under 15 ms \u2026" },
  { id: 2, path: "C:\\Users\\dfine\\Documents\\projects\\magpie\\core\\src\\search.rs", name: "search.rs", ext: "rs", size: 18944, mtime: now - 2 * 3600, score: 9.1, thumb: null, snippet: "fuse FTS and \u0001vector\u0002 candidates with reciprocal rank fusion \u2026" },
  { id: 3, path: "C:\\Users\\dfine\\Documents\\projects\\paper\\rag-survey.pdf", name: "rag-survey.pdf", ext: "pdf", size: 2843210, mtime: now - 6 * day, score: 7.8, thumb: null, snippet: "dense \u0001vector\u0002 retrieval consistently outperforms sparse baselines when \u2026" },
  { id: 4, path: "C:\\Users\\dfine\\Documents\\projects\\slides\\launch-deck.pptx", name: "launch-deck.pptx", ext: "pptx", size: 5312876, mtime: now - 14 * day, score: 5.2, thumb: null, snippet: null },
];

const appHits = [
  { name: "Visual Studio Code", target: "C:\\ProgramData\\...\\Visual Studio Code.lnk", score: 0.9 },
];

const webHits = [
  { kind: "bookmark", id: 1, url: "https://tauri.app/v2/guides/", title: "Tauri v2 Guides", folder: "Dev/Tauri", browser: "chrome", browsers: ["chrome", "edge", "librewolf"], added_at: now - 30 * day, score: 0.12 },
  { kind: "history", id: 11, url: "https://docs.rs/rusqlite/latest/rusqlite/", title: "rusqlite - Rust", browser: "chrome", visit_count: 37, last_visit: now - 2 * 3600, score: 0.1 },
  { kind: "bookmark", id: 2, url: "https://sqlite.org/fts5.html", title: "SQLite FTS5 Extension", folder: "Dev/DB", browser: "edge", added_at: now - 90 * day, score: 0.09 },
  { kind: "history", id: 12, url: "https://github.com/newdee/magpie", title: "newdee/magpie: Spotlight-style local search", browser: "chrome", visit_count: 24, last_visit: now - 20 * 60, score: 0.09 },
  { kind: "history", id: 13, url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX", title: "onnx-community/siglip2-base-patch16-224-ONNX · Hugging Face", browser: "edge", visit_count: 9, last_visit: now - 3 * day, score: 0.07 },
];

// --- image-search fixtures: canvas-drawn abstract scenes (fictional data;
// keeps the demo free of binary assets). Used by the promo capture too. ---
function scenePng(draw: (c: CanvasRenderingContext2D, w: number, h: number) => void): string {
  const cv = document.createElement("canvas");
  cv.width = 640;
  cv.height = 400;
  const c = cv.getContext("2d")!;
  draw(c, 640, 400);
  return cv.toDataURL("image/jpeg", 0.92).split(",")[1];
}

const sunsetScene = (hue: number) => (c: CanvasRenderingContext2D, w: number, h: number) => {
  const sky = c.createLinearGradient(0, 0, 0, h * 0.72);
  sky.addColorStop(0, `hsl(${hue + 18} 62% 30%)`);
  sky.addColorStop(0.55, `hsl(${hue} 78% 52%)`);
  sky.addColorStop(1, `hsl(${hue - 14} 88% 64%)`);
  c.fillStyle = sky;
  c.fillRect(0, 0, w, h * 0.72);
  c.fillStyle = `hsl(${hue - 6} 92% 78%)`;
  c.beginPath();
  c.arc(w * 0.62, h * 0.56, 46, 0, Math.PI * 2);
  c.fill();
  const sea = c.createLinearGradient(0, h * 0.72, 0, h);
  sea.addColorStop(0, `hsl(${hue - 30} 45% 34%)`);
  sea.addColorStop(1, `hsl(${hue - 40} 40% 18%)`);
  c.fillStyle = sea;
  c.fillRect(0, h * 0.72, w, h * 0.28);
  c.fillStyle = "rgba(255,255,255,0.25)";
  for (let i = 0; i < 9; i++) c.fillRect(w * 0.5 + (i % 3) * 28 - 20, h * 0.74 + i * 9, 60 - i * 4, 2);
};

const mountainScene = (c: CanvasRenderingContext2D, w: number, h: number) => {
  const sky = c.createLinearGradient(0, 0, 0, h);
  sky.addColorStop(0, "hsl(215 45% 22%)");
  sky.addColorStop(1, "hsl(28 70% 60%)");
  c.fillStyle = sky;
  c.fillRect(0, 0, w, h);
  c.fillStyle = "hsl(230 25% 16%)";
  c.beginPath();
  c.moveTo(0, h);
  c.lineTo(w * 0.22, h * 0.34);
  c.lineTo(w * 0.46, h);
  c.fill();
  c.fillStyle = "hsl(228 22% 22%)";
  c.beginPath();
  c.moveTo(w * 0.3, h);
  c.lineTo(w * 0.62, h * 0.22);
  c.lineTo(w * 0.95, h);
  c.fill();
  c.fillStyle = "rgba(255,255,255,0.85)";
  c.beginPath();
  c.moveTo(w * 0.56, h * 0.34);
  c.lineTo(w * 0.62, h * 0.22);
  c.lineTo(w * 0.68, h * 0.34);
  c.lineTo(w * 0.62, h * 0.4);
  c.fill();
};

const cityScene = (c: CanvasRenderingContext2D, w: number, h: number) => {
  c.fillStyle = "hsl(250 30% 12%)";
  c.fillRect(0, 0, w, h);
  for (let i = 0; i < 14; i++) {
    const bw = 34 + ((i * 17) % 30);
    const bh = h * (0.3 + ((i * 29) % 50) / 100);
    c.fillStyle = `hsl(${248 - (i % 4) * 6} 25% ${15 + (i % 3) * 4}%)`;
    c.fillRect(i * 46, h - bh, bw, bh);
    c.fillStyle = "hsl(45 90% 62%)";
    for (let win = 0; win < 8; win++) {
      if ((i * 13 + win * 7) % 3 === 0)
        c.fillRect(i * 46 + 6 + (win % 2) * 14, h - bh + 10 + Math.floor(win / 2) * 18, 7, 9);
    }
  }
};

// OCR fixtures: a Windows-style error dialog and a talk slide — the shapes
// screenshots and recorded meetings actually take
const errorDialogScene = (c: CanvasRenderingContext2D, w: number, h: number) => {
  c.fillStyle = "hsl(220 15% 14%)";
  c.fillRect(0, 0, w, h);
  // dialog box
  c.fillStyle = "hsl(220 12% 24%)";
  c.fillRect(w * 0.14, h * 0.2, w * 0.72, h * 0.56);
  c.fillStyle = "hsl(220 12% 30%)";
  c.fillRect(w * 0.14, h * 0.2, w * 0.72, h * 0.1);
  // red error badge
  c.fillStyle = "hsl(0 70% 52%)";
  c.beginPath();
  c.arc(w * 0.24, h * 0.45, 22, 0, Math.PI * 2);
  c.fill();
  c.strokeStyle = "#fff";
  c.lineWidth = 5;
  c.beginPath();
  c.moveTo(w * 0.24 - 9, h * 0.45 - 9); c.lineTo(w * 0.24 + 9, h * 0.45 + 9);
  c.moveTo(w * 0.24 + 9, h * 0.45 - 9); c.lineTo(w * 0.24 - 9, h * 0.45 + 9);
  c.stroke();
  // text lines
  c.fillStyle = "rgba(255,255,255,0.75)";
  c.fillRect(w * 0.32, h * 0.38, w * 0.42, 8);
  c.fillRect(w * 0.32, h * 0.46, w * 0.34, 8);
  c.fillStyle = "rgba(255,255,255,0.4)";
  c.fillRect(w * 0.32, h * 0.56, w * 0.28, 7);
  // OK button
  c.fillStyle = "hsl(215 60% 45%)";
  c.fillRect(w * 0.62, h * 0.64, w * 0.16, h * 0.08);
};

const slideScene = (c: CanvasRenderingContext2D, w: number, h: number) => {
  c.fillStyle = "hsl(226 40% 14%)";
  c.fillRect(0, 0, w, h);
  c.fillStyle = "hsl(38 90% 58%)";
  c.fillRect(w * 0.08, h * 0.14, w * 0.05, h * 0.18);
  c.fillStyle = "rgba(255,255,255,0.9)";
  c.fillRect(w * 0.18, h * 0.16, w * 0.5, 14);
  c.fillStyle = "rgba(255,255,255,0.5)";
  for (let i = 0; i < 4; i++) c.fillRect(w * 0.18, h * 0.4 + i * 34, w * (0.55 - i * 0.06), 9);
  c.strokeStyle = "hsl(200 70% 55%)";
  c.lineWidth = 8;
  c.beginPath();
  c.arc(w * 0.82, h * 0.62, 46, 0, Math.PI * 1.4);
  c.stroke();
};

// text-in-image hits (OCR): exact substrings from screenshots and video frames
const ocrFileHit = { kind: "file", id: 105, path: "C:\\Users\\dfine\\Pictures\\screenshots\\deploy-error.png", name: "deploy-error.png", ext: "png", size: 182_330, mtime: now - 3 * day, score: 11.2, thumb: scenePng(errorDialogScene), snippet: "Error \u00010x80070005\u0002: Access is denied. Retry the deployment with elevated \u2026" };
const ocrVideoHit = { kind: "video", id: 203, shot_id: 3400, path: "C:\\Users\\dfine\\Documents\\projects\\clips\\arch-review-talk.mp4", name: "arch-review-talk.mp4", start_ms: 725_000, end_ms: 744_000, ts_ms: 733_000, thumb: scenePng(slideScene), duration_ms: 2_710_000, score: 0.91 };

const queryImageB64 = scenePng(sunsetScene(28));
const imageHits = [
  { kind: "file", id: 101, path: "C:\\Users\\dfine\\Pictures\\screenshots\\sunset-cliff.jpg", name: "sunset-cliff.jpg", ext: "jpg", size: 482133, mtime: now - 12 * day, score: 0.94, thumb: scenePng(sunsetScene(24)), snippet: null },
  { kind: "video", id: 201, shot_id: 3101, path: "C:\\Users\\dfine\\Documents\\projects\\clips\\drone-coast.mp4", name: "drone-coast.mp4", start_ms: 204_000, end_ms: 221_500, ts_ms: 212_000, thumb: scenePng(sunsetScene(12)), duration_ms: 754_000, score: 0.89 },
  { kind: "file", id: 102, path: "C:\\Users\\dfine\\Pictures\\screenshots\\harbor-dusk.jpg", name: "harbor-dusk.jpg", ext: "jpg", size: 391002, mtime: now - 40 * day, score: 0.87, thumb: scenePng(sunsetScene(0)), snippet: null },
  { kind: "file", id: 103, path: "C:\\Users\\dfine\\Pictures\\screenshots\\alps-morning.jpg", name: "alps-morning.jpg", ext: "jpg", size: 512908, mtime: now - 90 * day, score: 0.79, thumb: scenePng(mountainScene), snippet: null },
  { kind: "file", id: 104, path: "C:\\Users\\dfine\\Pictures\\screenshots\\night-skyline.jpg", name: "night-skyline.jpg", ext: "jpg", size: 355670, mtime: now - 150 * day, score: 0.71, thumb: scenePng(cityScene), snippet: null },
];

// promo capture hook: simulate pasting an image so the palette enters the
// image-similarity state without a native clipboard
(window as unknown as { __demoPasteImage?: () => Promise<void> }).__demoPasteImage = async () => {
  const cv = document.createElement("canvas");
  cv.width = 640;
  cv.height = 400;
  sunsetScene(28)(cv.getContext("2d")!, 640, 400);
  const blob: Blob = await new Promise((r) => cv.toBlob((b) => r(b!), "image/jpeg", 0.92));
  const file = new File([blob], "sunset.jpg", { type: "image/jpeg" });
  const dt = new DataTransfer();
  dt.items.add(file);
  window.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt }));
};

// a test plays the backend's side of putting the palette away and summoning
// it ("palette-hidden" / "palette-shown") or of a selection search; the
// page's listeners are real
(window as unknown as { __demoEmit?: (name: string, payload?: unknown) => Promise<void> }).__demoEmit = (
  name,
  payload,
) => emit(name, payload);

// a key assembled at run time (no key-shaped literal in the repo); masked the
// way core/src/secrets.rs masks it
const demoKey = "sk-proj-" + "Xy9zQw3e".repeat(4);
const clipHits = [
  { id: 7, content: `OPENAI_API_KEY=${demoKey}`, first_copied: now - 60, last_copied: now - 60, copy_count: 1, clip_kind: "text", thumb: null, width: null, height: null, pinned: false, score: 0, masked: "OPENAI_API_KEY=sk-pro****9zQw3e" as string | null },
  { id: 6, content: "", first_copied: now - 120, last_copied: now - 120, copy_count: 1, clip_kind: "image", thumb: scenePng(mountainScene), width: 1600, height: 1000, pinned: false, score: 0, masked: null },
  { id: 1, content: "cargo build --release -p magpie", first_copied: now - 300, last_copied: now - 300, copy_count: 1, clip_kind: "text", thumb: null, width: null, height: null, pinned: false, score: 0, masked: null },
  { id: 2, content: "https://github.com/newdee/magpie/releases/latest", first_copied: now - 3600, last_copied: now - 1200, copy_count: 3, clip_kind: "text", thumb: null, width: null, height: null, pinned: false, score: 0, masked: null },
  { id: 3, content: "SELECT rowid FROM files_fts WHERE files_fts MATCH ?1\nORDER BY bm25(files_fts, 8.0, 4.0, 4.0, 1.0)\nLIMIT 30", first_copied: now - 2 * 3600, last_copied: now - 2 * 3600, copy_count: 1, clip_kind: "text", thumb: null, width: null, height: null, pinned: false, score: 0, masked: null },
  { id: 4, content: "ffmpeg -i input.mp4 -c:v libx264 -crf 20 out.mp4", first_copied: now - day, last_copied: now - 5 * 3600, copy_count: 2, clip_kind: "text", thumb: null, width: null, height: null, pinned: false, score: 0, masked: null },
  { id: 5, content: "release-notes@plumeworks.example", first_copied: now - 2 * day, last_copied: now - 2 * day, copy_count: 1, clip_kind: "text", thumb: null, width: null, height: null, pinned: false, score: 0, masked: null },
];

// the demo's MCP server: a fixed port and a token that "rotates" between two
// values, so the settings row can be driven end to end without a listener
let mcpToken = "demo0000000000000000000000000000000000000000000000000000000000a1";
const mcpCommand = () =>
  `claude mcp add --transport http magpie http://127.0.0.1:51999/mcp --header "Authorization: Bearer ${mcpToken}"`;

// launch at login, as the OS would report it
let autostart = false;
const browserIconSvg =
  "data:image/svg+xml;base64," +
  btoa(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="26" fill="#3b82f6"/><g fill="none" stroke="#fff" stroke-width="3"><circle cx="32" cy="32" r="26"/><ellipse cx="32" cy="32" rx="11" ry="26"/><path d="M6 32h52M10 19h44M10 45h44"/></g></svg>',
  );
const appIconSvg =
  "data:image/svg+xml;base64," +
  btoa(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="4" y="4" width="56" height="56" rx="14" fill="#2f80ed"/><path d="M42 14 24 30l-8-6-4 3 8 7-8 7 4 3 8-6 18 16 8-4V18z" fill="#fff"/></svg>',
  );

mockIPC((cmd, args) => {
  const q = (args as { query?: string })?.query ?? "";
  switch (cmd) {
    // which summons the page said it had painted (#10), and the source tab on
    // screen at that moment, for a test to read
    case "palette_painted": {
      const w = window as unknown as { __demoPainted?: { seq: unknown; tab: number }[] };
      const tab = [...document.querySelectorAll(".tab-group > button.source")].findIndex((b) =>
        b.classList.contains("active"),
      );
      (w.__demoPainted ??= []).push({ seq: (args as { seq?: unknown })?.seq, tab });
      return null;
    }
    case "get_status":
      // fresh object each call: the real backend returns new JSON every
      // time, and React's setState skips re-rendering on a same-reference
      // value — returning `status` itself froze toggle UI in the demo
      return { ...status };
    case "list_folders":
      return folders;
    case "web_details": {
      // the local facts about an address: one bookmarked and often read,
      // with the summary Firefox keeps; anything else just its site
      const url = (args as { url: string }).url;
      const host = (() => {
        try {
          return new URL(url).hostname.replace(/^www\./, "");
        } catch {
          return "";
        }
      })();
      const rich = /rust-lang|tokio|github/.test(url);
      return {
        host,
        bookmarks: rich ? [{ browser: "Firefox", folder: "Reading/Rust", added_at: 1_694_000_000 }] : [],
        visits: rich ? 37 : 2,
        first_visit: rich ? 1_662_000_000 : 1_756_000_000,
        last_visit: Math.floor(Date.now() / 1000) - 3 * 86_400,
        description: rich ? "The official guide: ownership, borrowing, lifetimes and the rest, chapter by chapter." : null,
      };
    }
    case "app_choices":
      return demoEditApps;
    case "get_edit_rules":
      return demoRuleView();
    case "set_edit_rules": {
      // tidied like the backend: lower case, no dots, each once
      const rules = (args as { rules: { exts: string[]; app: string }[] }).rules;
      demoEditRules = rules.map((r) => ({
        exts: [
          ...new Set(
            r.exts
              .join(",")
              .split(/[,，\s]+/)
              .map((e) => e.trim().replace(/^\.+/, "").toLowerCase())
              .filter((e) => /^[\p{L}\p{N}]+$/u.test(e)),
          ),
        ],
        app: r.app,
      }));
      return demoRuleView();
    }
    case "edit_file": {
      const path = (args as { path: string }).path;
      const ext = /\.([^.\\/]+)$/.exec(path)?.[1]?.toLowerCase();
      const app = demoEditRules.find((r) => r.app && ext && r.exts.includes(ext))?.app;
      return app ? `dry run: ${app} "${path}"` : `dry run: edit ${path}`;
    }
    case "file_origin":
      // downloaded PDFs say where they came from
      return /\.pdf$/i.test((args as { path?: string })?.path ?? "")
        ? { host: "arxiv.org", page: "https://arxiv.org/abs/2401.00001" }
        : null;
    case "common_places": {
      // "Add common places": one of each state, against the demo folders
      const added = (p: string) => folders.some((f) => f.path === p);
      const row = (kind: string, path: string, files: number, more = false) => ({
        kind,
        path,
        state: added(path) ? "added" : "new",
        files,
        more,
      });
      return [
        row("downloads", "C:\\Users\\dfine\\Downloads", 50000, true),
        row("desktop", "C:\\Users\\dfine\\Desktop", 37),
        { ...row("screenshots", "C:\\Users\\dfine\\Pictures\\screenshots", 411), state: "added" },
        row("wechat", "C:\\Users\\dfine\\Documents\\xwechat_files\\wxid_demo_1a2b\\msg\\file", 1306),
        row("qq", "C:\\Users\\dfine\\Documents\\Tencent Files\\10001\\nt_qq\\nt_data\\File", 62),
      ];
    }
    case "add_folder":
    case "add_folders": {
      const a = args as { path?: string; paths?: string[] };
      for (const path of a.paths ?? (a.path ? [a.path] : [])) {
        if (!folders.some((f) => f.path === path)) {
          folders.push({ id: Math.max(0, ...folders.map((f) => f.id)) + 1, path, file_count: 0 });
        }
      }
      return cmd === "add_folders" ? [[...folders], []] : [...folders];
    }
    case "remove_folder": {
      // remove for real, like the backend, so the settings page can be driven
      // down to an empty list (status.folder_count stays stale on purpose:
      // that is the timing the real app has right after a removal)
      const gone = (args as { folderId?: number })?.folderId;
      const i = folders.findIndex((f) => f.id === gone);
      if (i >= 0) folders.splice(i, 1);
      // a fresh array, as the backend returns one: the same reference would
      // make React skip the re-render and the list would look unchanged
      return [...folders];
    }
      return folders;
    case "search_stars":
      return q ? repoHits : [];
    case "search_apps": {
      // prefix-narrowing like the real matcher: "v"/"vs"/"vsc" hit VS Code,
      // longer unrelated queries drop the app row
      const ql = q.toLowerCase();
      return ql && ("visual studio code".startsWith(ql) || "vscode".startsWith(ql))
        ? appHits
        : [];
    }
    case "search_local": {
      if ((args as { scope?: string })?.scope === "folders") {
        // by name, as dir_search.rs ranks: whole name, prefix, anywhere;
        // then the folder holding more files
        const ql = q.trim().toLowerCase();
        if (!ql) return [];
        const rank = (n: string) => (n === ql ? 3 : n.startsWith(ql) ? 2 : n.includes(ql) ? 1 : 0);
        return demoDirs
          .map((d) => ({ ...d, name: d.path.split("\\").pop() ?? d.path }))
          .map((d) => ({ d, r: rank(d.name.toLowerCase()) }))
          .filter((x) => x.r > 0)
          .sort((a, b) => b.r - a.r || b.d.files - a.d.files || a.d.path.length - b.d.path.length)
          .map(({ d, r }) => ({ kind: "folder", path: d.path, name: d.name, files: d.files, score: r / 3 }));
      }
      if ((args as { scope?: string })?.scope === "videos") {
        if (q.toLowerCase().includes("retry")) return [ocrVideoHit]; // OCR text -> shot
        return q
          ? [
              imageHits[1], // the drone-coast shot hit
              { kind: "video", id: 202, shot_id: 0, path: "C:\\Users\\dfine\\Documents\\projects\\clips\\team-standup-recording.mp4", name: "team-standup-recording.mp4", start_ms: 0, end_ms: 0, ts_ms: 0, thumb: null, duration_ms: 1_922_000, score: 0.02 },
            ]
          : [];
      }
      const ql = q.toLowerCase();
      if (ql.includes("0x800")) return [ocrFileHit]; // OCR text inside a screenshot
      return ql && ("vector search".startsWith(ql) || ql.includes("vector"))
        ? fileHits.map((f) => ({ kind: "file", ...f }))
        : [];
    }
    // script commands: one example, matched by its keyword or its title
    case "search_scripts": {
      const q = String((args as { query?: string }).query ?? "").trimStart();
      const ql = q.toLowerCase();
      const hello = {
        path: "C:\\Users\\dfine\\AppData\\Roaming\\com.dfine.magpie\\scripts\\hello.ps1",
        title: "Hello",
        mode: "fullOutput",
        package: null,
        description: "An example script command. Change it or delete it.",
        icon: null,
        keyword: "hello",
        args: [{ placeholder: "name", optional: true }],
        confirm: false,
        cwd: null,
        runner: "pwsh",
      };
      if (ql.startsWith("hello ")) return [{ ...hello, score: 0.99, given: [q.slice(6).trim()].filter(Boolean) }];
      return ql.length >= 2 && "hello".startsWith(ql) ? [{ ...hello, score: 0.9, given: [] }] : [];
    }
    case "run_script": {
      const name = (args as { given?: string[] }).given?.[0] || "world";
      return { ok: true, code: 0, stdout: `Hello, ${name}!\nToday is ${new Date().toISOString().slice(0, 10)}.\n`, stderr: "", timed_out: false };
    }
    case "scripts_folder":
      return { dir: "C:\\Users\\dfine\\AppData\\Roaming\\com.dfine.magpie\\scripts", custom: false, count: 1 };
    case "open_scripts_folder":
    case "set_scripts_folder":
      return null;
    // notes, in memory, by notes.rs's rules (newest last, as in the file)
    case "append_note": {
      const text = String((args as { text?: string }).text ?? "").trim();
      if (!text) throw new Error("empty note");
      demoNotes.push({ stamp: "2026-11-09 10:00", text: text.replace(/\s*\n\s*/g, " ") });
      return DEMO_NOTES_PATH;
    }
    case "search_notes": {
      const q = String((args as { query?: string }).query ?? "").trim().toLowerCase();
      if (q !== "note") return [];
      return demoNotes
        .map((n, i) => ({ ...n, line: i + 1, total: demoNotes.length, path: DEMO_NOTES_PATH, score: 0.95 }))
        .reverse()
        .slice(0, 20);
    }
    case "open_note_file":
      return null;
    // what the page put on the clipboard, for a test to read
    case "copy_clip": {
      const w = window as unknown as { __demoCopied?: string[] };
      (w.__demoCopied ??= []).push(String((args as { text?: string }).text ?? ""));
      return null;
    }
    // workspaces, in memory, by workspace.rs's rules
    case "list_workspaces":
      return [...demoWorkspaces].sort((a, b) => b.updated - a.updated);
    case "search_workspaces": {
      const q = String((args as { query?: string }).query ?? "").trim().toLowerCase();
      if (!q) return [];
      const all = [...demoWorkspaces].sort((a, b) => b.updated - a.updated);
      if (["ws", "workspace", "workspaces", "现场", "工作现场", "gzxc", "gongzuoxianchang"].includes(q)) return all.map((w) => ({ ...w, score: 0.95 }));
      return all
        .map((w) => {
          const n = w.name.toLowerCase();
          const score = n === q ? 1 : n.startsWith(q) ? 0.9 : n.includes(q) ? 0.7 : 0;
          return { ...w, score };
        })
        .filter((w) => w.score > 0)
        .sort((a, b) => b.score - a.score);
    }
    case "workspace_add": {
      const a = args as { name: string; item: { kind: string; target: string; title: string } };
      const name = a.name.split(/\s+/).filter(Boolean).join(" ").slice(0, 60);
      let w = demoWorkspaces.find((x) => x.name.toLowerCase() === name.toLowerCase());
      if (!w) {
        w = { name, items: [], updated: 0 };
        demoWorkspaces.push(w);
      }
      if (!w.items.some((i) => i.kind === a.item.kind && i.target === a.item.target)) w.items.push(a.item);
      w.updated = Date.now();
      return w;
    }
    case "workspace_remove_item": {
      const a = args as { name: string; kind: string; target: string };
      const w = demoWorkspaces.find((x) => x.name.toLowerCase() === a.name.toLowerCase());
      if (w) w.items = w.items.filter((i) => !(i.kind === a.kind && i.target === a.target));
      demoWorkspaces = demoWorkspaces.filter((x) => x.items.length > 0);
      return null;
    }
    case "workspace_delete": {
      const name = (args as { name: string }).name.toLowerCase();
      demoWorkspaces = demoWorkspaces.filter((x) => x.name.toLowerCase() !== name);
      return null;
    }
    case "open_workspace": {
      const name = (args as { name: string }).name.toLowerCase();
      const w = demoWorkspaces.find((x) => x.name.toLowerCase() === name);
      return w ? w.items.map((i) => `dry run: open ${i.kind} ${i.target}`) : [];
    }
    case "recall_today": {
      // the empty box's cards from long ago, by tab like recall_today: a
      // bookmark kept two years ago today (local, web), a repo starred 14
      // months ago (local, stars)
      const source = (args as { source?: string }).source;
      const bookmark = {
        kind: "bookmark",
        id: 3,
        url: "https://doc.rust-lang.org/book/",
        title: "The Rust Programming Language",
        folder: "Reading",
        browser: "firefox",
        added_at: now - 730 * day,
        score: 0,
        recall: { why: "anniversary", years: 2 },
      };
      const repo = { kind: "repo", ...repoHits[4], score: 0, recall: { why: "long_ago", months: 14 } };
      const out = [];
      if ((source === "local" || source === "web") && !demoRecallSkipped.has("bookmark")) out.push(bookmark);
      if ((source === "local" || source === "github-stars") && !demoRecallSkipped.has("repo")) out.push(repo);
      return out;
    }
    // pinned folders, in memory, by pins.rs's rules (no disk to check here)
    case "get_pinned_folders":
      return [...demoPins];
    case "set_pinned_folders": {
      const paths = (args as { paths: string[] }).paths.map((p) => p.trim()).filter(Boolean);
      const once = paths.filter((p, i) => paths.findIndex((q) => q.toLowerCase() === p.toLowerCase()) === i);
      if (once.length > 4) throw new Error("at most 4 pinned folders");
      demoPins = once;
      return [...demoPins];
    }
    case "pinned_rows":
      return demoPins.map((p) => ({ kind: "folder", path: p, name: p.split(/[\\/]/).filter(Boolean).pop() ?? p, score: 0, pinned: true }));
    case "open_folder": {
      const path = (args as { path: string }).path;
      if (!demoPins.includes(path) && !demoDirs.some((d) => d.path === path)) throw new Error("not a pinned or indexed folder");
      return `dry run: open folder ${path}`;
    }
    case "folder_files": {
      const path = (args as { path: string }).path;
      return fileHits
        .filter((f) => f.path.startsWith(`${path}\\`))
        .sort((a, b) => b.mtime - a.mtime)
        .map((f) => ({ path: f.path, name: f.name, mtime: f.mtime }));
    }
    case "today_line": {
      // the browser's own today; no Chinese calendar here rather than a made-up one
      const d = new Date();
      return { year: d.getFullYear(), month: d.getMonth() + 1, day: d.getDate(), weekday: ((d.getDay() + 6) % 7) + 1, lunar: null };
    }
    case "recall_skip":
      demoRecallSkipped.add((args as { kind: string }).kind);
      return null;
    case "recent_hits":
      // the empty-box "recent opens" list: a few file rows for the local tab
      return (args as { source?: string })?.source === "local"
        ? fileHits.slice(0, 3).map((f) => ({ kind: "file", ...f }))
        : [];
    case "search_by_image":
      return imageHits;
    case "get_preview": {
      const a = args as { kind?: string; id?: number };
      if (a.kind === "file" && (a.id ?? 0) > 100) {
        return { kind: "image", image: scenePng(sunsetScene(24)) };
      }
      if (a.kind === "file") {
        return {
          kind: "text",
          text: "# Vector search notes\n\nbrute-force dot product over L2-normalized vectors stays under 15 ms at tens of thousands of chunks — 100% recall, no ANN index to maintain.\n\nReciprocal rank fusion merges the FTS and vector candidate lists; each file ranks by its best chunk, so a sentence 100 pages deep still surfaces.\n\n## Follow-ups\n- benchmark sqlite-vec at 1M chunks\n- try int8 quantization for the resident store",
          clipped_head: false,
          clipped_tail: true,
        };
      }
      if (a.kind === "video") {
        return {
          kind: "shots",
          shots: Array.from({ length: 8 }, (_, i) => ({
            start_ms: i * 94_000,
            end_ms: (i + 1) * 94_000,
            ts_ms: i * 94_000 + 47_000,
            thumb: scenePng(i % 3 === 0 ? sunsetScene(20 + i) : i % 3 === 1 ? mountainScene : cityScene),
          })),
        };
      }
      if (a.kind === "repo") {
        return {
          kind: "repo",
          description: "A machine learning-based video super resolution and frame interpolation framework.",
          topics: JSON.stringify(["machine-learning", "video", "upscaling", "anime"]),
          homepage: null,
          starred_at: null,
          readme: "# video2x\n\nA lossless video/GIF/image upscaler achieved with waifu2x, Anime4K, SRMD and RealSR.\n\n## Features\n- Multi-driver support\n- Hardware acceleration\n- Cross-platform",
          readme_clipped: true,
        };
      }
      return { kind: "none" };
    }
    case "preview_thumb":
      return queryImageB64;
    case "search_web":
      // ?fuzzy=1: nothing shares a word, so a few hits come by meaning alone
      if (q && new URLSearchParams(location.search).has("fuzzy")) {
        return webHits.slice(0, 3).map((h) => ({ ...h, fuzzy: true }));
      }
      return q ? webHits : [];
    case "search_clips": {
      // recent list on an empty query; typed, the text clips that contain it,
      // or (none matching) the image clips, as the image model finds 山 in
      // a mountain photo
      const want = q.trim().toLowerCase();
      if (!want) return clipHits;
      const text = clipHits.filter((c) => c.clip_kind === "text" && (c.masked ?? c.content).toLowerCase().includes(want));
      return text.length ? text : clipHits.filter((c) => c.clip_kind === "image");
    }
    case "set_ocr": {
      const a = args as { enabled: boolean; model: string };
      status.ocr_enabled = a.enabled;
      status.ocr_model = a.model;
      status.ocr_status = a.enabled ? "ready" : "";
      return null;
    }
    case "toggle_pin_clip": {
      const id = (args as { clipId: number }).clipId;
      const hit = clipHits.find((c) => c.id === id) as { pinned: boolean } | undefined;
      if (hit) hit.pinned = !hit.pinned;
      return hit?.pinned ?? false;
    }
    case "calc_query": {
      // demo-only approximation of core::calc/transform (real logic in Rust)
      const q = (args as { query: string }).query.trim();
      const hex = /^#([0-9a-f]{6})$/i.exec(q);
      if (hex) {
        const n = parseInt(hex[1], 16);
        const [r, g, b] = [n >> 16, (n >> 8) & 255, n & 255];
        return { value: `${q.toLowerCase()}  ·  rgb(${r}, ${g}, ${b})`, alt: "color", swatch: q.toLowerCase() };
      }
      if (q === "uuid") return { value: "3f2c9a1e-8b4d-4e7a-9c21-d5f0a6b83e14", alt: "UUID v4", swatch: null };
      if (q === "大写 1234.56") return { value: "壹仟贰佰叁拾肆元伍角陆分", alt: "Chinese capitals" };
      if (q === "py 重庆") return { value: "chóng qìng", alt: "pinyin" };
      // 农历: as the backend answers on 2026-09-29
      if (q === "农历") return { value: "农历丙午年八月十九", alt: "马年 · 秋分第 7 天 · 下个节气寒露 10月8日（还有 9 天）", badge: "calendar" };
      if (q === "农历 中秋") return { value: "2027年9月15日 周三", alt: "中秋节 · 农历丁未年八月十五 · 还有 351 天", badge: "calendar" };
      if (q === "节气") return { value: "寒露 2026年10月8日 周四", alt: "下个节气 · 还有 9 天 · 现在是秋分第 7 天", badge: "calendar" };
      if (q === "sys") return { value: "CPU 12% · memory 9.8 of 32 GB · C: 120 GB free of 476 GB", alt: "system" };
      if (q === "timer 25m 开会") return { value: "开会", alt: "timer 25:00", timer: 1500 };
      if (q.startsWith("qr ")) {
        // a stand-in picture (a 2x2 checker PNG), shown pixelated like a real code
        const png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAAAAABX3VL4AAAADklEQVR4nGNgYGBgAAAABQABXvMqGgAAAABJRU5ErkJggg==";
        return { value: q.slice(3), alt: `QR code · ${q.length - 3} chars`, swatch: null, image: png };
      }
      // typed paths: a folder opens, a file is shown in its folder
      if (/^(D:\\Projects|~\/Downloads)$/i.test(q)) return { value: q, alt: "open folder", action: `open:${q}` };
      if (q === "~/Downloads/invoice-2026-09.pdf") return { value: q, alt: "show file in folder", action: `open:${q}` };
      // volume: a stand-in output device at demoVolume
      const speaker = (v: typeof demoVolume) => `${v.muted ? "🔇" : "🔊"} ${v.level}%`;
      const vol = /^(?:vol|volume|音量)(?:\s+([+-]?)(\d{1,3})%?)?$/i.exec(q);
      if (vol) {
        if (!vol[2]) return { value: speaker(demoVolume), alt: "volume" };
        // ?slowcalc: "vol 4" answers late, as a slow device or path can
        if (q === "vol 4" && new URLSearchParams(location.search).has("slowcalc")) {
          const late = { value: `${speaker(demoVolume)} → 4%`, alt: "set volume", action: "volume:4" };
          return new Promise((r) => setTimeout(() => r(late), 800));
        }
        const n = Number(vol[2]);
        const to = vol[1] === "+" ? demoVolume.level + n : vol[1] === "-" ? demoVolume.level - n : n;
        if (!vol[1] && n > 100) return null;
        const t = Math.max(0, Math.min(100, to));
        return { value: `${speaker(demoVolume)} → ${t}%`, alt: "set volume", action: `volume:${t}` };
      }
      const mute = /^(mute|静音|unmute|取消静音)$/i.exec(q);
      if (mute) {
        const on = /^(mute|静音)$/i.test(q);
        if (demoVolume.muted === on) return { value: speaker(demoVolume), alt: on ? "already muted" : "not muted" };
        return { value: `${speaker(demoVolume)} → ${speaker({ ...demoVolume, muted: on })}`, alt: on ? "mute" : "unmute", action: `mute:${on}` };
      }
      if (q.startsWith("json {") && !q.endsWith("}")) {
        return { value: "line 1 column 9: EOF while parsing an object", alt: "not valid JSON", swatch: null, error: true };
      }
      if (!/^[\d\s.+\-*/%^()]+$/.test(q) || !/[+*/%^]/.test(q)) return null;
      try {
        const v = Function(`"use strict";return (${q.replace(/\^/g, "**")})`)();
        return Number.isFinite(v) ? { value: String(v), alt: null } : null;
      } catch {
        return null;
      }
    }
    case "set_index_threads": {
      status.index_threads = (args as { threads: number }).threads;
      return null;
    }
    case "set_mcp": {
      const on = (args as { enabled: boolean }).enabled;
      status.mcp_enabled = on;
      status.mcp_status = on ? "listening" : "";
      status.mcp_url = on ? "http://127.0.0.1:51999/mcp" : "";
      status.mcp_command = on ? mcpCommand() : "";
      return null;
    }
    case "rotate_mcp_token": {
      mcpToken = mcpToken.endsWith("a1")
        ? "demo0000000000000000000000000000000000000000000000000000000000b2"
        : "demo0000000000000000000000000000000000000000000000000000000000a1";
      if (status.mcp_enabled) status.mcp_command = mcpCommand();
      return null;
    }
    case "set_watch": {
      const on = (args as { enabled: boolean }).enabled;
      status.watch_enabled = on;
      status.watch_status = on ? "watching" : "";
      status.watched_folders = on ? 2 : 0;
      return null;
    }
    case "set_rescan_minutes": {
      status.rescan_minutes = (args as { minutes: number }).minutes;
      return null;
    }
    case "set_ocr_pdf": {
      status.ocr_pdf = (args as { enabled: boolean }).enabled;
      return null;
    }
    case "set_term_notify": {
      status.term_notify = (args as { enabled: boolean }).enabled;
      if (!status.term_notify) status.term_today = null;
      return null;
    }
    case "take_launch_request":
      return null;
    case "get_autostart":
      return autostart;
    case "set_autostart": {
      autostart = (args as { on: boolean }).on;
      return null;
    }
    case "search_commands": {
      // a small stand-in for the backend matcher: prefix of an English name
      const ql = q.toLowerCase();
      const table: [string, string[], boolean][] = [
        ["lock", ["lock screen", "锁屏"], false],
        ["sleep", ["sleep", "睡眠"], false],
        ["restart", ["restart", "reboot", "重启"], true],
        ["shutdown", ["shut down", "shutdown", "关机"], true],
        ["empty_trash", ["empty trash", "trash", "清空回收站"], true],
        ["dark_mode", ["toggle dark mode", "dark mode", "深色模式"], false],
        ["settings_wifi", ["wifi", "wlan", "无线网络"], false],
        ["settings_bluetooth", ["bluetooth", "蓝牙"], false],
        ["settings_display", ["display", "resolution", "显示器", "分辨率"], false],
        ["settings_sound", ["sound", "audio", "声音"], false],
        ["settings_apps", ["uninstall", "卸载"], false],
        ["settings_storage", ["storage", "disk space", "存储"], false],
      ];
      return ql.length < 2
        ? []
        : table
            .filter(([, names]) => names.some((n) => n.startsWith(ql)))
            .map(([id, , destructive]) => ({ id, destructive, score: id.startsWith("settings_") ? 0.85 : 0.9 }));
    }
    case "top_processes": {
      // ?top: memory by default, cpu when asked; totals by name like the backend
      const byCpu = (args as { by?: string }).by === "cpu";
      const rows = [
        { pid: 4312, name: "chrome.exe", memory: 412_000_000, cpu: 6.2, exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", group: { count: 23, memory: 2_140_000_000 } },
        { pid: 7788, name: "Code.exe", memory: 356_000_000, cpu: 3.1, exe: "C:\\Users\\dfine\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe", group: { count: 9, memory: 1_020_000_000 } },
        { pid: 9920, name: "WeChat.exe", memory: 298_000_000, cpu: 0.4, exe: "C:\\Program Files\\Tencent\\WeChat\\WeChat.exe" },
        { pid: 18244, name: "node.exe", memory: 142_000_000, cpu: 12.8, exe: "C:\\Program Files\\nodejs\\node.exe" },
      ];
      // like the backend: a CPU share only when ranking by CPU
      return byCpu ? [...rows].sort((a, b) => b.cpu - a.cpu) : rows.map(({ cpu: _, ...r }) => r);
    }
    case "run_action": {
      const a = String((args as { action?: string }).action ?? "");
      if (a.startsWith("volume:")) {
        demoVolume.level = Number(a.slice(7));
        return `dry run: volume ${demoVolume.level}%`;
      }
      if (a.startsWith("mute:")) {
        demoVolume.muted = a === "mute:true";
        return `dry run: mute ${demoVolume.muted}`;
      }
      return "dry run";
    }
    case "list_processes": {
      const procs = [
        { pid: 4312, name: "chrome.exe", memory: 412_000_000, exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe" },
        { pid: 5120, name: "chrome.exe", memory: 188_000_000, exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe" },
        { pid: 7788, name: "Code.exe", memory: 356_000_000, exe: "C:\\Users\\dfine\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe" },
      ];
      const want = String((args as { query?: string }).query ?? "").toLowerCase();
      return procs.filter((p) => p.name.toLowerCase().includes(want));
    }
    case "run_system_command":
      return "dry run";
    case "pdf_markdown":
      return "# Vector search notes\n\nbrute-force dot product over normalized vectors…\n";
    case "save_pdf_markdown":
      return 52;
    case "end_process":
    case "open_path_default":
    case "reveal_app":
    case "run_app_as_admin":
      return null;
    case "recent_downloads": {
      const t = Math.floor(Date.now() / 1000);
      return [
        { kind: "file", id: -1, path: "C:\\Users\\me\\Downloads\\invoice-2026-09.pdf", name: "invoice-2026-09.pdf", ext: "pdf", size: 184_000, mtime: t - 120, score: 0, thumb: null, snippet: null },
        { kind: "file", id: -2, path: "C:\\Users\\me\\Downloads\\magpie_0.4.5_x64-setup.exe", name: "magpie_0.4.5_x64-setup.exe", ext: "exe", size: 9_400_000, mtime: t - 3600, score: 0, thumb: null, snippet: null },
      ];
    }
    case "clip_diff":
      return {
        value: " host: localhost\n-port: 3000\n+port: 8080\n timeout: 30",
        alt: "diff · 1 removed, 1 added",
        diff: [[" ", "host: localhost"], ["-", "port: 3000"], ["+", "port: 8080"], [" ", "timeout: 30"]],
      };
    case "list_timers":
      return demoTimers.map((x) => ({ ...x }));
    case "start_timer": {
      const a = args as { seconds: number; label: string };
      demoTimers.push({ id: demoTimers.length + 1, label: a.label, ends_at: Date.now() + a.seconds * 1000 });
      return demoTimers.length;
    }
    case "cancel_timer": {
      const id = (args as { id: number }).id;
      const i = demoTimers.findIndex((x) => x.id === id);
      if (i >= 0) demoTimers.splice(i, 1);
      return i >= 0;
    }
    case "save_clip_image":
      return 48_000;
    case "installed_editors":
      return [{ name: "Visual Studio Code", target: "code" }, { name: "Cursor", target: "cursor" }];
    case "list_port_processes":
      return (args as { port?: number })?.port === 3000
        ? [{ pid: 18244, name: "node.exe", memory: 142_000_000, exe: "C:\\Program Files\\nodejs\\node.exe", listen: "TCP 0.0.0.0:3000, TCP [::]:3000" }]
        : [];
    case "ocr_clipboard":
      return { value: "Error: ENOENT: no such file or directory, open 'config.yaml'\n    at Object.openSync (node:fs:596:3)", alt: "ocr" };
    case "open_in_terminal":
    case "open_in_editor":
    case "trash_path":
      return "";
    // the bin scope: a few deleted things, matched by name or origin
    case "search_bin":
    case "bin_count": {
      const now = Math.floor(Date.now() / 1000);
      const windows = /Windows/i.test(navigator.userAgent);
      const bin = [
        { id: "b1", name: "报价单-2026Q4.xlsx", original_dir: windows ? "C:\\Users\\demo\\Documents\\工作" : "/Users/demo/Documents/工作", deleted: now - 3600, size: 48213, is_dir: false, ext: "xlsx" },
        { id: "b2", name: "vector-search-notes.md", original_dir: windows ? "C:\\Users\\demo\\Notes" : "/Users/demo/Notes", deleted: now - 86400 * 2, size: 2210, is_dir: false, ext: "md" },
        { id: "b3", name: "旅行照片", original_dir: windows ? "D:\\Photos\\2025" : "/Volumes/Photos/2025", deleted: now - 86400 * 9, size: null, is_dir: true, ext: null },
        { id: "b4", name: "report-draft.docx", original_dir: null, deleted: now - 86400 * 30, size: 91822, is_dir: false, ext: "docx" },
      ];
      const ql = q.trim().toLowerCase();
      const hit = bin.filter((b) => !ql || `${b.original_dir ?? ""} ${b.name}`.toLowerCase().includes(ql));
      // macOS without Full Disk Access, for the card (set by the UI checks)
      if (localStorage.getItem("demo.binNoAccess") === "1") {
        return cmd === "bin_count" ? 0 : { no_access: true, hits: [] };
      }
      if (cmd === "bin_count") return ql ? hit.length : 0;
      return { no_access: false, hits: hit.map((b) => ({ ...b, kind: "bin" })) };
    }
    case "restore_bin":
      return { dry_run: "dry run: restore" };
    case "purge_bin":
      if ((args as { confirmed?: boolean })?.confirmed !== true) throw new Error("confirm first");
      return "dry run: purge";
    case "preview_bin":
      return { kind: "text", text: "（演示）回收站里的文件内容", clipped_head: false, clipped_tail: false };
    case "open_bin":
    case "open_full_disk_access_settings":
      return null;
    case "web_sources":
      return [
        { browser: "chrome", bookmarks: 86, history: 1204 },
        { browser: "edge", bookmarks: 30, history: 311 },
        { browser: "librewolf", bookmarks: 12, history: 0 },
      ];
    case "browser_icon":
      // installed browsers get a generic globe (not an app's icon, which read
      // as VS Code in the screenshots); LibreWolf shows its letter
      return (args as { browser?: string })?.browser === "librewolf" ? null : browserIconSvg;
    case "app_icon":
      // a stand-in app icon: the demo has no OS to ask. ?noicons=1 shows
      // what an app looks like before its icon is read (the monogram)
      return new URLSearchParams(location.search).has("noicons") ? null : appIconSvg;
    case "set_app_folder": {
      const a = args as { path: string; add: boolean };
      const list = status.app_folders.filter((p) => p !== a.path);
      status.app_folders = a.add ? [...list, a.path] : list;
      return status.app_folders;
    }
    case "set_semantic": {
      const on = (args as { enabled: boolean }).enabled;
      status.semantic = on ? "on" : "off";
      status.semantic_paused = false;
      status.model = on ? "ready" : "off";
      return null;
    }
    case "pause_semantic": {
      const pause = (args as { pause: boolean }).pause;
      status.semantic_paused = pause;
      status.model = pause ? "paused" : "ready";
      return null;
    }
    case "set_image_semantic":
      status.image_semantic = (args as { enabled: boolean }).enabled;
      status.image_model = status.image_semantic ? "ready" : "off";
      return null;
    case "pause_image_semantic":
      status.image_model = (args as { pause: boolean }).pause ? "paused" : "ready";
      return null;
    case "set_text_model":
      status.models.text_selected = (args as { key: string }).key;
      return null;
    case "set_image_model":
      status.models.image_selected = (args as { key: string }).key;
      return null;
    case "disconnect_github":
      status.has_token = false;
      status.username = "";
      return null;
    case "plugin:dialog|open":
      // a test picks what the folder dialog answers; otherwise it is cancelled
      return (window as unknown as { __demoDialogPick?: string }).__demoDialogPick ?? null;
    case "plugin:updater|check":
      // ?update=1 simulates a pending release (exercises the footer red dot)
      return new URLSearchParams(location.search).has("update")
        ? { rid: 1, available: true, currentVersion: status.version, version: "9.9.9" }
        : null;
    default:
      return null; // never throw: unknown commands are inert in the demo
  }
}, { shouldMockEvents: true });
