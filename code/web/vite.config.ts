import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Unit tests only. The web client stays off for good (AU-47, FE-08): no build, no dev server.
export default defineConfig(() => {
  if (!process.env.VITEST) throw new Error("The web client is switched off for good (AU-47).");
  return {
    plugins: [svelte()],
    test: {
      environment: "node",
      include: ["src/**/*.test.ts"],
    },
  };
});
