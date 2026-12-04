import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Strict CSP (no inline, no data: URIs): every asset is a separate, content-hashed file.
export default defineConfig({
  plugins: [svelte()],
  build: {
    target: "es2022",
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    rollupOptions: {
      // The service worker needs a stable URL (/sw.js, served with no-cache); all else is hashed.
      input: { index: "index.html", sw: "src/sw.ts" },
      output: {
        entryFileNames: (c) => (c.name === "sw" ? "sw.js" : "assets/[name].[hash].js"),
        chunkFileNames: "assets/[name].[hash].js",
        assetFileNames: "assets/[name].[hash][extname]",
      },
    },
  },
  // Crypto worker (src/kern/worker.ts): ES module, same content-hashed naming.
  worker: {
    format: "es",
    rollupOptions: {
      output: {
        entryFileNames: "assets/[name].[hash].js",
        chunkFileNames: "assets/[name].[hash].js",
        assetFileNames: "assets/[name].[hash][extname]",
      },
    },
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
