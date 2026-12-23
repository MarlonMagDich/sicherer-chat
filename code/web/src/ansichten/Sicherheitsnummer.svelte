<script lang="ts">
  // Safety number (R-04): 12 × 5 digits over both accounts' Ed25519 + ML-DSA-65 identity keys,
  // as QR; scanning the contact's QR or comparing the digits verifies the contact.
  import { onMount } from "svelte";
  import type { Sicherheitsnummer } from "../kern";
  import { ausB64 } from "../lib/bytes";
  import type { Konto } from "../lib/konto";
  import { fingerabdruck } from "../lib/rahmen";
  import {
    sicherheitsQrKodieren,
    sicherheitsQrLesen,
    sicherheitsQrPruefen,
    verifizieren,
    type Kontakt,
  } from "../lib/kontakte";
  import QrCode from "../teile/QrCode.svelte";
  import QrScanner from "../teile/QrScanner.svelte";
  import Skelett from "../teile/Skelett.svelte";

  interface Props {
    konto: Konto;
    kontakt: Kontakt;
    geaendert: (k: Kontakt) => void;
  }
  let { konto, kontakt, geaendert }: Props = $props();

  let nummer: Sicherheitsnummer | undefined = $state();
  let fehler = $state("");
  let scanFehler = $state("");
  let meldung = $state("");
  const gesperrt = $derived(kontakt.zustand === "schluessel_geaendert");

  /** Identity fingerprints of both sides (shown in / checked against the QR, PC-03). */
  let eigenerFp: Uint8Array | undefined = $state();
  let kontaktFp: Uint8Array = new Uint8Array();

  let berechnung: Promise<void> = Promise.resolve();
  onMount(() => {
    berechnung = (async () => {
      kontaktFp = await fingerabdruck(ausB64(kontakt.identitaet));
      eigenerFp = await fingerabdruck(await konto.k.rufen("identitaet"));
      nummer = await konto.k.rufen("sicherheitsnummer", ausB64(kontakt.identitaet));
    })().catch(() => void (fehler = "Die Sicherheitsnummer konnte nicht berechnet werden."));
  });

  async function markieren() {
    fehler = "";
    try {
      const k = await konto.kontakte.aendern(kontakt.gruppe, verifizieren);
      meldung = `${k.name} ist jetzt verifiziert.`;
      geaendert(k);
    } catch (f) {
      fehler = f instanceof Error ? f.message : "Das hat nicht geklappt.";
    }
  }

  async function gelesen(text: string, quelle: "kamera" | "foto"): Promise<boolean> {
    const qr = sicherheitsQrLesen(text);
    if (!qr) {
      scanFehler = "Das ist kein Sicherheitsnummer-QR-Code von Sicherer Chat.";
      return false;
    }
    // PC-03: a photo or screenshot can come from anywhere; only a live scan verifies.
    if (quelle === "foto") {
      scanFehler =
        "Ein Foto oder Screenshot reicht zum Verifizieren nicht. Scanne den QR-Code mit der Kamera oder vergleicht die Ziffern.";
      return true;
    }
    // A scan can arrive before the own number is computed.
    await berechnung;
    if (!nummer || !eigenerFp) return true;
    const ergebnis = sicherheitsQrPruefen(qr, nummer.qr, eigenerFp, kontaktFp);
    if (ergebnis === "eigener") {
      scanFehler = "Das ist dein eigener QR-Code. Scanne den QR-Code auf dem Gerät deines Kontakts.";
      return false;
    }
    if (ergebnis === "falsch") {
      scanFehler = "Die Sicherheitsnummern stimmen nicht überein. Prüft, ob ihr den richtigen Kontakt vor euch habt.";
      return true;
    }
    scanFehler = "";
    await markieren();
    return true;
  }

  const ZUSTAND = {
    verifiziert: "Verifiziert",
    unverifiziert: "Nicht verifiziert",
    schluessel_geaendert: "Schlüssel geändert",
  } as const;
</script>

<section class="sicherheit" aria-labelledby="sn-titel">
  <h2 id="sn-titel">Sicherheitsnummer</h2>
  <p class="leise">
    Vergleicht diese Nummer auf beiden Geräten – persönlich oder über einen anderen sicheren Weg. Stimmt sie überein,
    spricht niemand dazwischen.
  </p>
  <p><span class="marke {kontakt.zustand}">{ZUSTAND[kontakt.zustand]}</span></p>
  {#if gesperrt}
    <p class="fehlertext">Die Schlüssel von {kontakt.name} haben sich geändert. Bestätige die Änderung, bevor du neu verifizierst.</p>
  {/if}
  {#if nummer && eigenerFp}
    <div class="nummer" aria-label="Sicherheitsnummer">
      {#each nummer.bloecke as b, i (i)}<span>{b}</span>{/each}
    </div>
    <div class="qr-feld">
      <QrCode text={sicherheitsQrKodieren(nummer.qr, eigenerFp)} beschriftung="QR-Code der Sicherheitsnummer" />
    </div>
  {:else if !fehler}
    <Skelett art="flaeche" text="Sicherheitsnummer wird berechnet" />
  {/if}
  {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
  {#if meldung}<p class="info gut" role="status">{meldung}</p>{/if}
  {#if !gesperrt}
    <h3>QR-Code des Kontakts scannen</h3>
    <QrScanner kamera={konto.p.kamera} {gelesen} bind:fehler={scanFehler} />
    {#if kontakt.zustand !== "verifiziert"}
      <div class="zeile abstand">
        <button class="knopf zweit" type="button" onclick={markieren} disabled={!nummer}>Als verifiziert markieren</button>
      </div>
    {/if}
  {/if}
</section>

<style>
  .sicherheit { display: grid; gap: .5rem; }
  .sicherheit h2 { margin: 0; }
  .sicherheit h3 { margin: 1rem 0 0; }
  .leise { color: var(--leise); margin: 0; }
  .abstand { margin-top: .75rem; }
  .nummer {
    display: grid; grid-template-columns: repeat(4, max-content); gap: .4rem 1.1rem; margin: .75rem 0;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 1.15rem; letter-spacing: .06em;
  }
  .qr-feld { margin: .5rem 0; }
</style>
