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

  let suche = $state("");
  const gefiltert = $derived.by(() => {
    const t = suche.trim().toLocaleLowerCase("de");
    return t ? kontakte.filter((k) => k.name.toLocaleLowerCase("de").includes(t)) : kontakte;
  });
  const ZUSTAND = {
    verifiziert: "Verifiziert",
    unverifiziert: "Nicht verifiziert",
    schluessel_geaendert: "Schlüssel geändert",
  } as const;

  let loeschenFragen = $state(false);
  let loeschenLaeuft = $state(false);
  let loeschenFehler = $state("");
  async function loeschen() {
    if (!gewaehlt) return;
    loeschenLaeuft = true;
    loeschenFehler = "";
    try {
      await konto.kontaktLoeschen(gewaehlt.gruppe);
      gewaehlt = undefined;
      zurueck();
    } catch (f) {
      loeschenFehler = f instanceof Error && f.name !== "Error" ? f.message : "Der Kontakt konnte nicht gelöscht werden.";
    } finally {
      loeschenLaeuft = false;
    }
  }

  function zurueck() {
    loeschenFragen = false;
    loeschenFehler = "";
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
    <div class="karte gefahrzone">
      <h3>Kontakt löschen</h3>
      <p>Der gemeinsame Chat wird auf dem Server und auf diesem Gerät entfernt. {gewaehlt.name} kann dir danach nicht mehr schreiben, bis ihr euch neu hinzufügt.</p>
      {#if loeschenFragen}
        <div class="zeile abstand">
          <button class="knopf gefahr" type="button" onclick={loeschen} disabled={loeschenLaeuft}>
            {loeschenLaeuft ? "Wird gelöscht …" : "Endgültig löschen"}
          </button>
          <button class="knopf zweit" type="button" onclick={() => (loeschenFragen = false)}>Abbrechen</button>
        </div>
      {:else}
        <div class="zeile abstand">
          <button class="knopf zweit" type="button" onclick={() => (loeschenFragen = true)}>Kontakt löschen</button>
        </div>
      {/if}
      {#if loeschenFehler}<p class="fehlertext" role="alert">{loeschenFehler}</p>{/if}
    </div>
  </section>
{:else}
  <section class="kontakte" aria-labelledby="kontakte-titel">
    <h1 id="kontakte-titel">Kontakte</h1>
    {#if anfragen > 0}
      <button class="karte hinweis" type="button" onclick={() => (seite = "anfragen")}>
        <h3>{anfragen === 1 ? "1 neue Kontaktanfrage" : `${anfragen} neue Kontaktanfragen`}</h3>
        <p>Ansehen und annehmen oder ablehnen</p>
      </button>
    {/if}
    <div class="karte">
      <h3>Kontakt hinzufügen</h3>
      <div class="zeile abstand">
        <button class="knopf" type="button" onclick={() => (seite = "qr")}>Persönlich (QR)</button>
        <button class="knopf zweit" type="button" onclick={() => (seite = "name")}>Per Benutzername</button>
        <button class="knopf zweit" type="button" onclick={() => (seite = "code")}>Per Einladungscode</button>
      </div>
    </div>
    {#if kontakte.length > 0}
      <div class="feld suche">
        <label for="kontakt-suche">Kontakte durchsuchen</label>
        <input id="kontakt-suche" type="search" bind:value={suche} autocomplete="off" spellcheck="false"
          placeholder="Name" />
        <p class="info">Die Suche läuft nur auf diesem Gerät.</p>
      </div>
    {/if}
    <ul class="liste" aria-label="Kontaktliste">
      {#each gefiltert as k (k.gruppe)}
        <li>
          <button class="eintrag" type="button" onclick={() => ((gewaehlt = k), (seite = "kontakt"))}>
            <span class="name">{k.name}</span>
            <span class="marke {k.zustand}">{ZUSTAND[k.zustand]}</span>
          </button>
        </li>
      {:else}
        <li class="leer">{kontakte.length ? "Kein Kontakt passt zur Suche." : "Noch keine Kontakte."}</li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .kontakte { display: grid; gap: .75rem; max-width: 40rem; }
  .kontakte h1 { margin: 0 0 .25rem; }
  .abstand { margin-top: .75rem; }
  .warnbanner, .gefahrzone { border-color: var(--gefahr); }
  .hinweis { text-align: left; font: inherit; color: inherit; cursor: pointer; border-color: var(--text); }
  .suche { margin-top: .5rem; }
  .liste { list-style: none; margin: 0; padding: 0; display: grid; gap: .5rem; }
  .eintrag {
    width: 100%; display: flex; align-items: center; justify-content: space-between; gap: .75rem;
    font: inherit; color: var(--text); text-align: left; cursor: pointer; min-height: 52px;
    background: var(--fl); border: 1px solid var(--rand); border-radius: var(--radius); padding: .7rem 1rem;
  }
  .eintrag:hover { border-color: var(--rand-hover); }
  .eintrag .name { font-weight: 600; overflow-wrap: anywhere; }
  .leer { color: var(--leise); padding: .5rem 0; }
  .warnbanner h3 { color: var(--gefahr); }
</style>
