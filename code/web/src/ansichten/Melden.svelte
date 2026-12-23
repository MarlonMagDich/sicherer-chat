<script lang="ts">
  // „Melden“ (BA-14 T06): the user picks received messages, a reason and an optional note; the
  // report is sealed to the operator's key on this device. Optionally blocks the contact (1:1).
  import type { Konto } from "../lib/konto";
  import Skelett from "../teile/Skelett.svelte";
  import type { Kontakt } from "../lib/kontakte";
  import type { Nachricht } from "../lib/inhalt";
  import { GRUENDE, MAX_KOMMENTAR, MAX_NACHRICHTEN, meldungBauen, type Grund } from "../lib/melden";

  interface Props {
    konto: Konto;
    gruppe: string;
    zurueck: () => void;
    /** After a report was sent (and the contact possibly blocked). */
    gemeldet: (blockiert: boolean) => void;
  }
  let { konto, gruppe, zurueck, gemeldet }: Props = $props();

  let kontakt: Kontakt | undefined = $state();
  let nachrichten: Nachricht[] = $state([]);
  let gewaehlt: Record<string, boolean> = $state({});
  let grund: Grund = $state("spam");
  let kommentar = $state("");
  let blockieren = $state(true);
  let laeuft = $state(false);
  let fehler = $state("");
  let geladen = $state(false);

  async function laden() {
    kontakt = await konto.kontakte.zuGruppe(gruppe);
    const chat = await konto.nachrichten.chat(gruppe);
    nachrichten = chat.nachrichten.filter((n) => !n.eigen).slice(-50).reverse();
    geladen = true;
  }
  void laden();

  const anzahl = $derived(Object.values(gewaehlt).filter(Boolean).length);
  const zeitText = (ms: number) =>
    new Date(ms).toLocaleString("de-DE", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });

  function umschalten(id: string, e: Event) {
    const feld = e.currentTarget as HTMLInputElement;
    if (feld.checked && anzahl >= MAX_NACHRICHTEN) {
      feld.checked = false;
      fehler = `Du kannst höchstens ${MAX_NACHRICHTEN} Nachrichten melden.`;
      return;
    }
    fehler = "";
    gewaehlt[id] = feld.checked;
  }

  async function senden(e: SubmitEvent) {
    e.preventDefault();
    fehler = "";
    const auswahl = nachrichten.filter((n) => gewaehlt[n.id]).reverse();
    if (!auswahl.length) {
      fehler = "Wähle mindestens eine Nachricht aus.";
      return;
    }
    laeuft = true;
    try {
      const m = meldungBauen({
        melder: konto.name,
        chat: kontakt ? "kontakt" : "gruppe",
        kontakt: kontakt ? { name: kontakt.name, identitaet: kontakt.identitaet } : undefined,
        grund,
        kommentar,
        nachrichten: auswahl,
      });
      await konto.melden(m);
      const block = !!kontakt && blockieren;
      if (block) await konto.kontaktBlockieren(gruppe);
      gemeldet(block);
    } catch {
      fehler = "Die Meldung konnte nicht gesendet werden. Bitte versuche es noch einmal.";
    } finally {
      laeuft = false;
    }
  }
</script>

<section class="melden" aria-labelledby="melden-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="melden-titel">{kontakt ? `${kontakt.name} melden` : "Gruppe melden"}</h1>
  <div class="karte">
    <p>
      Die ausgewählten Nachrichten werden auf diesem Gerät verschlüsselt und an den Betreiber geschickt. Nur der
      Betreiber kann die Meldung lesen; {kontakt ? kontakt.name : "die Gruppe"} erfährt nichts davon. Bilder und Dateien
      werden nur mit Namen gemeldet, nicht mit Inhalt.
    </p>
  </div>
  <form class="formular" onsubmit={senden}>
    <div class="karte">
      <h3>Nachrichten auswählen</h3>
      {#if !geladen}
        <Skelett text="Nachrichten werden geladen" anzahl={3} />
      {:else if !nachrichten.length}
        <p>In diesem Chat gibt es keine empfangenen Nachrichten, die du melden könntest.</p>
      {:else}
        <ul class="auswahl">
          {#each nachrichten as n (n.id)}
            <li>
              <label>
                <input type="checkbox" checked={!!gewaehlt[n.id]} onchange={(e) => umschalten(n.id, e)} data-test="melden-nachricht" />
                <span class="text">
                  <span class="kopf">{kontakt ? kontakt.name : (n.absender ?? "Unbekannt")} · {zeitText(n.zeit)}</span>
                  <span class="inhalt">{n.datei ? `Datei: ${n.datei.name}${n.text ? ` – ${n.text}` : ""}` : n.text}</span>
                </span>
              </label>
            </li>
          {/each}
        </ul>
        <p class="info">{anzahl} von höchstens {MAX_NACHRICHTEN} ausgewählt</p>
      {/if}
    </div>
    <div class="karte formular">
      <div class="feld">
        <label for="melden-grund">Grund</label>
        <select id="melden-grund" bind:value={grund}>
          {#each GRUENDE as g (g.wert)}<option value={g.wert}>{g.text}</option>{/each}
        </select>
      </div>
      <div class="feld">
        <label for="melden-kommentar">Anmerkung (freiwillig)</label>
        <textarea id="melden-kommentar" rows="3" maxlength={MAX_KOMMENTAR} bind:value={kommentar}></textarea>
      </div>
      {#if kontakt}
        <label class="schalter">
          <input type="checkbox" role="switch" bind:checked={blockieren} data-test="melden-blockieren" />
          <span>{kontakt.name} außerdem blockieren</span>
        </label>
      {/if}
    </div>
    {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
    <div class="zeile">
      <button class="knopf gefahr" type="submit" disabled={laeuft || !nachrichten.length}>
        {laeuft ? "Wird gesendet …" : "Meldung senden"}
      </button>
      <button class="knopf zweit" type="button" onclick={zurueck}>Abbrechen</button>
    </div>
  </form>
</section>

<style>
  .auswahl { list-style: none; margin: .5rem 0 0; padding: 0; display: grid; gap: .5rem; }
  .auswahl label { display: flex; gap: .6rem; align-items: flex-start; cursor: pointer; }
  .auswahl input { margin: .2rem 0 0; flex: none; width: 1.1rem; height: 1.1rem; }
  .text { display: grid; gap: .15rem; min-width: 0; }
  .kopf { font-size: .8rem; opacity: .75; }
  .inhalt { overflow-wrap: anywhere; white-space: pre-wrap; }
  select, textarea {
    font: inherit; color: var(--text); background: var(--fl);
    border: 1px solid var(--feld-rand); border-radius: var(--radius);
    padding: .55rem .75rem; min-height: 44px; width: 100%; box-sizing: border-box;
  }
  select { max-width: 20rem; }
  textarea { resize: vertical; }
  select:focus-visible, textarea:focus-visible { outline: 2px solid var(--akzent); outline-offset: 1px; }
</style>
