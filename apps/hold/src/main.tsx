import "@fontsource/geist/400.css";
import "@fontsource/geist/500.css";
import "@fontsource/geist/600.css";
import "@fontsource/geist-mono/400.css";
import "@fontsource/geist-mono/500.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { bootTheme } from "./lib/theme";
import { SettingsApp } from "./settings/SettingsApp";
import "./styles/tokens.css";
import "./styles/hold.css";
import "./styles/settings.css";
import "./styles/whats-new.css";
import "./styles/accent.css";

bootTheme();

/** Which window this page is: `index.html?window=settings` is the Settings window (lot 6), opened by Rust; anything else is the files window. */
const isSettingsWindow = new URLSearchParams(window.location.search).get("window") === "settings";

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(<StrictMode>{isSettingsWindow ? <SettingsApp /> : <App />}</StrictMode>);
}
