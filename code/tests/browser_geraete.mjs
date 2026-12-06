// Usage: start target/debug/server (CHAT_REGISTRIERUNG=offen, CHAT_WEB=web/dist), then
// node tests/browser_geraete.mjs http://127.0.0.1:<port> <screenshot dir>
// BA-09 T09: two browser contexts per viewport as two devices of one account: register on
// device 1, link device 2 by its QR code (image upload instead of the camera), device list,
// rename synced, message to a contact reaches both devices, remove device 2.
import { createRequire } from "node:module";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const [basis, ziel] = process.argv.slice(2);
const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
const bericht = { schritte: [], fehler: [], konsole: [], anfragen: [], ueberlauf: [], bilder: [] };
const PASS = "eine lange Passphrase 42";
const text = (t) => `::-p-text(${t})`;

async function seite(ctx, b, h, mobil) {
  const p = await ctx.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(m.text()));
  p.on("pageerror", (e) => bericht.konsole.push(String(e)));
  // A linking poll still in flight when the view closes is cancelled on purpose.
  p.on("requestfailed", (r) => (r.url().includes("/api/kopplung/") && r.failure()?.errorText === "net::ERR_ABORTED") ||
    bericht.anfragen.push(`${r.url()} ${r.failure()?.errorText}`));
  p.on("response", (r) => r.status() >= 400 && bericht.anfragen.push(`${r.status()} ${r.url()}`));
  // Push service host of a subscription (never the full endpoint, it is a capability).
  p.on("request", (r) => r.method() === "PUT" && r.url().endsWith("/api/push") &&
    (bericht.pushDienste ??= []).push(new URL(JSON.parse(r.postData()).ziel).host));
  p.setDefaultTimeout(20000);
  return p;
}
async function pruefen(p, name, b) {
  const w = await p.evaluate(() => document.documentElement.scrollWidth);
  if (w > b) bericht.ueberlauf.push(`${name}: ${w} > ${b}`);
  const datei = `${ziel}/${name}.png`;
  await p.screenshot({ path: datei });
  bericht.bilder.push(datei);
}
async function registrieren(p, name) {
  await p.goto(basis + "/");
  await p.locator(text("Konto erstellen")).click();
  await p.locator("#name").fill(name);
  await p.locator("#pass").fill(PASS);
  await p.locator("#pass2").fill(PASS);
  await p.locator('input[type="checkbox"]').click();
  await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
  await p.locator('button[type="submit"]').click();
  await p.waitForSelector("#chats-titel");
}
async function nav(p, wohin) {
  await p.locator(`nav ::-p-text(${wohin})`).click();
}
async function geraeteOeffnen(p) {
  await nav(p, "Einstellungen");
  for (let versuch = 1; ; versuch++) {
    await p.locator("button::-p-text(Geräte verwalten)").click();
    try {
      await p.waitForSelector("#geraete-titel", { timeout: 5000 });
      break;
    } catch (e) {
      // Diagnose a click that did not open the view: which element is under the button centre?
      (bericht.klickDiagnose ??= []).push(await p.evaluate(() => {
        const k = [...document.querySelectorAll("button")].find((b) => b.textContent.includes("Geräte verwalten"));
        const r = k?.getBoundingClientRect();
        const oben = r && document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
        return { r: r && [Math.round(r.y), Math.round(r.height)], oben: oben?.outerHTML.slice(0, 80), scrollY };
      }));
      if (versuch === 3) throw e;
    }
  }
  await p.waitForSelector(".geraet");
}
const namen = (n) => [...document.querySelectorAll(".geraet .name")].some((e) => e.textContent.trim() === n);
let aktuelle = [];
async function schritt(n, f) {
  try { await f(); bericht.schritte.push(`ok ${n}`); }
  catch (e) {
    bericht.schritte.push(`FEHLER ${n}: ${e.message.split("\n")[0]}`); bericht.fehler.push(n);
    bericht.debug ??= await Promise.all(aktuelle.map((p) => p.evaluate(() => document.body.innerText.replace(/\s+/g, " ").slice(0, 500))));
    throw e;
  }
}

for (const [b, h, mobil] of [[390, 844, true], [1280, 800, false]]) {
  const s = `-${b}`;
  // Device 1 in its own regular (non-incognito) profile: incognito contexts have no Push API.
  // Its page counts as background, so `requestAnimationFrame` polling may stall: waits there poll by interval.
  const browser1 = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
  const [c1, c2, c3] = [browser1.defaultBrowserContext(), await browser.createBrowserContext(), await browser.createBrowserContext()];
  const [g1, g2, ben] = [await seite(c1, b, h, mobil), await seite(c2, b, h, mobil), await seite(c3, b, h, mobil)];
  aktuelle = [g1, g2, ben];
  const n = { a: `geraet${b}`, b: `partner${b}` };
  try {
    await schritt(`registrieren${s}`, async () => {
      await registrieren(g1, n.a);
      await registrieren(ben, n.b);
    });
    await schritt(`kontakt${s}`, async () => {
      await nav(ben, "Kontakte");
      await ben.locator(text("Per Einladungscode")).click();
      await ben.locator("button::-p-text(Code erstellen)").click();
      const code = await (await ben.waitForSelector('p[aria-label="Kontaktcode"]')).evaluate((e) => e.textContent.trim());
      await nav(g1, "Kontakte");
      await g1.locator(text("Per Einladungscode")).click();
      await g1.locator("#kontaktcode").fill(code);
      await g1.locator("button::-p-text(Einlösen)").click();
      await g1.waitForSelector(text(`${n.b} ist jetzt dein Kontakt.`), { timeout: 30000 });
    });
    await schritt(`geraete-liste${s}`, async () => {
      await geraeteOeffnen(g1);
      await g1.waitForSelector(text("Dieses Gerät"));
      await pruefen(g1, `geraete-eins${s}`, b);
    });
    await schritt(`koppeln-code${s}`, async () => {
      await g2.goto(basis + "/");
      await g2.locator(text("Mit bestehendem Konto verbinden")).click();
      await g2.waitForSelector(".qr-feld svg", { timeout: 30000 });
      await pruefen(g2, `koppeln-code${s}`, b);
    });
    await schritt(`koppeln-scan${s}`, async () => {
      const bild = `${ziel}/kopplung-qr${s}.png`;
      // Like a phone camera: capture the QR sharp enough (DPR 2) even on the 1280 desktop view.
      await g2.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: 2 });
      await (await g2.$(".qr-feld svg")).screenshot({ path: bild });
      await g2.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
      await g1.locator("button::-p-text(Gerät hinzufügen)").click();
      await pruefen(g1, `hinzufuegen-scanner${s}`, b);
      const eingabe = await g1.waitForSelector('input[data-test="qr-bild"]');
      await eingabe.uploadFile(bild);
      await g1.waitForSelector(text("Lege auf dem neuen Gerät jetzt die Passphrase fest"), { timeout: 30000 });
      await g2.waitForSelector("#k-pass", { timeout: 30000 });
      await pruefen(g2, `koppeln-passphrase${s}`, b);
      await g2.locator("#k-pass").fill(PASS);
      await g2.locator("#k-pass2").fill(PASS);
      await g2.locator('input[type="checkbox"]').click();
      await g2.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
      await g2.locator('button[type="submit"]').click();
      await g2.waitForSelector("#chats-titel", { timeout: 60000 });
      await g1.waitForSelector(text("Das neue Gerät ist verbunden"), { timeout: 90000 });
      await g1.waitForFunction(() => document.querySelectorAll(".geraet").length === 2);
      await pruefen(g1, `geraete-zwei${s}`, b);
    });
    await schritt(`kontakt-synchron${s}`, async () => {
      await nav(g2, "Kontakte");
      await g2.waitForSelector(text(n.b), { timeout: 60000 });
      await pruefen(g2, `kontakte-geraet2${s}`, b);
    });
    await schritt(`nachricht-beide${s}`, async () => {
      await nav(ben, "Chats");
      await ben.locator(`.eintrag ::-p-text(${n.a})`).click();
      await ben.waitForSelector("#nachricht-feld");
      await ben.locator("#nachricht-feld").fill("Hallo an beide Geräte");
      await ben.locator("button::-p-text(Senden)").click();
      for (const p of [g1, g2]) {
        await nav(p, "Chats");
        await p.locator(`.eintrag ::-p-text(${n.b})`).click();
        await p.waitForSelector(text("Hallo an beide Geräte"), { timeout: 30000 });
      }
      await g2.locator("#nachricht-feld").fill("Antwort vom zweiten Gerät");
      await g2.locator("button::-p-text(Senden)").click();
      await ben.waitForSelector(text("Antwort vom zweiten Gerät"), { timeout: 30000 });
      await g1.waitForSelector(".blase.eigen ::-p-text(Antwort vom zweiten Gerät)", { timeout: 30000 });
      await pruefen(g1, `chat-geraet1${s}`, b);
    });
    await schritt(`umbenennen${s}`, async () => {
      await geraeteOeffnen(g2);
      await g2.waitForFunction(() => document.querySelectorAll(".geraet").length === 2);
      const eigenes = await g2.waitForSelector(".geraet:has(.marke) button::-p-text(Ändern)");
      await eigenes.click();
      await g2.locator(".geraet input").fill("Zweitgerät");
      await g2.locator("button::-p-text(Umbenennen)").click();
      await g2.waitForFunction(namen, {}, "Zweitgerät");
      await geraeteOeffnen(g1);
      await g1.waitForFunction(namen, { timeout: 30000 }, "Zweitgerät");
      await pruefen(g1, `umbenannt${s}`, b);
    });
    await schritt(`benachrichtigungen${s}`, async () => {
      await c1.overridePermissions(basis, ["notifications"]);
      await nav(g1, "Einstellungen");
      const schalter = await g1.waitForSelector('input[role="switch"]');
      await schalter.evaluate((e) => e.scrollIntoView({ block: "center" }));
      await schalter.click();
      // Headless Chromium may lack a push service: either the switch turns on or a German hint shows.
      await g1.waitForFunction(() => {
        const e = document.querySelector('input[role="switch"]');
        return !e.disabled && (e.checked || document.querySelector(".karte .fehlertext"));
      }, { timeout: 30000, polling: 200 });
      (bericht.push ??= []).push(await g1.evaluate(() => document.querySelector('input[role="switch"]').checked
        ? "an" : document.querySelector(".karte .fehlertext").textContent));
      await pruefen(g1, `benachrichtigungen${s}`, b);
      await g1.evaluate(() => scrollTo({ top: 0, behavior: "instant" }));
      await g1.waitForFunction(() => scrollY === 0);
      await geraeteOeffnen(g1);
      await g1.waitForFunction(() => document.querySelectorAll(".geraet").length === 2, { polling: 200 });
    });
    await schritt(`entfernen${s}`, async () => {
      await g1.locator(".geraet:not(:has(.marke)) button::-p-text(Ändern)").click();
      await g1.locator(".geraet button.zweit::-p-text(Gerät entfernen)").click();
      await pruefen(g1, `entfernen-frage${s}`, b);
      await g1.locator(".geraet button.gefahr::-p-text(Gerät entfernen)").click();
      await g1.waitForSelector(text("ist entfernt"), { timeout: 60000 });
      await g1.waitForFunction(() => document.querySelectorAll(".geraet").length === 1);
      await pruefen(g1, `entfernt${s}`, b);
    });
  } catch { /* recorded */ }
  for (const x of [c2, c3]) await x.close();
  await browser1.close();
}
await browser.close();
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length || bericht.anfragen.length || bericht.ueberlauf.length ? 1 : 0);
