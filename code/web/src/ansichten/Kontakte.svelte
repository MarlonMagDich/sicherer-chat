<script lang="ts">
  // Contacts hub: list and the add paths (QR, username, invite code).
  import { onMount } from "svelte";
  import type { Konto } from "../lib/konto";
  import type { Kontakt } from "../lib/kontakte";
  import Anfragen from "./Anfragen.svelte";
  import KontaktCode from "./KontaktCode.svelte";
  import KontaktName from "./KontaktName.svelte";
  import KontaktQr from "./KontaktQr.svelte";

  interface Props {
    konto: Konto;
    /** Code from a `#kontakt=…` link: opens the redeem form prefilled. */
    kontaktcode?: string;
    codeVerbraucht?: () => void;
  }
  let { konto, kontaktcode = "", codeVerbraucht }: Props = $props();

  type Seite = "liste" | "qr" | "name" | "code" | "anfragen";
  // svelte-ignore state_referenced_locally
  let seite: Seite = $state(kontaktcode ? "code" : "liste");
  // svelte-ignore state_referenced_locally
  const vorgabe = kontaktcode;
  onMount(() => codeVerbraucht?.());
  let kontakte: Kontakt[] = $state([]);
  let anfragen = $state(0);

  async function laden() {
    kontakte = await konto.kontakte.alle();
    anfragen = (await konto.beziehungen.anfragen()).length;
  }
  void laden();
  $effect(() => {
    const neu = () => void laden();
    konto.ereignisse.addEventListener("kontakte", neu);
    return () => konto.ereignisse.removeEventListener("kontakte", neu);
  });

  function zurueck() {
    seite = "liste";
    void laden();
  }
</script>

{#if seite === "qr"}
  <KontaktQr {konto} {zurueck} />
{:else if seite === "name"}
  <KontaktName {konto} {zurueck} />
{:else if seite === "code"}
  <KontaktCode {konto} {zurueck} {vorgabe} />
{:else if seite === "anfragen"}
  <Anfragen {konto} {zurueck} />
{:else}
  <section class="kontakte" aria-labelledby="kontakte-titel">
    <h1 id="kontakte-titel">Kontakte</h1>
    <div class="zeile">
      <button class="knopf" type="button" onclick={() => (seite = "qr")}>Persönlich (QR)</button>
      <button class="knopf zweit" type="button" onclick={() => (seite = "name")}>Per Benutzername</button>
      <button class="knopf zweit" type="button" onclick={() => (seite = "code")}>Per Einladungscode</button>
      {#if anfragen > 0}
        <button class="knopf zweit" type="button" onclick={() => (seite = "anfragen")}>Anfragen ({anfragen})</button>
      {/if}
    </div>
    {#each kontakte as k (k.gruppe)}
      <div class="karte"><h3>{k.name}</h3></div>
    {:else}
      <div class="karte"><p>Noch keine Kontakte.</p></div>
    {/each}
  </section>
{/if}

<style>
  .kontakte { display: grid; gap: .75rem; max-width: 40rem; }
</style>
