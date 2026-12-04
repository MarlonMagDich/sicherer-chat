<script lang="ts">
  // In-person QR (R-03): show the own QR (username, identity fingerprint, one-time secret) or
  // scan the other's. The scanner sets up the relationship; both sides end up „verifiziert“.
  import { onDestroy, onMount } from "svelte";
  import { fingerabdruck, qrKodieren, qrLesen, QR_GUELTIG_MS } from "../lib/beziehung";
  import type { Konto } from "../lib/konto";
  import type { Kontakt } from "../lib/kontakte";
  import QrCode from "../teile/QrCode.svelte";

  interface Props {
    konto: Konto;
    zurueck: () => void;
  }
  let { konto, zurueck }: Props = $props();

  const kamera = $derived(konto.p.kamera);
  const fehlerText = (f: unknown) => (f instanceof Error && f.name !== "Error" ? f.message : "Das hat nicht geklappt.");

  // ---- own QR
  let eigenerQr = $state("");
  let gueltigBis = $state(0);
  let qrFehler = $state("");
  let bekannt = new Set<string>();
  let neuVerifiziert: Kontakt | undefined = $state();

  async function qrErzeugen() {
    qrFehler = "";
    try {
      const name = konto.daten?.name ?? "";
      const fp = await fingerabdruck(await konto.k.rufen("identitaet"));
      const geheimnis = await konto.beziehungen.qrGeheimnis();
      eigenerQr = qrKodieren({ name, fingerabdruck: fp, geheimnis });
      gueltigBis = Date.now() + QR_GUELTIG_MS;
    } catch (f) {
      qrFehler = fehlerText(f);
    }
  }

  async function kontakteVergleichen() {
    const alle = await konto.kontakte.alle();
    const neu = alle.find((k) => !bekannt.has(k.gruppe) && k.weg === "qr");
    bekannt = new Set(alle.map((k) => k.gruppe));
    if (neu) neuVerifiziert = neu;
  }

  const beiKontakten = () => void kontakteVergleichen();
  onMount(() => {
    void konto.kontakte.alle().then((alle) => (bekannt = new Set(alle.map((k) => k.gruppe))));
    void qrErzeugen();
    konto.ereignisse.addEventListener("kontakte", beiKontakten);
  });

  // ---- scan
  let video: HTMLVideoElement | undefined = $state();
  let scanLaeuft = $state(false);
  let scanStatus = $state("");
  let scanFehler = $state("");
  let hinzugefuegt: Kontakt | undefined = $state();
  let stoppen: (() => void) | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function scanBeenden() {
    clearTimeout(timer);
    stoppen?.();
    stoppen = undefined;
    scanLaeuft = false;
  }

  async function gelesen(text: string | null): Promise<boolean> {
    if (!text) return false;
    const q = qrLesen(text);
    if (!q) {
      scanFehler = "Das ist kein Kontakt-QR-Code von Sicherer Chat.";
      return false;
    }
    scanBeenden();
    scanFehler = "";
    scanStatus = `${q.name} wird hinzugefügt …`;
    try {
      hinzugefuegt = await konto.beziehungen.aufbauen(q.name, "qr", {
        geheimnis: q.geheimnis,
        fingerabdruck: q.fingerabdruck,
      });
      scanStatus = "";
    } catch (f) {
      scanStatus = "";
      scanFehler = fehlerText(f);
    }
    return true;
  }

  async function kameraStarten() {
    scanFehler = "";
    hinzugefuegt = undefined;
    if (!video) return;
    try {
      stoppen = await kamera.oeffnen(video);
    } catch {
      scanFehler = "Die Kamera ließ sich nicht öffnen. Du kannst stattdessen ein Foto des QR-Codes wählen.";
      return;
    }
    scanLaeuft = true;
    const runde = async () => {
      if (!scanLaeuft || !video) return;
      const text = await kamera.qrLesen(video).catch(() => null);
      if (await gelesen(text)) return;
      timer = setTimeout(runde, 250);
    };
    void runde();
  }

  async function bildGewaehlt(e: Event) {
    const eingabe = e.currentTarget as HTMLInputElement;
    const datei = eingabe.files?.[0];
    eingabe.value = "";
    if (!datei) return;
    scanFehler = "";
    hinzugefuegt = undefined;
    const text = await kamera.qrAusBild(datei).catch(() => null);
    if (!text) {
      scanFehler = "Auf dem Bild wurde kein QR-Code erkannt.";
      return;
    }
    await gelesen(text);
  }

  onDestroy(() => {
    scanBeenden();
    konto.ereignisse.removeEventListener("kontakte", beiKontakten);
  });

  const minuten = $derived(Math.round(QR_GUELTIG_MS / 60_000));
</script>

<section class="kontakt-qr" aria-labelledby="qr-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="qr-titel">Persönlich hinzufügen</h1>
  <p class="leise">Trefft ihr euch, scannt eine Person den QR-Code der anderen. Danach seid ihr gegenseitig verifiziert.</p>

  <div class="karte">
    <h3>Mein QR-Code</h3>
    <p>Lass diesen Code von deinem Kontakt scannen. Er gilt {minuten} Minuten und nur einmal.</p>
    {#if qrFehler}<p class="fehlertext" role="alert">{qrFehler}</p>{/if}
    {#if eigenerQr}
      <div class="qr-feld">
        <QrCode text={eigenerQr} beschriftung="Mein Kontakt-QR-Code" />
      </div>
      <div class="zeile">
        <button class="knopf zweit" type="button" onclick={qrErzeugen}>Neuen Code anzeigen</button>
        <span class="info">gültig bis {new Date(gueltigBis).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })} Uhr</span>
      </div>
    {/if}
    {#if neuVerifiziert}
      <p class="info gut" role="status">{neuVerifiziert.name} ist jetzt ein verifizierter Kontakt.</p>
    {/if}
  </div>

  <div class="karte">
    <h3>QR-Code scannen</h3>
    <p>Scanne den Code auf dem Gerät deines Kontakts.</p>
    <!-- svelte-ignore a11y_media_has_caption -->
    <video bind:this={video} class="vorschau" class:aktiv={scanLaeuft} aria-label="Kamerabild"></video>
    <div class="zeile">
      {#if scanLaeuft}
        <button class="knopf zweit" type="button" onclick={scanBeenden}>Kamera stoppen</button>
      {:else if kamera.verfuegbar()}
        <button class="knopf" type="button" onclick={kameraStarten}>Kamera starten</button>
      {/if}
      <label class="knopf zweit datei">
        Foto wählen
        <input type="file" accept="image/*" onchange={bildGewaehlt} data-test="qr-bild" />
      </label>
    </div>
    {#if scanStatus}<p class="info" role="status">{scanStatus}</p>{/if}
    {#if scanFehler}<p class="fehlertext" role="alert">{scanFehler}</p>{/if}
    {#if hinzugefuegt}
      <p class="info gut" role="status">{hinzugefuegt.name} ist jetzt ein verifizierter Kontakt.</p>
    {/if}
  </div>
</section>

<style>
  .kontakt-qr { display: grid; gap: .75rem; max-width: 40rem; }
  .kontakt-qr h1 { margin: .25rem 0 0; }
  .leise { color: var(--leise); margin: 0; }
  .qr-feld { margin: 1rem 0; }
  .vorschau { display: none; width: 100%; max-width: 22rem; border-radius: var(--radius); margin: .75rem 0; background: #000; }
  .vorschau.aktiv { display: block; }
  .zeile { margin-top: .5rem; }
  .datei { position: relative; overflow: hidden; display: inline-flex; align-items: center; cursor: pointer; }
  .datei input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
</style>
