import { mount } from "svelte";
import "./stil/tokens.css";
import "./stil/signale_1.css";
import "./stil/skelett_1.css";
import App from "./App.svelte";
import { registrieren } from "./lib/aktualisierung";

// `/datenschutz` (store listings, BA-14) and `/impressum` (BA-16) are separate pages; unknown paths land in the SPA.
const pfad = location.pathname.replace(/\/$/, "");
if (pfad === "/datenschutz" || pfad === "/impressum") location.replace(`${pfad}.html`);

const ziel = document.getElementById("app");
if (!ziel) throw new Error("#app fehlt");

export default mount(App, { target: ziel });

// Version-pinning service worker (BA-10); production web builds only, never in native apps.
registrieren();
