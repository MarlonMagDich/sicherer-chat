<script lang="ts">
  // Chat list (R-05): chats by last activity, unread counter, paused state on key change.
  import type { Konto } from "../lib/konto";
  import Skelett from "../teile/Skelett.svelte";
  import type { Chatzeile } from "../lib/nachrichten";
  import { dateinameSauber, istBild } from "../lib/dateien";
  import { absenderAnzeige } from "../lib/gruppenliste";
  import type { Kontakt } from "../lib/kontakte";

  interface Props {
    konto: Konto;
    oeffnen: (gruppe: string) => void;
    zuKontakten: () => void;
    neueGruppe: () => void;
  }
  let { konto, oeffnen, zuKontakten, neueGruppe }: Props = $props();

  let zeilen: Chatzeile[] = $state([]);
  let kontakte: Kontakt[] = $state([]);
  let geladen = $state(false);

  async function laden() {
    zeilen = await konto.nachrichten.uebersicht();
    kontakte = await konto.kontakte.alle();
    geladen = true;
  }
  void laden();
  $effect(() => {
    const neu = () => void laden();
    konto.ereignisse.addEventListener("kontakte", neu);
    konto.nachrichten.ereignisse.addEventListener("chat", neu);
    return () => {
      konto.ereignisse.removeEventListener("kontakte", neu);
      konto.nachrichten.ereignisse.removeEventListener("chat", neu);
    };
  });

  function zeitText(ms: number): string {
    const d = new Date(ms);
    const heute = new Date();
    if (d.toDateString() === heute.toDateString()) {
      return d.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
    }
    return d.toLocaleDateString("de-DE", { day: "2-digit", month: "2-digit", year: "2-digit" });
  }

  function vorschau(z: Chatzeile): string {
    if (z.beendet) return z.gruppeneintrag ? "Nicht mehr Mitglied" : "Chat beendet";
    if (!z.letzte) return "Noch keine Nachrichten";
    const von = z.letzte.eigen ? "Du: " : z.letzte.absender ? `${absenderAnzeige(z.letzte, kontakte).name}: ` : "";
    const d = z.letzte.datei;
    const text = d && !z.letzte.text ? (istBild(d.typ) ? "Bild" : `Datei: ${dateinameSauber(d.name)}`) : z.letzte.text;
    return von + text.replace(/\s+/g, " ");
  }
</script>

<section class="chats" aria-labelledby="chats-titel">
  <div class="kopf">
    <h1 id="chats-titel">Chats</h1>
    <button class="knopf zweit klein" type="button" onclick={neueGruppe}>Neue Gruppe</button>
  </div>
  {#if !geladen}
    <Skelett text="Chats werden geladen" anzahl={5} />
  {:else if !zeilen.length}
    <div class="karte">
      <h3>Noch keine Chats</h3>
      <p>Füge unter „Kontakte“ jemanden hinzu, dann kannst du hier schreiben.</p>
      <div class="zeile">
        <button class="knopf" type="button" onclick={zuKontakten}>Kontakt hinzufügen</button>
      </div>
    </div>
  {:else}
    <ul class="liste" aria-label="Chatliste">
      {#each zeilen as z (z.gruppe)}
        <li>
          <button class="eintrag" type="button" onclick={() => oeffnen(z.gruppe)}>
            <span class="text">
              <span class="kopfzeile">
                <span class="name">{z.titel}{#if z.gruppeneintrag}<span class="gruppenmarke">Gruppe · {z.gruppeneintrag.mitglieder.length}</span>{/if}</span>
                {#if z.letzte}<span class="zeit">{zeitText(z.letzte.empfangen)}</span>{/if}
              </span>
              <span class="fusszeile">
                <span class="vorschau" class:ungelesen={z.ungelesen > 0}>{vorschau(z)}</span>
                {#if z.gestoert && !z.beendet}
                  <span class="marke schluessel_geaendert">Gestört</span>
                {:else if z.pausiert}
                  <span class="marke schluessel_geaendert">Pausiert</span>
                {:else if z.ungelesen > 0}
                  <span class="zaehler" aria-label="{z.ungelesen} ungelesen">{z.ungelesen > 99 ? "99+" : z.ungelesen}</span>
                {/if}
              </span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .chats { display: grid; gap: .75rem; max-width: 40rem; }
  .chats h1 { margin: 0; }
  .kopf { display: flex; align-items: center; justify-content: space-between; gap: .75rem; margin-bottom: .25rem; }
  .gruppenmarke { margin-left: .5rem; font-weight: 400; font-size: .8rem; color: var(--leise); white-space: nowrap; }
  .liste { list-style: none; margin: 0; padding: 0; display: grid; gap: .5rem; }
  .eintrag {
    width: 100%; display: block; font: inherit; color: var(--text); text-align: left; cursor: pointer;
    min-height: 60px; background: var(--fl); border: 1px solid var(--rand); border-radius: var(--radius);
    padding: .7rem 1rem;
  }
  .eintrag:hover { border-color: var(--rand-hover); }
  .text { display: grid; gap: .2rem; min-width: 0; }
  .kopfzeile, .fusszeile { display: flex; align-items: center; justify-content: space-between; gap: .75rem; min-width: 0; }
  .name { font-weight: 600; overflow-wrap: anywhere; }
  .zeit { color: var(--leise); font-size: .85rem; flex-shrink: 0; }
  .vorschau { color: var(--leise); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .vorschau.ungelesen { color: var(--text); }
  .zaehler {
    flex-shrink: 0; min-width: 1.5rem; height: 1.5rem; padding: 0 .4rem; border-radius: 999px;
    background: var(--knopf); color: var(--knopf-text); font-size: .8rem; font-weight: 700;
    display: inline-flex; align-items: center; justify-content: center;
  }
  .marke { flex-shrink: 0; }
</style>
