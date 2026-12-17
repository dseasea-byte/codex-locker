import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { syncLanguageFromStorage } from "./lib/i18n";
import "./App.css";

syncLanguageFromStorage();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
