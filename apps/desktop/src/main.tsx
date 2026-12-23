import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import { SettingsWindow } from "./components/Settings";
import "./styles/theme.css";
import "./styles/star.css";
import "./store/settings";
import { isTauriRuntime } from "./lib/herdrClient";

// The same page runs the overlay and, in its own window, the full Settings.
const settings = isTauriRuntime() ? getCurrentWindow().label === "settings" : new URLSearchParams(location.search).has("settings");

if (settings) document.documentElement.classList.add("is-settings-window");
else if (!isTauriRuntime()) document.body.classList.add("preview-backdrop");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{settings ? <SettingsWindow /> : <App />}</React.StrictMode>,
);
