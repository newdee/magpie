// The preview pane's own window (#27, src-tauri/src/preview_window.rs).
//
// The palette's page owns the selection and everything fetched for it, and
// sends this page what to draw ("preview-model"); clicks go back to it
// ("preview-action"). This page fetches nothing itself.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { PreviewPane, type PreviewAction, type PreviewModel } from "./App";
import { auroraTokens, hourOfDay } from "./aurora";
import { setLang } from "./i18n";

/// How often the aurora theme's colours are renewed, as on the palette.
const AURORA_TICK_MS = 60_000;

const act = (a: PreviewAction) => void emitTo("main", "preview-action", a).catch(() => {});

export default function PreviewWindow() {
  const [model, setModel] = useState<PreviewModel | null>(null);
  // how many models have arrived, on the panel as data-models: lets a test
  // tell "never sent" from "sent and drawn" (T71)
  const [received, setReceived] = useState(0);

  useEffect(() => {
    document.documentElement.classList.add("preview-root");
    const subs = [
      listen<PreviewModel>("preview-model", (e) => {
        // the dictionary before the render that reads it
        setLang(e.payload.look.lang);
        setModel(e.payload);
        setReceived((n) => n + 1);
      }),
      // shown: on macOS the window stays transparent until this content has
      // painted (#10). Two frames: the first runs before the paint that
      // carries the content, the second after it.
      listen<number>("preview-shown", (e) => {
        const seq = typeof e.payload === "number" ? e.payload : 0;
        if (seq > 0) {
          requestAnimationFrame(() =>
            requestAnimationFrame(() => void invoke("palette_painted", { seq }).catch(() => {})),
          );
        }
      }),
    ];
    // listening now: content sent while this page loaded was missed
    void Promise.all(subs).then(() => emitTo("main", "preview-ready").catch(() => {}));
    return () => {
      subs.forEach((p) => p.then((un) => un()));
    };
  }, []);

  // the palette's theme and corners; "auto" leaves the system's to the CSS
  const theme = model?.look.theme;
  const radius = model?.look.radius ?? null;
  useEffect(() => {
    const root = document.documentElement;
    if (!theme || theme === "auto") delete root.dataset.theme;
    else root.dataset.theme = theme;
    if (radius) root.style.setProperty("--radius", radius);
    else root.style.removeProperty("--radius");
    if (theme !== "aurora") return;
    const tokens = Object.keys(auroraTokens(0));
    const paint = () => {
      for (const [k, v] of Object.entries(auroraTokens(hourOfDay(new Date())))) root.style.setProperty(k, v);
    };
    paint();
    const tick = window.setInterval(paint, AURORA_TICK_MS);
    return () => {
      window.clearInterval(tick);
      for (const k of tokens) root.style.removeProperty(k);
    };
  }, [theme, radius]);

  return (
    <div className="panel preview-window" data-models={received}>
      {model && (
        <PreviewPane
          hit={model.hit}
          data={model.data}
          query={model.query}
          clipText={model.clipText}
          revealed={model.revealed}
          onReveal={(id) => act({ kind: "reveal", id })}
          origin={model.origin}
          webInfo={model.webInfo}
          folderFiles={model.folderFiles}
          onOpenPage={(url) => act({ kind: "open-page", url })}
        />
      )}
    </div>
  );
}
