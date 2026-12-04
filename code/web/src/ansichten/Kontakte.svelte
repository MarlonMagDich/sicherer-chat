<script lang="ts">
  // Contacts hub: list and the add paths (QR, username, invite code).
  import { onMount } from "svelte";
  import type { Konto } from "../lib/konto";
  import type { Kontakt } from "../lib/kontakte";
  import Anfragen from "./Anfragen.svelte";
  import KontaktCode from "./KontaktCode.svelte";
  import KontaktName from "./KontaktName.svelte";
  import KontaktQr from "./KontaktQr.svelte";
  import Sicherheitsnummer from "./Sicherheitsnummer.svelte";

  interface Props {
    konto: Konto;
    /** Code from a `#kontakt=…` link: opens the redeem form prefilled. */
    kontaktcode?: string;
    codeVerbraucht?: () => void;
  }
  let { konto, kontaktcode = "", codeVerbraucht }: Props = $props();

  type Seite = "liste" | "qr" | "name" | "code" | "anfragen" | "kontakt";
  // svelte-ignore state_referenced_locally
  let seite: Seite = $state(kontaktcode ? "code" : "liste");
  // svelte-ignore state_referenced_locally
  const vorgabe = kontaktcode;
  onMount(() => codeVerbraucht?.());
  let kontakte: Kontakt[] = $state([]);
  let anfragen = $state(0);
  let gewaehlt: Kontakt | undefined = $state();

  async function laden() {
    kontakte = await konto.schluesselPruefen();
    if (gewaehlt) gewaehlt = kontakte.find((k) => k.gruppe === gewaehlt?.gruppe);
    anfragen = (await konto.beziehungen.anfragen()).length;
  }
  void laden();
  $effect(() => {
    const neu = () => void laden();
    konto.ereignisse.addEventListener("kontakte", neu);
    return () => konto.ereignisse.removeEventListener("kontakte", neu);
  });

  let bestaetigenFehler = $state("");
  async function bestaetigenKlick() {
    if (!gewaehlt) return;
    bestaetigenFehler = "";
    try {
      gewaehlt = await konto.schluesselBestaetigen(gewaehlt.gruppe);
      await laden();
    } catch {
      bestaetigenFehler = "Das hat nicht geklappt.";
    }
  }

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
{:else if seite === "kontakt" && gewaehlt}
  <section class="kontakte" aria-labelledby="kontakt-titel">
    <div class="zeile">
      <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
    </div>
    <h1 id="kontakt-titel">{gewaehlt.name}</h1>
    {#if gewaehlt.zustand === "schluessel_geaendert"}
      <div class="karte warnbanner" role="alert">
        <h3>Schlüssel geändert</h3>
        <p>
          Die Schlüssel von {gewaehlt.name} haben sich geändert – etwa durch ein neues Gerät oder eine Neuinstallation,
          im schlimmsten Fall durch einen Angriff. Der Chat ist pausiert, bis du die Änderung bestätigst.
          {#if gewaehlt.vorher === "verifiziert"}Danach müsst ihr euch erneut verifizieren.{/if}
        </p>
        <div class="zeile">
          <button class="knopf" type="button" onclick={bestaetigenKlick}>Bestätigen</button>
        </div>
        {#if bestaetigenFehler}<p class="fehlertext">{bestaetigenFehler}</p>{/if}
      </div>
    {/if}
    <div class="karte">
      {#key gewaehlt.identitaet}
        <Sicherheitsnummer {konto} kontakt={gewaehlt} geaendert={(k) => (gewaehlt = k)} />
      {/key}
    </div>
  </section>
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
      <button class="karte" type="button" onclick={() => ((gewaehlt = k), (seite = "kontakt"))}><h3>{k.name}</h3></button>
    {:else}
      <div class="karte"><p>Noch keine Kontakte.</p></div>
    {/each}
  </section>
{/if}

<style>
  .kontakte { display: grid; gap: .75rem; max-width: 40rem; }
  .warnbanner { border-color: var(--gefahr); }
  .warnbanner h3 { color: var(--gefahr); }
</style>
