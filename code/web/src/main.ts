import { mount } from "svelte";
import "./stil/tokens.css";
import App from "./App.svelte";
import { registrieren } from "./lib/aktualisierung";

const ziel = document.getElementById("app");
if (!ziel) throw new Error("#app fehlt");

export default mount(App, { target: ziel });

// Version-pinning service worker (BA-10); production web builds only, never in native apps.
registrieren();
