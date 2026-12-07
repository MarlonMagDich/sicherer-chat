// Guided registration (BA-16) for the browser tests: notification question, notes, generated
// passphrase, recall check and tutorial. Returns the passphrase the account was created with.

const ORDNUNG = ["erste", "zweite", "dritte", "vierte", "fünfte", "sechste", "siebte", "achte", "neunte", "zehnte", "elfte", "zwölfte"];

/** From the start page (or an invite link) to the form with `#name`; declines notifications. */
export async function vorFormular(p) {
  await p.waitForFunction(() => document.querySelector("#titel, #reg-titel"), { timeout: 60_000 });
  if (await p.$("#titel")) await p.locator(".aktionen ::-p-text(Konto erstellen)").click();
  await p.locator("::-p-text(Nein, danke)").click();
  await p.locator("::-p-text(Verstanden, weiter)").click();
  await p.waitForSelector("#name");
}

/** Answer for one recall question shown in the UI. */
export function antwort(frage, passphrase) {
  const teile = passphrase.split(" ");
  const zahl = teile.find((t) => /^[0-9]+$/.test(t));
  if (frage.startsWith("Welche Zahl")) return zahl;
  const woerter = teile.filter((t) => t !== zahl);
  const i = ORDNUNG.findIndex((o) => frage === `Was ist das ${o} Wort?`);
  if (i < 0) throw new Error(`unbekannte Frage: ${frage}`);
  return woerter[i];
}

/** After `#name` (and invite) are filled: confirms, passes the recall check, skips the tutorial. */
export async function passphraseUndAbfrage(p, { timeout = 60_000 } = {}) {
  const pass = await p.$eval(".passtext", (e) => e.dataset.passphrase);
  await p.locator('input[type="checkbox"]').click();
  await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
  await p.locator('button[type="submit"]').click();
  await p.waitForSelector("#abfrage-0");
  const fragen = await p.$$eval('label[for^="abfrage-"]', (l) => l.map((x) => [x.htmlFor, x.textContent.trim()]));
  for (const [id, frage] of fragen) await p.locator(`#${id}`).fill(antwort(frage, pass));
  await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
  await p.locator('button[type="submit"]').click();
  await p.waitForSelector("#einf-titel", { timeout });
  await p.locator("::-p-text(Weiter)").click();
  await p.locator("::-p-text(Weiter)").click();
  await p.locator("::-p-text(Los geht’s)").click();
  return pass;
}
