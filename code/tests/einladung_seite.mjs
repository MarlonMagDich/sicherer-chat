// FE-15: invitation page in Chromium against the built debug server. Usage (from code/):
//   node tests/einladung_seite.mjs [screenshot dir]
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import assert from "node:assert/strict";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const ziel = process.argv[2];
const port = 20000 + Math.floor(Math.random() * 20000);
const basis = `http://127.0.0.1:${port}`;
const CODE = "zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz";
const daten = mkdtempSync(`${tmpdir()}/einladung-`);
const server = spawn("target/debug/server", {
  env: { ...process.env, CHAT_ADRESSE: `127.0.0.1:${port}`, CHAT_DATEN: daten, CHAT_ATTESTIERUNG: "aus" },
  stdio: "ignore",
});
let browser;
try {
  for (let i = 0; ; i++) {
    if (await fetch(`${basis}/api/gesundheit`).then((r) => r.ok, () => false)) break;
    assert(i < 100, "server did not start");
    await new Promise((r) => setTimeout(r, 200));
  }
  browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
  const agenten = {
    iphone: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1",
    android: "Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 Chrome/140.0 Mobile Safari/537.36",
    rechner: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/140.0 Safari/537.36",
  };
  for (const [geraet, agent] of Object.entries(agenten)) {
    const p = await browser.newPage();
    const fehler = [], anfragen = [];
    p.on("console", (m) => m.type() === "error" && !m.location().url?.endsWith("/favicon.ico") && fehler.push(m.text()));
    p.on("pageerror", (e) => fehler.push(String(e)));
    p.on("request", (r) => anfragen.push(r.url().split("#")[0]));
    await p.setUserAgent(agent);
    await p.setViewport(geraet === "rechner" ? { width: 1280, height: 800 } : { width: 360, height: 740 });
    // A link sent before FE-15 ends on the invitation page with its code.
    await p.goto(`${basis}/#kontakt=${CODE}`);
    await p.waitForFunction(() => location.pathname === "/einladung" && !document.querySelector("#code-bereich")?.hidden);
    const lage = () => p.evaluate(() => {
      const da = (id) => document.getElementById(id).offsetParent !== null;
      return {
        code: document.getElementById("code").textContent, ohne: da("ohne-code"), iphone: da("iphone"), android: da("android"),
        oeffnen: da("oeffnen") ? document.getElementById("oeffnen").getAttribute("href") : null,
        breit: document.documentElement.scrollWidth > innerWidth,
      };
    });
    const l = await lage();
    assert.equal(l.code, CODE);
    assert.equal(l.ohne, false);
    assert.equal(l.breit, false, `${geraet}: overflow`);
    assert.deepEqual([l.iphone, l.android], [geraet !== "android", geraet !== "iphone"], geraet);
    // The code is only in links bound to our app: Android by package, iPhone by Universal Link.
    if (geraet === "rechner") {
      assert.equal(l.oeffnen, null);
      assert.equal(await p.evaluate((c) => [...document.links].some((a) => a.href.includes(c)), CODE), false, geraet);
    } else if (geraet === "android") {
      assert(l.oeffnen.startsWith(`intent://einladung/kontakt/${CODE}#Intent;scheme=mmdchat;package=de.marlonmagdich.chat;`));
    } else {
      const uebergabe = "https://chat-app.marlonmagdich.de/einladung";
      assert.equal(l.oeffnen, `${uebergabe}#kontakt=${CODE}`);
      assert.equal(await p.$eval("#app-fehlt", (e) => e.hidden), true);
      // Fallback without the app: the handoff host redirects back (its answer: server test
      // `zuordnung_der_apps`), the code is still there and was never part of a request.
      await p.setRequestInterception(true);
      p.on("request", (r) => r.url().startsWith(uebergabe)
        ? r.respond({ status: 307, headers: { location: `${basis}/einladung?app=fehlt` } })
        : r.continue());
      await Promise.all([p.waitForNavigation(), p.click("#oeffnen")]);
      assert.equal(await p.evaluate(() => location.search), "?app=fehlt");
      assert.equal((await lage()).code, CODE);
      assert.equal(await p.$eval("#app-fehlt", (e) => e.offsetParent !== null), true);
      assert.equal(anfragen.filter((u) => u === uebergabe).length, 1);
      anfragen.splice(anfragen.indexOf(uebergabe), 1);
    }
    if (ziel) await p.screenshot({ path: `${ziel}/einladung-${geraet}.png`, fullPage: true });
    // Without or with a broken code nothing of the fragment is shown.
    await p.goto(`${basis}/einladung#kontakt=<b>x</b>`);
    await p.reload();
    const leer = await lage();
    assert.deepEqual([leer.code, leer.ohne, leer.oeffnen], ["", true, null]);
    assert.deepEqual(fehler, [], geraet);
    for (const u of anfragen) assert(u.startsWith(basis) && !u.includes("zzzz"), `foreign or leaking request: ${u}`);
    await p.close();
  }
  console.log("Einladungsseite: ok");
} finally {
  await browser?.close();
  server.kill();
  rmSync(daten, { recursive: true, force: true });
}
