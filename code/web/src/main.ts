import { mount } from "svelte";
import "./stil/tokens.css";
import App from "./App.svelte";
import { registrieren } from "./lib/aktualisierung";

// `/datenschutz` (store listings, BA-14) is a separate page; unknown paths land in the SPA.
if (location.pathname.replace(/\/$/, "") === "/datenschutz") location.replace("/datenschutz.html");

const ziel = document.getElementById("app");
if (!ziel) throw new Error("#app fehlt");

export default mount(App, { target: ziel });

// Version-pinning service worker (BA-10); production web builds only, never in native apps.
registrieren();
