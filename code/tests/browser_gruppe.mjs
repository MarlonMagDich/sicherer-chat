// Usage: start target/debug/server (CHAT_REGISTRIERUNG=offen, CHAT_WEB=web/dist), then
// node tests/browser_gruppe.mjs http://127.0.0.1:<port> <screenshot dir>
// BA-08 T10: three browser contexts per viewport: group with two contacts, text, image and file
// across all three, group info (members, rename), removal of a member.
import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
import { deflateSync } from "node:zlib";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const [basis, ziel] = process.argv.slice(2);
const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
const bericht = { schritte: [], fehler: [], konsole: [], anfragen: [], ueberlauf: [], bilder: [] };
const PASS = "eine lange Passphrase 42";
const text = (t) => `::-p-text(${t})`;

// Test files: a 320×200 PNG with a colour gradient, and a small text file.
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
const DATEI = `${ziel}/packliste.txt`;
writeFileSync(BILD, png(320, 200));
writeFileSync(DATEI, "Wasser\nKarte\nRegenjacke\n");

async function seite(ctx, b, h, mobil) {
  const p = await ctx.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(m.text()));
  p.on("pageerror", (e) => bericht.konsole.push(String(e)));
  p.on("requestfailed", (r) => !r.url().startsWith("blob:") && bericht.anfragen.push(`${r.url()} ${r.failure()?.errorText}`));
  p.on("response", (r) => r.status() >= 400 && bericht.anfragen.push(`${r.status()} ${r.url()}`));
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
async function verbinden(a, x, nameX) {
  await nav(x, "Kontakte");
  await x.locator(text("Per Einladungscode")).click();
  await x.locator("button::-p-text(Code erstellen)").click();
  const code = await (await x.waitForSelector('p[aria-label="Kontaktcode"]')).evaluate((e) => e.textContent.trim());
  await nav(a, "Kontakte");
  await a.locator(text("Per Einladungscode")).click();
  await a.locator("#kontaktcode").fill(code);
  await a.locator("button::-p-text(Einlösen)").click();
  await a.waitForSelector(text(`${nameX} ist jetzt dein Kontakt.`), { timeout: 30000 });
}
async function oeffnen(p, titel, bereit = "#nachricht-feld") {
  await nav(p, "Chats");
  await p.locator(`.eintrag ::-p-text(${titel})`).click();
  await p.waitForSelector(bereit);
}
async function anhaengen(p, datei) {
  const feld = await p.$('input[type="file"]');
  await feld.uploadFile(datei);
}
const bildGeladen = (p) =>
  p.waitForFunction(() => [...document.querySelectorAll(".anhang img")].some((i) => i.src.startsWith("blob:") && i.complete && i.naturalWidth > 0), { timeout: 30000 });
let aktuelle = [];
async function schritt(n, f) {
  try { await f(); bericht.schritte.push(`ok ${n}`); }
  catch (e) {
    bericht.schritte.push(`FEHLER ${n}: ${e.message.split("\n")[0]}`); bericht.fehler.push(n);
    bericht.debug = await Promise.all(aktuelle.map((p) => p.evaluate(() => document.body.innerText.replace(/\s+/g, " ").slice(0, 400))));
    throw e;
  }
}

for (const [b, h, mobil] of [[390, 844, true], [1280, 800, false]]) {
  const s = `-${b}`;
  const ctx = [await browser.createBrowserContext(), await browser.createBrowserContext(), await browser.createBrowserContext()];
  const [a, bb, c] = await Promise.all(ctx.map((x) => seite(x, b, h, mobil)));
  aktuelle = [a, bb, c];
  const n = { a: `anna${b}`, b: `ben${b}`, c: `carl${b}` };
  const G = "Wanderung";
  try {
    await schritt(`registrieren-verbinden${s}`, async () => {
      await registrieren(a, n.a); await registrieren(bb, n.b); await registrieren(c, n.c);
      await verbinden(a, bb, n.b);
      await verbinden(a, c, n.c);
    });
    await schritt(`gruppe-anlegen${s}`, async () => {
      await nav(a, "Chats");
      await a.locator("button::-p-text(Neue Gruppe)").click();
      await a.waitForSelector("#gruppe-name");
      await a.locator("#gruppe-name").fill(G);
      for (const x of [n.b, n.c]) await a.locator(`label.wahl ::-p-text(${x})`).click();
      await pruefen(a, `gruppe-neu${s}`, b);
      await a.locator('.gruppeneu button[type="submit"]').click();
      await a.waitForSelector("#nachricht-feld", { timeout: 30000 });
      await a.locator("#nachricht-feld").fill("Hallo zusammen, Samstag um 9?");
      await a.locator("button::-p-text(Senden)").click();
      await a.waitForSelector(".blase[data-zustand=gesendet], .blase[data-zustand=zugestellt]", { timeout: 30000 });
    });
    await schritt(`gruppe-empfangen${s}`, async () => {
      for (const x of [bb, c]) {
        await nav(x, "Chats");
        await x.waitForSelector(`.eintrag ::-p-text(${G})`, { timeout: 30000 });
      }
      await pruefen(bb, `chatliste-gruppe${s}`, b);
      await oeffnen(bb, G);
      await bb.waitForSelector(text("Samstag um 9?"), { timeout: 30000 });
      await bb.locator("#nachricht-feld").fill("Passt, ich bringe Brot mit.");
      await bb.locator("button::-p-text(Senden)").click();
      await oeffnen(c, G);
      await c.waitForSelector(text("ich bringe Brot mit"), { timeout: 30000 });
    });
    await schritt(`bild${s}`, async () => {
      await anhaengen(a, BILD);
      await bildGeladen(a);
      for (const x of [bb, c]) await bildGeladen(x);
      await pruefen(a, `gruppe-bild-absender${s}`, b);
      await pruefen(c, `gruppe-bild-empfaenger${s}`, b);
    });
    await schritt(`datei${s}`, async () => {
      await anhaengen(c, DATEI);
      for (const x of [a, bb]) await x.waitForSelector(`.anhang ::-p-text(packliste.txt)`, { timeout: 30000 });
      await a.waitForSelector(".anhang button::-p-text(Speichern)");
      await pruefen(bb, `gruppe-datei${s}`, b);
      await nav(a, "Chats");
      await a.waitForSelector(text("Datei: packliste.txt"), { timeout: 30000 });
      await pruefen(a, `chatliste-datei${s}`, b);
    });
    await schritt(`gruppeninfo${s}`, async () => {
      await oeffnen(a, G);
      await a.locator("button::-p-text(Gruppeninfo)").click();
      await a.waitForSelector(text("3 Mitglieder"));
      await pruefen(a, `gruppeninfo${s}`, b);
      await a.locator("button::-p-text(Umbenennen)").click();
      await a.locator("#gruppe-umbenennen").fill("Wanderung Süd");
      await a.locator(".gruppe button::-p-text(Speichern)").click();
      await a.waitForSelector("#gruppe-titel::-p-text(Wanderung Süd)");
      await nav(bb, "Chats");
      await bb.waitForSelector(".eintrag ::-p-text(Wanderung Süd)", { timeout: 30000 });
    });
    await schritt(`entfernen${s}`, async () => {
      const zeile = await a.waitForSelector(`ul[aria-label="Mitglieder"] li ::-p-text(${n.c})`);
      const li = await zeile.evaluateHandle((e) => e.closest("li"));
      await (await li.$("button::-p-text(Ändern)")).click();
      await a.locator("button::-p-text(Aus der Gruppe entfernen)").click();
      await a.waitForSelector(text("2 Mitglieder"), { timeout: 30000 });
      await nav(c, "Chats");
      await c.waitForSelector(text("Nicht mehr Mitglied"), { timeout: 30000 });
      await pruefen(c, `entfernt-chatliste${s}`, b);
      await oeffnen(a, "Wanderung Süd");
      await a.locator("#nachricht-feld").fill("Nur noch wir zwei.");
      await a.locator("button::-p-text(Senden)").click();
      await oeffnen(bb, "Wanderung Süd");
      await bb.waitForSelector(text("Nur noch wir zwei."), { timeout: 30000 });
      await oeffnen(c, "Wanderung", text("Du bist nicht mehr Mitglied dieser Gruppe."));
      await new Promise((r) => setTimeout(r, 3000));
      if (await c.$(text("Nur noch wir zwei."))) throw new Error("entferntes Mitglied hat die neue Nachricht");
      await pruefen(c, `entfernt-chat${s}`, b);
    });
  } catch { /* recorded */ }
  for (const x of ctx) await x.close();
}
await browser.close();
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length || bericht.anfragen.length || bericht.ueberlauf.length ? 1 : 0);
