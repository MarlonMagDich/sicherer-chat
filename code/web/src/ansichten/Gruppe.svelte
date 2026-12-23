<script lang="ts">
  // Group info (R-06): members with role and trust mark, rename / admin roles / remove for
  // admins, add members, leave. Every change is one MLS commit; the kern checks the admin role.
  import type { Konto } from "../lib/konto";
  import type { Kontakt } from "../lib/kontakte";
  import { MAX_GRUPPENNAME, MAX_MITGLIEDER, mitgliedArt, type Gruppeneintrag, type Gruppenmitglied } from "../lib/gruppen";
  import GruppeNeu from "./GruppeNeu.svelte";
  import Melden from "./Melden.svelte";
  import Quittungen from "../teile/Quittungen.svelte";
  import Skelett from "../teile/Skelett.svelte";

  interface Props {
    konto: Konto;
    gruppe: string;
    zurueck: () => void;
    /** The group was removed locally (after leaving / being removed). */
    entfernt: () => void;
  }
  let { konto, gruppe, zurueck, entfernt }: Props = $props();

  let eintrag: Gruppeneintrag | undefined = $state();
  let kontakte: Kontakt[] = $state([]);
  let beendet = $state(false);
  let seite: "info" | "hinzufuegen" | "melden" = $state("info");
  let gemeldetHinweis = $state(false);
  let fehler = $state("");
  let laeuft = $state(false);
  let neuerName = $state("");
  let umbenennenOffen = $state(false);
  let verlassenFragen = $state(false);
  let offen = $state(""); // member whose actions are shown

  async function laden() {
    eintrag = await konto.gruppen.zuGruppe(gruppe);
    kontakte = await konto.kontakte.alle();
    beendet = (await konto.nachrichten.chat(gruppe)).beendet === true;
  }
  void laden();
  $effect(() => {
    const beiChat = (e: Event) => {
      if ((e as CustomEvent<string>).detail === gruppe) void laden();
    };
    konto.nachrichten.ereignisse.addEventListener("chat", beiChat);
    return () => konto.nachrichten.ereignisse.removeEventListener("chat", beiChat);
  });

  async function ausfuehren(f: () => Promise<void>) {
    fehler = "";
    laeuft = true;
    try {
      await f();
      await laden();
    } catch (e) {
      fehler = e instanceof Error ? e.message : "Das hat nicht geklappt.";
    } finally {
      laeuft = false;
    }
  }

  const umbenennen = () =>
    ausfuehren(async () => {
      await konto.nachrichten.umbenennen(gruppe, neuerName);
      umbenennenOffen = false;
    });
  const adminSetzen = (m: Gruppenmitglied, admin: boolean) =>
    ausfuehren(async () => {
      await konto.nachrichten.adminSetzen(gruppe, m.identitaet, admin);
      offen = "";
    });
  const entfernen = (m: Gruppenmitglied) =>
    ausfuehren(async () => {
      await konto.nachrichten.mitgliedEntfernen(gruppe, m.identitaet);
      offen = "";
    });
  const verlassen = () =>
    ausfuehren(async () => {
      await konto.nachrichten.verlassen(gruppe);
      verlassenFragen = false;
    });
  const loeschen = () =>
    ausfuehren(async () => {
      await konto.nachrichten.gruppeEntfernen(gruppe);
      entfernt();
    });

  const admins = $derived(eintrag?.mitglieder.filter((m) => m.admin).length ?? 0);
</script>

{#if seite === "melden"}
  <Melden {konto} {gruppe} zurueck={() => (seite = "info")} gemeldet={() => ((seite = "info"), (gemeldetHinweis = true))} />
{:else if seite === "hinzufuegen" && eintrag}
  <GruppeNeu {konto} gruppe={eintrag} fertig={() => { seite = "info"; void laden(); }} zurueck={() => (seite = "info")} />
{:else}
  <section class="gruppe" aria-labelledby="gruppe-titel">
    <div class="zeile">
      <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
    </div>
    <h1 id="gruppe-titel">{eintrag?.name ?? "Gruppe"}</h1>

    {#if eintrag}
      {#if beendet}
        <div class="karte">
          <h3>Du bist nicht mehr in dieser Gruppe</h3>
          <p>Du bekommst keine neuen Nachrichten mehr. Du kannst die Gruppe von diesem Gerät löschen.</p>
          <div class="zeile abstand">
            <button class="knopf gefahr" type="button" onclick={loeschen} disabled={laeuft}>Gruppe löschen</button>
          </div>
        </div>
      {:else if eintrag.verlassen}
        <div class="karte hinweis" role="status">
          <p>Du verlässt die Gruppe. Sobald ein anderes Mitglied online ist, wird das abgeschlossen.</p>
        </div>
      {/if}

      {#if eintrag.admin && !beendet && !eintrag.verlassen}
        <div class="karte">
          {#if umbenennenOffen}
            <form class="formular" onsubmit={(e) => { e.preventDefault(); void umbenennen(); }}>
              <div class="feld">
                <label for="gruppe-umbenennen">Neuer Gruppenname</label>
                <input id="gruppe-umbenennen" type="text" maxlength={MAX_GRUPPENNAME} bind:value={neuerName} required />
              </div>
              <div class="zeile">
                <button class="knopf" type="submit" disabled={laeuft}>Speichern</button>
                <button class="knopf zweit" type="button" onclick={() => (umbenennenOffen = false)}>Abbrechen</button>
              </div>
            </form>
          {:else}
            <div class="zeile">
              <button class="knopf zweit" type="button" onclick={() => ((neuerName = eintrag?.name ?? ""), (umbenennenOffen = true))}>Umbenennen</button>
              <button class="knopf zweit" type="button" onclick={() => (seite = "hinzufuegen")} disabled={eintrag.mitglieder.length >= MAX_MITGLIEDER}>Mitglieder hinzufügen</button>
            </div>
          {/if}
        </div>
      {/if}

      <h2 class="unterkopf">{eintrag.mitglieder.length} {eintrag.mitglieder.length === 1 ? "Mitglied" : "Mitglieder"}</h2>
      <ul class="liste" aria-label="Mitglieder">
        {#each eintrag.mitglieder as m (m.identitaet)}
          {@const art = mitgliedArt(m, kontakte)}
          <li class="mitglied">
            <div class="kopf">
              <span class="name">{m.eigen ? `${m.name} (du)` : m.name}</span>
              <span class="marken">
                {#if m.admin}<span class="marke verifiziert">Admin</span>{/if}
                {#if !m.eigen}<span class="marke {art.kontakt ? art.zustand : 'unverifiziert'}">{art.marke}</span>{/if}
                {#if art.warnung}<span class="marke schluessel_geaendert">{art.warnung}</span>{/if}
              </span>
              {#if eintrag.admin && !m.eigen && !beendet && !eintrag.verlassen}
                <button class="knopf zweit klein" type="button" aria-expanded={offen === m.identitaet}
                  onclick={() => (offen = offen === m.identitaet ? "" : m.identitaet)}>Ändern</button>
              {/if}
            </div>
            {#if offen === m.identitaet}
              <div class="zeile aktionen">
                {#if m.admin}
                  <button class="knopf zweit klein" type="button" onclick={() => adminSetzen(m, false)} disabled={laeuft}>Admin-Rolle entziehen</button>
                {:else}
                  <button class="knopf zweit klein" type="button" onclick={() => adminSetzen(m, true)} disabled={laeuft}>Zum Admin machen</button>
                {/if}
                <button class="knopf gefahr klein" type="button" onclick={() => entfernen(m)} disabled={laeuft}>Aus der Gruppe entfernen</button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>

      {#if !beendet && !eintrag.verlassen}
        <div class="karte"><Quittungen {konto} {gruppe} /></div>
      {/if}

      <div class="karte">
        <h3>Melden</h3>
        <p>Schicke ausgewählte Nachrichten dieser Gruppe verschlüsselt an den Betreiber, etwa bei Spam oder Belästigung.</p>
        <div class="zeile abstand">
          <button class="knopf zweit" type="button" onclick={() => ((gemeldetHinweis = false), (seite = "melden"))}>Gruppe melden</button>
        </div>
        {#if gemeldetHinweis}<p class="info" role="status">Danke für deine Meldung.</p>{/if}
      </div>

      {#if !beendet && !eintrag.verlassen}
        <div class="karte gefahrzone">
          {#if verlassenFragen}
            <p>Willst du die Gruppe wirklich verlassen? Du bekommst danach keine Nachrichten mehr.</p>
            {#if eintrag.admin && admins === 1 && eintrag.mitglieder.length > 1}
              <p class="info">Du bist der einzige Admin. Ernenne zuerst ein anderes Mitglied zum Admin.</p>
            {/if}
            <div class="zeile abstand">
              <button class="knopf gefahr" type="button" onclick={verlassen} disabled={laeuft}>Gruppe verlassen</button>
              <button class="knopf zweit" type="button" onclick={() => (verlassenFragen = false)}>Abbrechen</button>
            </div>
          {:else}
            <div class="zeile">
              <button class="knopf zweit" type="button" onclick={() => (verlassenFragen = true)}>Gruppe verlassen</button>
            </div>
          {/if}
        </div>
      {/if}
      {#if laeuft}<p class="info" role="status">Bitte warten …</p>{/if}
      {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
    {:else}
      <Skelett text="Gruppe wird geladen" />
    {/if}
  </section>
{/if}

<style>
  .gruppe { display: grid; gap: .75rem; max-width: 40rem; }
  .gruppe h1 { margin: 0; overflow-wrap: anywhere; }
  .unterkopf { font-size: 1rem; margin: .5rem 0 0; }
  .liste { list-style: none; margin: 0; padding: 0; display: grid; gap: .4rem; }
  .mitglied {
    display: grid; gap: .5rem; padding: .6rem .9rem; min-height: 48px;
    border: 1px solid var(--rand); border-radius: var(--radius); background: var(--fl);
  }
  .kopf { display: flex; align-items: center; gap: .6rem; flex-wrap: wrap; min-width: 0; }
  .name { flex: 1 1 8rem; min-width: 0; font-weight: 600; overflow-wrap: anywhere; }
  .marken { display: flex; gap: .35rem; flex-wrap: wrap; }
  .aktionen { flex-wrap: wrap; }
</style>
