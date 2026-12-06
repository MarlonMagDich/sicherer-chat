import { defineConfig } from "vite";

// Service worker build (BA-10): one classic script `dist/sw.js` (stable URL, served no-cache),
// no module imports, so every browser can run it. Runs after the app build into the same dist.
export default defineConfig({
  publicDir: false,
  build: {
    target: "es2022",
    emptyOutDir: false,
    assetsInlineLimit: 0,
    copyPublicDir: false,
    rollupOptions: {
      input: { sw: "src/sw.ts" },
      // kern.js's default wasm URL uses import.meta.url (unused: sw.ts passes the bytes).
      onLog(stufe, log, weiter) {
        if (log.code !== "EMPTY_IMPORT_META") weiter(stufe, log);
      },
      output: {
        format: "iife",
        entryFileNames: "sw.js",
        assetFileNames: "assets/[name].[hash][extname]",
      },
    },
  },
});
