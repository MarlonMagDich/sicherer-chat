<script lang="ts">
  // Contact requests (R-03): someone added this account by username. Annehmen keeps the
  // already joined group as a contact; Ablehnen deletes it locally, the sender is not told.
  import { onMount } from "svelte";
  import type { Anfrage } from "../lib/beziehung";
  import type { Konto } from "../lib/konto";
  import Skelett from "../teile/Skelett.svelte";

  interface Props {
    konto: Konto;
    zurueck: () => void;
  }
  let { konto, zurueck }: Props = $props();

  let anfragen: Anfrage[] = $state([]);
  let geladen = $state(false);
  let laeuft = $state("");
  let fehler = $state("");
  let meldung = $state("");

  async function laden() {
    anfragen = await konto.beziehungen.anfragen();
    geladen = true;
  }

  onMount(() => {
    void laden();
    const neu = () => void laden();
    konto.ereignisse.addEventListener("kontakte", neu);
    return () => konto.ereignisse.removeEventListener("kontakte", neu);
  });

  async function entscheiden(a: Anfrage, annehmen: boolean) {
    laeuft = a.gruppe;
    fehler = "";
    meldung = "";
    try {
      if (annehmen) {
        await konto.beziehungen.annehmen(a.gruppe);
        meldung = `${a.name} ist jetzt dein Kontakt.`;
      } else {
        await konto.beziehungen.ablehnen(a.gruppe);
        meldung = `Anfrage von ${a.name} abgelehnt.`;
      }
      konto.ereignisse.dispatchEvent(new Event("kontakte"));
    } catch (f) {
      fehler = f instanceof Error && f.name !== "Error" ? f.message : "Das hat nicht geklappt.";
    } finally {
      laeuft = "";
      await laden();
    }
  }

  const datum = (ms: number) => new Date(ms).toLocaleDateString("de-DE", { day: "numeric", month: "long" });
</script>

<section class="anfragen" aria-labelledby="anfragen-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="anfragen-titel">Kontaktanfragen</h1>
  <p class="leise">Diese Personen möchten mit dir schreiben. Wer abgelehnt wird, erfährt davon nichts.</p>
  {#if meldung}<p class="info gut" role="status">{meldung}</p>{/if}
  {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
  {#if !geladen}
    <Skelett text="Kontaktanfragen werden geladen" anzahl={2} />
  {:else}
  {#each anfragen as a (a.gruppe)}
    <div class="karte anfrage">
      <div>
        <h3>{a.name}</h3>
        <p>Eingegangen am {datum(a.eingegangen)}</p>
      </div>
      <div class="zeile">
        <button class="knopf" type="button" disabled={laeuft !== ""} onclick={() => entscheiden(a, true)}>Annehmen</button>
        <button class="knopf zweit" type="button" disabled={laeuft !== ""} onclick={() => entscheiden(a, false)}>Ablehnen</button>
      </div>
    </div>
  {:else}
    <div class="karte"><p>Keine offenen Anfragen.</p></div>
  {/each}
  {/if}
</section>

<style>
  .anfragen { display: grid; gap: .75rem; max-width: 40rem; }
  .anfragen h1 { margin: .25rem 0 0; }
  .leise { color: var(--leise); margin: 0; }
  .anfrage { display: grid; gap: .75rem; }
  @media (min-width: 40rem) {
    .anfrage { grid-template-columns: minmax(0, 1fr) auto; align-items: center; }
  }
</style>
