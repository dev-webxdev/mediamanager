import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles.css";
import "./cinema.css";
import "./light.css";
import { initTheme } from "./theme";

initTheme();

async function start() {
  // Aperçu dans un navigateur classique (hors application) : données de démonstration
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    await (await import("./devMock")).installMock();
  }
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}
start();
