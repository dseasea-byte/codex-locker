import React from "react";
import ReactDOM from "react-dom/client";
import App, { type AppProps } from "./App";
import { getTauriWindow } from "./lib/tauriWindow";
import { syncLanguageFromStorage } from "./lib/i18n";
import { invokeBackend, isTauriRuntime } from "./lib/platform";
import "./App.css";

syncLanguageFromStorage();

// A running JS timer is not proof that React mounted. Only the committed
// application can acknowledge readiness or reply to a watchdog probe.
function MonitoredApp(props: AppProps) {
  React.useEffect(() => {
    if (!isTauriRuntime()) return;

    const win = window as typeof window & { __codexLockerPing?: () => void };
    const mounted = () => Boolean(document.getElementById("root")?.firstElementChild);
    let disposed = false;
    let ready = false;
    const signal = () => {
      if (disposed || !mounted()) return;
      if (ready) {
        void invokeBackend("webview_heartbeat").catch(() => undefined);
      } else {
        void invokeBackend("report_webview_ready").then(() => {
          ready = true;
        }).catch(() => undefined);
      }
    };
    win.__codexLockerPing = signal;
    signal();
    const timer = window.setInterval(signal, 3000);
    return () => {
      disposed = true;
      window.clearInterval(timer);
      if (win.__codexLockerPing === signal) delete win.__codexLockerPing;
    };
  }, []);
  return <App {...props} />;
}

async function mount() {
  let restoredWarmup: AppProps["restoredWarmup"];
  if (getTauriWindow()?.label.startsWith("main-recovery-")) {
    try {
      restoredWarmup = await invokeBackend("get_auto_warmup_config");
    } catch (error) {
      console.warn("Could not restore native warm-up settings:", error);
    }
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <MonitoredApp restoredWarmup={restoredWarmup} />
    </React.StrictMode>
  );
}

void mount();
