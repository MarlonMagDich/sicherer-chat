// Production acceptance (BA-11 T10), invite-only server:
//   EINLADUNGEN=<6 codes, comma-separated> node tests/browser_produktion.mjs https://chat.marlonmagdich.de <screenshot dir>
// Per viewport (390×844, 1280×800) three browser contexts: register via invite link, contact via
// contact code, 1:1 message both ways, self-destruct rule synced, group of three with text and image,
// self-destruct default in settings. Finally every test account is deleted again (Einstellungen →
// Konto löschen), so production keeps no test data. Invite codes never appear in the report.
import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
import { deflateSync } from "node:zlib";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const [basis, ziel] = process.argv.slice(2);
const einladungen = (process.env.EINLADUNGEN ?? "").split(",").filter(Boolean);
if (einladungen.length < 6) throw new Error("EINLADUNGEN: 6 invite codes needed");
const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
const bericht = { schritte: [], fehler: [], konsole: [], anfragen: [], ueberlauf: [], bilder: [], geloescht: [] };
const PASS = "eine lange Passphrase 42";
const text = (t) => `::-p-text(${t})`;
const lauf = Date.now().toString(36).slice(-4);

function png(b, h) {
  const crcT = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (d) => { let c = 0xffffffff; for (const x of d) c = crcT[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const block = (typ, daten) => {
    const t = Buffer.concat([Buffer.from(typ), daten]);
    const l = Buffer.alloc(4); l.writeUInt32BE(daten.length);
    const c = Buffer.alloc(4); c.writeUInt32BE(crc(t));
    return Buffer.concat([l, t, c]);
  };
  const kopf = Buffer.alloc(13);
  kopf.writeUInt32BE(b, 0); kopf.writeUInt32BE(h, 4); kopf[8] = 8; kopf[9] = 2;
  const roh = Buffer.alloc((b * 3 + 1) * h);
  for (let y = 0; y < h; y++) for (let x = 0; x < b; x++) {
    const o = y * (b * 3 + 1) + 1 + x * 3;
    roh[o] = (x * 255) / b; roh[o + 1] = (y * 255) / h; roh[o + 2] = 160;
  }
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), block("IHDR", kopf), block("IDAT", deflateSync(roh)), block("IEND", Buffer.alloc(0))]);
}
const BILD = `${ziel}/aussicht.png`;
writeFileSync(BILD, png(320, 200));

const ohneCode = (s) => s.replace(/einladung=[^&\s"]+/g, "einladung=…");
async function seite(ctx, b, h, mobil) {
  const p = await ctx.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(ohneCode(m.text())));
  p.on("pageerror", (e) => bericht.konsole.push(ohneCode(String(e))));
  p.on("requestfailed", (r) => !r.url().startsWith("blob:") && bericht.anfragen.push(`${ohneCode(r.url())} ${r.failure()?.errorText}`));
  p.on("response", (r) => r.status() >= 400 && bericht.anfragen.push(`${r.status()} ${ohneCode(r.url())}`));
  p.setDefaultTimeout(30000);
  return p;
}
async function pruefen(p, name, b) {
  const w = await p.evaluate(() => document.documentElement.scrollWidth);
  if (w > b) bericht.ueberlauf.push(`${name}: ${w} > ${b}`);
  const datei = `${ziel}/${name}.png`;
  await p.screenshot({ path: datei });
  bericht.bilder.push(datei);
}
async function registrieren(p, name, code) {
  await p.goto(`${basis}/#einladung=${encodeURIComponent(code)}`);
  if (!(await p.$("#name"))) await p.locator(text("Konto erstellen")).click();
  await p.waitForSelector("#name");
  const vorgabe = await p.$eval("#einladung", (e) => e.value);
  if (vorgabe !== code) await p.locator("#einladung").fill(code);
  await p.locator("#name").fill(name);
  await p.locator("#pass").fill(PASS);
  await p.locator("#pass2").fill(PASS);
  await p.locator('input[type="checkbox"]').click();
  await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
  await p.locator('button[type="submit"]').click();
  await p.waitForSelector("#chats-titel", { timeout: 60000 });
}
async function nav(p, wohin) {
  await p.locator(`nav ::-p-text(${wohin})`).click();
}
async function verbinden(a, x, nameX) {
  await nav(x, "Kontakte");
  await x.locator(text("Per Einladungscode")).click();
  await x.locator("button::-p-text(Code erstellen)").click();
  const code = await (await x.waitForSelector('p[aria-label="Kontaktcode"]')).evaluate((e) => e.textContent.trim());
  await nav(a, "Kontakte");
  await a.locator(text("Per Einladungscode")).click();
  await a.locator("#kontaktcode").fill(code);
  await a.locator("button::-p-text(Einlösen)").click();
  await a.waitForSelector(text(`${nameX} ist jetzt dein Kontakt.`), { timeout: 45000 });
}
async function oeffnen(p, titel) {
  await nav(p, "Chats");
  await p.locator(`.eintrag ::-p-text(${titel})`).click();
  await p.waitForSelector("#nachricht-feld");
}
async function loeschen(p, name) {
  await nav(p, "Einstellungen");
  await p.locator("button::-p-text(Konto löschen …)").click();
  await p.locator("#loeschen-name").fill(name);
  await p.locator("button::-p-text(Endgültig löschen)").click();
  await p.waitForSelector(text("Konto erstellen"), { timeout: 30000 });
  bericht.geloescht.push(name);
}
const bildGeladen = (p) =>
  p.waitForFunction(() => [...document.querySelectorAll(".anhang img")].some((i) => i.src.startsWith("blob:") && i.complete && i.naturalWidth > 0), { timeout: 45000 });
let aktuelle = [];
async function schritt(n, f) {
  try { await f(); bericht.schritte.push(`ok ${n}`); }
  catch (e) {
    bericht.schritte.push(`FEHLER ${n}: ${ohneCode(e.message.split("\n")[0])}`); bericht.fehler.push(n);
    bericht.debug = await Promise.all(aktuelle.map((p) => p.evaluate(() => document.body.innerText.replace(/\s+/g, " ").slice(0, 300)).catch(() => "")));
    throw e;
  }
}

let i = 0;
for (const [b, h, mobil] of [[390, 844, true], [1280, 800, false]]) {
  const s = `-${b}`;
  const ctx = [await browser.createBrowserContext(), await browser.createBrowserContext(), await browser.createBrowserContext()];
  const [a, bb, c] = await Promise.all(ctx.map((x) => seite(x, b, h, mobil)));
  aktuelle = [a, bb, c];
  const n = { a: `abnahme${lauf}a${b}`, b: `abnahme${lauf}b${b}`, c: `abnahme${lauf}c${b}` };
  const registriert = [];
  const G = "Abnahme Gruppe";
  try {
    await schritt(`registrieren${s}`, async () => {
      for (const [p, name] of [[a, n.a], [bb, n.b], [c, n.c]]) {
        await registrieren(p, name, einladungen[i++]);
        registriert.push([p, name]);
      }
      await pruefen(a, `chats-leer${s}`, b);
    });
    await schritt(`kontakt${s}`, async () => {
      await verbinden(a, bb, n.b);
      await verbinden(a, c, n.c);
      await pruefen(a, `kontakte${s}`, b);
    });
    await schritt(`nachricht${s}`, async () => {
      await oeffnen(a, n.b);
      await a.locator("#nachricht-feld").fill("Hallo aus der Abnahme!");
      await a.locator("button::-p-text(Senden)").click();
      await oeffnen(bb, n.a);
      await bb.waitForSelector(text("Hallo aus der Abnahme!"), { timeout: 45000 });
      await bb.locator("#nachricht-feld").fill("Angekommen.");
      await bb.locator("button::-p-text(Senden)").click();
      await a.waitForSelector(text("Angekommen."), { timeout: 45000 });
      await a.waitForSelector(".blase[data-zustand=zugestellt]", { timeout: 45000 });
      await pruefen(a, `chat${s}`, b);
    });
    await schritt(`selbstloeschen${s}`, async () => {
      await a.locator("button.regel").click();
      await a.waitForSelector("#regel-ansehen");
      await a.select("#regel-ansehen", String(6 * 3600_000));
      await a.select("#regel-ungesehen", String(48 * 3600_000));
      await pruefen(a, `regel-formular${s}`, b);
      await a.locator("button::-p-text(Speichern)").click();
      const soll = "6 Stunden nach dem Lesen · 2 Tage ungelesen";
      await a.waitForFunction((t) => document.querySelector("button.regel")?.textContent.includes(t), {}, soll);
      await bb.waitForFunction((t) => document.querySelector("button.regel")?.textContent.includes(t), { timeout: 45000 }, soll);
      await nav(a, "Einstellungen");
      await a.waitForSelector("#standard-ansehen");
      await a.$eval("#standard-ansehen", (e) => e.scrollIntoView());
      await pruefen(a, `einstellungen-selbstloeschung${s}`, b);
    });
    await schritt(`gruppe${s}`, async () => {
      await nav(a, "Chats");
      await a.locator("button::-p-text(Neue Gruppe)").click();
      await a.waitForSelector("#gruppe-name");
      await a.locator("#gruppe-name").fill(G);
      for (const x of [n.b, n.c]) await a.locator(`label.wahl ::-p-text(${x})`).click();
      await a.locator('.gruppeneu button[type="submit"]').click();
      await a.waitForSelector("#nachricht-feld", { timeout: 45000 });
      await a.locator("#nachricht-feld").fill("Hallo Gruppe!");
      await a.locator("button::-p-text(Senden)").click();
      for (const x of [bb, c]) {
        await nav(x, "Chats");
        await x.waitForSelector(`.eintrag ::-p-text(${G})`, { timeout: 45000 });
        await oeffnen(x, G);
        await x.waitForSelector(text("Hallo Gruppe!"), { timeout: 45000 });
      }
      await pruefen(c, `gruppe${s}`, b);
    });
    await schritt(`bild${s}`, async () => {
      await (await a.$('input[type="file"]')).uploadFile(BILD);
      await bildGeladen(a);
      for (const x of [bb, c]) await bildGeladen(x);
      await pruefen(bb, `gruppe-bild${s}`, b);
    });
  } catch { /* recorded */ }
  // Clean up: delete every account registered in this viewport, even after a failure.
  for (const [p, name] of registriert) {
    try { await loeschen(p, name); } catch (e) { bericht.schritte.push(`FEHLER loeschen ${name}: ${e.message.split("\n")[0]}`); bericht.fehler.push(`loeschen ${name}`); }
  }
  for (const x of ctx) await x.close();
}
await browser.close();
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length || bericht.anfragen.length || bericht.ueberlauf.length ? 1 : 0);
