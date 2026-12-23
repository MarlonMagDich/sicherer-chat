<script lang="ts">
  // Own devices (BA-09, R-11): list with synced names, rename, remove, and linking a new
  // device by scanning the QR code it shows („Gerät hinzufügen“).
  import { onDestroy, onMount } from "svelte";
  import { ApiFehler } from "../lib/api";
  import { KopplungsFehler } from "../lib/geraete";
  import type { Geraeteeintrag, Konto } from "../lib/konto";
  import QrScanner from "../teile/QrScanner.svelte";
  import Skelett from "../teile/Skelett.svelte";

  interface Props {
    konto: Konto;
    zurueck: () => void;
  }
  let { konto, zurueck }: Props = $props();

  const fehlerText = (f: unknown) =>
    f instanceof KopplungsFehler || f instanceof ApiFehler ? f.message : "Das hat nicht geklappt. Bitte versuche es noch einmal.";
  const datum = (tag: number) => new Date(tag * 86_400_000).toLocaleDateString("de-DE");

  let geraete = $state<Geraeteeintrag[]>([]);
  let laden = $state(true);
  let fehler = $state("");
  let offen = $state("");
  let name = $state("");
  let entfernenFragen = $state(false);
  let laeuft = $state(false);
  let meldung = $state("");

  async function neuLaden() {
    try {
      geraete = await konto.geraete();
      fehler = "";
    } catch (f) {
      fehler = fehlerText(f);
    } finally {
      laden = false;
    }
  }

  function oeffnen(g: Geraeteeintrag) {
    offen = offen === g.geraet ? "" : g.geraet;
    name = g.name;
    entfernenFragen = false;
  }

  async function umbenennen(e: SubmitEvent, g: Geraeteeintrag) {
    e.preventDefault();
    laeuft = true;
    try {
      await konto.geraetUmbenennen(g.geraet, name);
      offen = "";
      await neuLaden();
    } catch (f) {
      fehler = fehlerText(f);
    } finally {
      laeuft = false;
    }
  }

  async function entfernen(g: Geraeteeintrag) {
    laeuft = true;
    meldung = "";
    try {
      const rest = await konto.geraetEntfernen(g);
      offen = "";
      meldung = rest.length
        ? `${g.name || "Das Gerät"} ist entfernt. ${rest.length} Chats werden beim nächsten Verbinden aktualisiert.`
        : `${g.name || "Das Gerät"} ist entfernt und kann keine neuen Nachrichten mehr lesen.`;
      await neuLaden();
    } catch (f) {
      fehler = fehlerText(f);
    } finally {
      laeuft = false;
    }
  }

  // ---- „Gerät hinzufügen“
  let hinzufuegen = $state(false);
  let schritt = $state<"" | "gesendet" | "einbinden" | "fertig">("");
  let scanFehler = $state("");
  let abbruch: AbortController | undefined;

  const schrittText: Record<string, string> = {
    gesendet: "Code gelesen. Lege auf dem neuen Gerät jetzt die Passphrase fest …",
    einbinden: "Das neue Gerät wird in deine Chats aufgenommen …",
    fertig: "Das neue Gerät ist verbunden.",
  };

  async function gelesen(text: string): Promise<boolean> {
    scanFehler = "";
    abbruch = new AbortController();
    try {
      const { offen: rest } = await konto.geraetKoppeln(text, (s) => (schritt = s), abbruch.signal);
      meldung = rest.length
        ? `Das neue Gerät ist verbunden. ${rest.length} Chats folgen beim nächsten Verbinden.`
        : "Das neue Gerät ist verbunden und in allen Chats.";
      hinzufuegen = false;
      await neuLaden();
    } catch (f) {
      if (abbruch?.signal.aborted) return true;
      scanFehler = fehlerText(f);
      if (!schritt) return false;
    } finally {
      schritt = "";
    }
    return true;
  }

  function hinzufuegenAbbrechen() {
    abbruch?.abort();
    hinzufuegen = false;
    schritt = "";
    scanFehler = "";
  }

  const beiGeraeten = () => void neuLaden();
  onMount(() => {
    void neuLaden();
    konto.ereignisse.addEventListener("geraete", beiGeraeten);
  });
  onDestroy(() => {
    abbruch?.abort();
    konto.ereignisse.removeEventListener("geraete", beiGeraeten);
  });
</script>

<section class="geraete" aria-labelledby="geraete-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="geraete-titel">Geräte</h1>
  <p class="leise">Alle deine Geräte gehören zum selben Konto. Jedes bekommt deine Nachrichten, Kontakte und Gruppen.</p>

  {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
  {#if meldung}<p class="info gut" role="status">{meldung}</p>{/if}

  {#if laden}
    <Skelett text="Geräte werden geladen" anzahl={2} />
  {:else}
    <ul class="liste">
      {#each geraete as g (g.geraet)}
        <li class="geraet">
          <div class="kopf">
            <span class="name">{g.name || "Unbenanntes Gerät"}</span>
            <button class="knopf zweit klein" type="button" aria-expanded={offen === g.geraet}
              onclick={() => oeffnen(g)}>Ändern</button>
          </div>
          <p class="info unterzeile">
            {#if g.dieses}<span class="marke verifiziert">Dieses Gerät</span>{/if}
            <span>Hinzugefügt am {datum(g.tag)}</span>
          </p>
          {#if offen === g.geraet}
            <form class="zeile aktionen" onsubmit={(e) => umbenennen(e, g)}>
              <div class="feld">
                <label class="unsichtbar" for="name-{g.id}">Gerätename</label>
                <input id="name-{g.id}" bind:value={name} maxlength="40" autocomplete="off" placeholder="z. B. Laptop" />
              </div>
              <button class="knopf klein" type="submit" disabled={laeuft || !name.trim()}>Umbenennen</button>
            </form>
            {#if !g.dieses}
              {#if entfernenFragen}
                <p>Das Gerät verliert sofort den Zugang zu deinen Chats und kann keine neuen Nachrichten mehr lesen.</p>
                <div class="zeile aktionen">
                  <button class="knopf gefahr klein" type="button" onclick={() => entfernen(g)} disabled={laeuft}>
                    {laeuft ? "Wird entfernt …" : "Gerät entfernen"}
                  </button>
                  <button class="knopf zweit klein" type="button" onclick={() => (entfernenFragen = false)} disabled={laeuft}>Abbrechen</button>
                </div>
              {:else}
                <div class="zeile aktionen">
                  <button class="knopf zweit klein" type="button" onclick={() => (entfernenFragen = true)}>Gerät entfernen</button>
                </div>
              {/if}
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  <div class="karte">
    <h3>Gerät hinzufügen</h3>
    {#if hinzufuegen}
      <p>Öffne Sicherer Chat auf dem neuen Gerät, wähle „Mit bestehendem Konto verbinden“ und scanne den angezeigten Code.</p>
      {#if schritt}
        <p class="info" role="status" aria-live="polite">{schrittText[schritt]}</p>
      {:else}
        <QrScanner kamera={konto.p.kamera} {gelesen} bind:fehler={scanFehler} />
      {/if}
      {#if scanFehler}<p class="fehlertext" role="alert">{scanFehler}</p>{/if}
      <div class="zeile">
        <button class="knopf zweit" type="button" onclick={hinzufuegenAbbrechen}>Abbrechen</button>
      </div>
    {:else}
      <p>Verbinde ein weiteres Handy, Tablet oder einen Computer mit deinem Konto.</p>
      <div class="zeile">
        <button class="knopf" type="button" onclick={() => { meldung = ""; hinzufuegen = true; }}>Gerät hinzufügen</button>
      </div>
    {/if}
  </div>
</section>

<style>
  .geraete { display: grid; gap: .75rem; max-width: 40rem; }
  .geraete h1 { margin: .25rem 0 0; }
  .leise { color: var(--leise); margin: 0; }
  .liste { list-style: none; margin: 0; padding: 0; display: grid; gap: .4rem; }
  .geraet {
    display: grid; gap: .4rem; padding: .6rem .9rem; min-height: 48px;
    border: 1px solid var(--rand); border-radius: var(--radius); background: var(--fl);
  }
  .geraet p { margin: 0; }
  .kopf { display: flex; align-items: center; gap: .6rem; flex-wrap: wrap; min-width: 0; }
  .name { flex: 1 1 8rem; min-width: 0; font-weight: 600; overflow-wrap: anywhere; }
  .aktionen { flex-wrap: wrap; }
  .aktionen .feld { flex: 1 1 10rem; min-width: 0; }
  .unterzeile { display: flex; flex-wrap: wrap; align-items: center; gap: .4rem .75rem; }
  .karte .zeile { margin-top: .75rem; }
  .unsichtbar { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
</style>
