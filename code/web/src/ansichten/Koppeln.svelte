<script lang="ts">
  // New device (BA-09, R-11): shows a one-time linking QR code, waits for an existing device
  // of the account to scan it, then sets the passphrase for this device and joins.
  import { onDestroy, onMount } from "svelte";
  import { ApiFehler } from "../lib/api";
  import { KOPPLUNG_MS, KopplungsFehler } from "../lib/geraete";
  import type { Konto } from "../lib/konto";
  import { MINDESTLAENGE, MINDESTSTUFE, staerke } from "../lib/passphrase";
  import QrCode from "../teile/QrCode.svelte";

  interface Props {
    konto: Konto;
    fertig: () => void;
    zurueck: () => void;
  }
  let { konto, fertig, zurueck }: Props = $props();

  const fehlerText = (f: unknown) =>
    f instanceof KopplungsFehler || f instanceof ApiFehler ? f.message : "Die Verbindung hat nicht geklappt. Bitte versuche es noch einmal.";

  let phase = $state<"code" | "passphrase" | "abgelaufen">("code");
  let qr = $state("");
  let gueltigBis = $state(0);
  let fehler = $state("");
  let paket: Uint8Array | undefined;
  let abbruch: AbortController | undefined;

  async function codeAnzeigen() {
    abbruch?.abort();
    abbruch = new AbortController();
    const signal = abbruch.signal;
    fehler = "";
    qr = "";
    phase = "code";
    try {
      const c = await konto.kopplungStarten();
      qr = c.qr;
      gueltigBis = Date.now() + KOPPLUNG_MS;
      const p = await konto.kopplungAbwarten(c.kanal, signal);
      if (signal.aborted) return;
      if (!p) {
        phase = "abgelaufen";
        return;
      }
      paket = p;
      phase = "passphrase";
    } catch (f) {
      if (!signal.aborted) fehler = fehlerText(f);
    }
  }

  let passphrase = $state("");
  let wiederholung = $state("");
  let verstanden = $state(false);
  let laeuft = $state(false);
  const st = $derived(staerke(passphrase));
  const gleich = $derived(passphrase === wiederholung);
  const bereit = $derived(st.stufe >= MINDESTSTUFE && gleich && verstanden && !laeuft);

  async function abschliessen(e: SubmitEvent) {
    e.preventDefault();
    if (!bereit || !paket) return;
    laeuft = true;
    fehler = "";
    try {
      await konto.kopplungAbschliessen(paket, passphrase);
      passphrase = wiederholung = "";
      fertig();
    } catch (f) {
      fehler = fehlerText(f);
      paket = undefined;
      phase = "abgelaufen";
    } finally {
      laeuft = false;
    }
  }

  onMount(() => void codeAnzeigen());
  onDestroy(() => abbruch?.abort());
</script>

<section class="koppeln" aria-labelledby="koppeln-titel">
  <h1 id="koppeln-titel">Mit bestehendem Konto verbinden</h1>

  {#if phase === "code"}
    <p class="einleitung">
      Öffne Sicherer Chat auf einem Gerät, das schon angemeldet ist, gehe zu Einstellungen → Geräte → „Gerät hinzufügen“
      und scanne diesen Code.
    </p>
    <div class="karte">
      {#if qr}
        <div class="qr-feld"><QrCode text={qr} beschriftung="Code zum Verbinden dieses Geräts" /></div>
        <p class="info" role="status" aria-live="polite">
          Warte auf dein anderes Gerät … Der Code gilt bis
          {new Date(gueltigBis).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })} Uhr und nur einmal.
        </p>
      {:else if !fehler}
        <p class="info" aria-busy="true">Code wird erstellt …</p>
      {/if}
    </div>
  {:else if phase === "abgelaufen"}
    <div class="karte">
      <p>Der Code ist nicht mehr gültig.</p>
      <div class="zeile"><button class="knopf" type="button" onclick={codeAnzeigen}>Neuen Code anzeigen</button></div>
    </div>
  {:else}
    <p class="einleitung">Dein anderes Gerät hat den Code gescannt. Lege jetzt eine Passphrase für dieses Gerät fest.</p>
    <form class="formular" onsubmit={abschliessen} novalidate>
      <div class="feld">
        <label for="k-pass">Passphrase</label>
        <input id="k-pass" type="password" bind:value={passphrase} autocomplete="new-password" aria-describedby="k-pass-info" />
        <p id="k-pass-info" class="info" class:gut={st.stufe === 3} class:schlecht={passphrase !== "" && st.stufe <= 1}
          aria-live="polite">
          {passphrase === "" ? `Mindestens ${MINDESTLAENGE} Zeichen, am besten mehrere zufällige Wörter.` : st.text}
        </p>
      </div>
      <div class="feld">
        <label for="k-pass2">Passphrase wiederholen</label>
        <input id="k-pass2" type="password" bind:value={wiederholung} autocomplete="new-password"
          aria-invalid={wiederholung !== "" && !gleich} aria-describedby="k-pass2-info" />
        <p id="k-pass2-info" class="info" class:schlecht={wiederholung !== "" && !gleich} aria-live="polite">
          {wiederholung !== "" && !gleich ? "Die Passphrasen stimmen nicht überein." : ""}
        </p>
      </div>
      <div class="warnung" role="note">
        <p>Die Passphrase schützt nur dieses Gerät und verlässt es nie. Sie darf sich von der auf deinen anderen Geräten unterscheiden.</p>
        <label class="haken">
          <input type="checkbox" bind:checked={verstanden} />
          Verstanden, ich bewahre die Passphrase sicher auf.
        </label>
      </div>
      <div class="zeile">
        <button class="knopf" type="submit" disabled={!bereit}>{laeuft ? "Wird verbunden …" : "Gerät verbinden"}</button>
      </div>
    </form>
  {/if}

  {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}

  <div class="zeile abstand">
    <button class="knopf zweit" type="button" onclick={zurueck} disabled={laeuft}>Zurück</button>
  </div>
</section>

<style>
  .koppeln { display: grid; gap: .75rem; max-width: 32rem; }
  .koppeln h1 { margin: 0; }
  .einleitung { color: var(--leise); margin: 0; }
  .qr-feld { margin: .5rem 0 1rem; }
  .warnung p { margin: 0 0 .5rem; }
  .haken { display: flex; gap: .6rem; align-items: flex-start; cursor: pointer; }
  .haken input { width: 1.25rem; height: 1.25rem; margin: .15rem 0 0; flex: none; }
</style>
