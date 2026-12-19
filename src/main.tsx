import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import PreviewWindow from "./PreviewWindow";

// browser demo mode: install the IPC mock before the app makes any calls
if (import.meta.env.VITE_DEMO) {
  await import("./demo-mock");
}

// the same page serves the palette and the preview pane's own window (#27);
// the demo has only the palette
const isPreview = !import.meta.env.VITE_DEMO && getCurrentWindow().label === "preview";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isPreview ? <PreviewWindow /> : <App />}</React.StrictMode>,
);
