import { mount } from "svelte";
import "./stil/tokens.css";
import App from "./App.svelte";

const ziel = document.getElementById("app");
if (!ziel) throw new Error("#app fehlt");

export default mount(App, { target: ziel });

// Placeholder worker (BA-10 adds version pinning); only in production builds.
if (import.meta.env.PROD && "serviceWorker" in navigator) {
  void navigator.serviceWorker.register("/sw.js", { scope: "/" });
}
