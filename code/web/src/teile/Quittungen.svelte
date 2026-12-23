<script lang="ts">
  // „Lesebestätigungen“ of one chat (AE-23): follow the global switch, or on/off just here.
  // Synced to the own devices; in groups with the hint why switching off only hides (AU-41).
  import type { Konto } from "../lib/konto";
  import type { Quittungseinstellung } from "../lib/nachrichten";
  import { GRUPPENHINWEIS } from "../lib/quittungen";

  interface Props {
    konto: Konto;
    gruppe: string;
    /** 1:1: the contact's name; undefined in groups. */
    kontaktname?: string;
  }
  let { konto, gruppe, kontaktname }: Props = $props();

  let stand: Quittungseinstellung | undefined = $state();
  let fehler = $state("");
  const wahl = $derived(stand?.eigeneWahl === undefined ? "standard" : stand.eigeneWahl ? "an" : "aus");

  $effect(() => {
    const laden = async () => {
      stand = await konto.nachrichten.quittungen(gruppe);
    };
    const beiChat = (e: Event) => {
      if ((e as CustomEvent<string>).detail === gruppe) void laden();
    };
    void laden();
    konto.nachrichten.ereignisse.addEventListener("chat", beiChat);
    return () => konto.nachrichten.ereignisse.removeEventListener("chat", beiChat);
  });

  async function setzen(e: Event) {
    const feld = e.currentTarget as HTMLSelectElement;
    fehler = "";
    try {
      await konto.nachrichten.quittungenSetzen(feld.value === "standard" ? null : feld.value === "an", gruppe);
      stand = await konto.nachrichten.quittungen(gruppe);
    } catch {
      fehler = "Das hat nicht geklappt. Bitte versuche es noch einmal.";
      feld.value = wahl;
    }
  }
</script>

<div class="feld">
  <label for="quittungen-wahl">Lesebestätigungen</label>
  <select id="quittungen-wahl" value={wahl} onchange={setzen} disabled={!stand}>
    <option value="standard">Wie in den Einstellungen ({stand?.global === false ? "aus" : "an"})</option>
    <option value="an">An</option>
    <option value="aus">Aus</option>
  </select>
  {#if kontaktname}
    <p class="info">Gilt auch für „tippt“. Hat einer von euch sie aus, sehen beide keine.</p>
    {#if stand?.an && stand.partnerAus}
      <p class="info" role="status">{kontaktname} hat Lesebestätigungen ausgeschaltet, deshalb seht ihr beide keine.</p>
    {/if}
  {:else}
    <p class="info">{GRUPPENHINWEIS}</p>
  {/if}
  {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
</div>

<style>
  select {
    font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--feld-rand);
    border-radius: var(--radius); padding: .55rem .7rem; min-height: 44px; max-width: 100%;
  }
</style>
