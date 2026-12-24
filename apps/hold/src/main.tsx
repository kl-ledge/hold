import "@fontsource/geist/400.css";
import "@fontsource/geist/500.css";
import "@fontsource/geist/600.css";
import "@fontsource/geist-mono/400.css";
import "@fontsource/geist-mono/500.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { bootTheme } from "./lib/theme";
import "./styles/tokens.css";
import "./styles/hold.css";

bootTheme();

/**
 * Which window this page is: `index.html?window=settings` is the Settings window (lot 6), opened by Rust; anything
 * else is the files window. The Settings window's view is dev-front's (PR 3's contract): until it is there, the
 * Settings window renders nothing rather than a second files window.
 */
const isSettingsWindow = new URLSearchParams(window.location.search).get("window") === "settings";

const root = document.getElementById("root");
if (root && !isSettingsWindow) {
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
