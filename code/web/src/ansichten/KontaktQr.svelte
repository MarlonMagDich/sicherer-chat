<script lang="ts">
  // In-person QR (R-03): show the own QR (username, identity fingerprint, one-time secret) or
  // scan the other's. The scanner sets up the relationship; both sides end up „verifiziert“.
  import { onDestroy, onMount } from "svelte";
  import { fingerabdruck, qrKodieren, qrLesen, QR_GUELTIG_MS } from "../lib/beziehung";
  import type { Konto } from "../lib/konto";
  import type { Kontakt } from "../lib/kontakte";
  import QrCode from "../teile/QrCode.svelte";
  import QrScanner from "../teile/QrScanner.svelte";
  import Skelett from "../teile/Skelett.svelte";

  interface Props {
    konto: Konto;
    zurueck: () => void;
  }
  let { konto, zurueck }: Props = $props();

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
    const neu = alle.find((k) => !bekannt.has(k.gruppe) && k.weg === "qr" && k.zustand === "verifiziert");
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
  let scanStatus = $state("");
  let scanFehler = $state("");
  let hinzugefuegt: Kontakt | undefined = $state();

  async function gelesen(text: string, quelle: "kamera" | "foto"): Promise<boolean> {
    const q = qrLesen(text);
    if (!q) {
      scanFehler = "Das ist kein Kontakt-QR-Code von Sicherer Chat.";
      return false;
    }
    scanFehler = "";
    hinzugefuegt = undefined;
    scanStatus = `${q.name} wird hinzugefügt …`;
    try {
      hinzugefuegt = await konto.beziehungen.aufbauen(q.name, "qr", {
        geheimnis: q.geheimnis,
        fingerabdruck: q.fingerabdruck,
        ausFoto: quelle === "foto",
      });
      konto.ereignisse.dispatchEvent(new Event("kontakte"));
    } catch (f) {
      scanFehler = fehlerText(f);
    } finally {
      scanStatus = "";
    }
    return true;
  }

  onDestroy(() => {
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
        <span class="info">Gültig bis {new Date(gueltigBis).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })} Uhr.</span>
      </div>
    {:else if !qrFehler}
      <div class="qr-feld"><Skelett art="flaeche" text="QR-Code wird erstellt" /></div>
    {/if}
    {#if neuVerifiziert}
      <p class="info gut" role="status">{neuVerifiziert.name} ist jetzt ein verifizierter Kontakt.</p>
    {/if}
  </div>

  <div class="karte">
    <h3>QR-Code scannen</h3>
    <p>Scanne den Code auf dem Gerät deines Kontakts.</p>
    <QrScanner kamera={konto.p.kamera} {gelesen} bind:fehler={scanFehler} />
    {#if scanStatus}<p class="info" role="status">{scanStatus}</p>{/if}
    {#if hinzugefuegt?.zustand === "verifiziert"}
      <p class="info gut" role="status">{hinzugefuegt.name} ist jetzt ein verifizierter Kontakt.</p>
    {:else if hinzugefuegt}
      <p class="info" role="status">
        {hinzugefuegt.name} ist jetzt ein Kontakt, aber nicht verifiziert: Ein Foto oder Screenshot des QR-Codes beweist
        nicht, dass ihr euch gegenübersteht. Vergleicht die Sicherheitsnummer, um zu verifizieren.
      </p>
    {/if}
  </div>
</section>

<style>
  .kontakt-qr { display: grid; gap: .75rem; max-width: 40rem; }
  .kontakt-qr h1 { margin: .25rem 0 0; }
  .leise { color: var(--leise); margin: 0; }
  .qr-feld { margin: 1rem 0; }
</style>
