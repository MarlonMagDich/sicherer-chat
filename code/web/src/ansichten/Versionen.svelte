<script lang="ts">
  // „Versionen“ (BA-10): the installed (pinned) version and its manifest hash next to the
  // published list, so anyone can compare with the GitHub release and a reproducible build.
  import { onMount } from "svelte";
  import { releaseLink, stand, swAktiv, veroeffentlicht, type Stand, type Veroeffentlicht } from "../lib/aktualisierung";
  import { RELEASE_SCHLUESSEL } from "../release-schluessel";
  import Skelett from "../teile/Skelett.svelte";

  interface Props {
    zurueck: () => void;
  }
  let { zurueck }: Props = $props();

  let installiert = $state<Stand | undefined>();
  let liste = $state<Veroeffentlicht[]>([]);
  let fehler = $state("");
  let laden = $state(true);
  let schluessel = $state("");

  const datum = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString("de-DE", { timeZone: "UTC" });

  onMount(async () => {
    const roh = Uint8Array.from(atob(RELEASE_SCHLUESSEL), (z) => z.charCodeAt(0));
    const h = new Uint8Array(await crypto.subtle.digest("SHA-256", roh));
    schluessel = Array.from(h, (b) => b.toString(16).padStart(2, "0")).join("");
    try {
      if (swAktiv()) installiert = await stand();
      liste = await veroeffentlicht();
    } catch {
      fehler = "Die veröffentlichten Versionen konnten nicht geladen werden.";
    } finally {
      laden = false;
    }
  });
</script>

<section class="versionen" aria-labelledby="versionen-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="versionen-titel">Versionen</h1>
  <p class="leise">
    Jede Version ist signiert. Nach der ersten Installation nutzt die App nur Versionen, deren Signatur sie geprüft hat.
    Den Prüfwert kannst du mit der Veröffentlichung auf GitHub und einem eigenen Build vergleichen.
  </p>

  <div class="karte">
    <h2>Installiert</h2>
    {#if installiert?.aktiv}
      <p>Version {installiert.aktiv}</p>
      <p class="hash"><span>Prüfwert (SHA-256)</span> <code>{installiert.manifest}</code></p>
    {:else}
      <p>Diese App-Version ist nicht als geprüfte Version installiert.</p>
    {/if}
    <p class="hash"><span>Signaturschlüssel (SHA-256)</span> <code>{schluessel}</code></p>
  </div>

  <h2>Veröffentlicht</h2>
  <p class="leise">Diese Liste stammt vom Server. Maßgeblich ist die Veröffentlichung auf GitHub.</p>
  {#if laden}
    <Skelett text="Versionen werden geladen" anzahl={2} />
  {:else if fehler}
    <p class="fehlertext" role="alert">{fehler}</p>
  {:else if liste.length === 0}
    <p class="leise">Noch keine Version veröffentlicht.</p>
  {:else}
    <ul class="liste">
      {#each liste as v, i (i)}
        {@const link = releaseLink(v.release)}
        <li class="karte">
          <h3>
            Version {v.version}
            {#if installiert?.aktiv === v.version}
              <span class={installiert.manifest === v.manifest ? "marke gut" : "marke warnung"}>
                {installiert.manifest === v.manifest ? "installiert, Prüfwert stimmt" : "installiert, Prüfwert weicht ab"}
              </span>
            {/if}
          </h3>
          <p class="leise">{datum(v.datum)}</p>
          {#if v.notizen.length}
            <ul class="notizen">{#each v.notizen as n, j (j)}<li>{n}</li>{/each}</ul>
          {/if}
          <p class="hash"><span>Prüfwert (SHA-256)</span> <code>{v.manifest}</code></p>
          <p class="hash"><span>Quellstand</span> <code>{v.commit.slice(0, 12)}</code></p>
          {#if link}
            <p><a href={link} rel="noopener noreferrer" target="_blank">Veröffentlichung auf GitHub</a></p>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .versionen { display: grid; gap: .75rem; }
  .zeile { display: flex; gap: .5rem; }
  h1 { margin: .25rem 0 0; }
  h2 { margin: 1rem 0 .25rem; }
  .karte h2 { margin-top: 0; }
  h3 { margin: 0; font-size: 1.05rem; display: flex; flex-wrap: wrap; gap: .5rem; align-items: baseline; }
  .leise { color: var(--leise); margin: 0; }
  .liste { list-style: none; padding: 0; margin: 0; display: grid; gap: .75rem; }
  .notizen { margin: .4rem 0 0; padding-left: 1.2rem; color: var(--leise); }
  .hash { display: grid; gap: .15rem; }
  .hash span { color: var(--leise); font-size: .9rem; }
  code { font-size: .85rem; overflow-wrap: anywhere; word-break: break-all; }
  .marke { font-size: .85rem; font-weight: 600; }
  .marke.gut { color: var(--gut); }
  .marke.warnung { color: var(--gefahr); }
  .klein { min-height: 40px; padding: .35rem .8rem; }
</style>
