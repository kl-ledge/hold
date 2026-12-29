import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  // A clip of « Quoi de neuf » keeps an address of its own, however small: the CSP refuses a data: one to a media.
  build: { assetsInlineLimit: (file) => (file.endsWith(".webm") ? false : undefined) },
  test: { setupFiles: ["./src/testSetup.ts"] },
  // 1421, so that Hold's dev server runs beside Berth's (1420).
  server: { port: 1421, strictPort: true },
});
