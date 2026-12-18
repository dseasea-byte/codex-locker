import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { syncLanguageFromStorage } from "./lib/i18n";
import { invokeBackend, isTauriRuntime } from "./lib/platform";
import "./App.css";

syncLanguageFromStorage();

// Tell the Rust watchdog that the WebView actually rendered, and keep sending
// heartbeats so a later WebView crash can be detected and recovered from
// (for example a WebView2 GPU crash that would otherwise leave a blank window).
function startWebviewHealthReporting() {
  if (!isTauriRuntime()) return;

  const win = window as typeof window & { __codexLockerPing?: () => void };
  win.__codexLockerPing = () => {
    void invokeBackend("webview_heartbeat").catch(() => undefined);
  };

  void invokeBackend("report_webview_ready").catch(() => undefined);
  window.setInterval(() => {
    void invokeBackend("webview_heartbeat").catch(() => undefined);
  }, 3000);
}

startWebviewHealthReporting();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
