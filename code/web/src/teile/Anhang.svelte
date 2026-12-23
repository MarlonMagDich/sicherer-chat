<script lang="ts">
  // Attachment in a chat bubble (R-07): images are downloaded, checked and decrypted on this
  // device and shown from a local blob URL; other files get „Speichern“. The sender's small
  // thumbnail is shown (also as a blob URL) until the image is there. Nothing is ever rendered
  // from the server.
  import type { Konto } from "../lib/konto";
  import type { Nachricht } from "../lib/nachrichten";
  import Skelett from "./Skelett.svelte";
  import { dateinameSauber, groesseText, istBild } from "../lib/dateien";

  interface Props {
    konto: Konto;
    gruppe: string;
    n: Nachricht;
  }
  let { konto, gruppe, n }: Props = $props();

  const datei = $derived(n.datei!);
  const bild = $derived(istBild(datei.typ));
  let url = $state("");
  let vorschau = $state("");
  let fehler = $state("");
  let laedt = $state(false);

  function blobUrl(daten: Uint8Array, typ: string): string {
    return URL.createObjectURL(new Blob([Uint8Array.from(daten)], { type: typ }));
  }

  $effect(() => {
    const v = datei.vorschau;
    if (!v || url) return;
    const [kopf, inhalt] = v.split(",", 2);
    const typ = /^data:(image\/(?:jpeg|webp));base64$/u.exec(kopf ?? "")?.[1];
    if (!typ || !inhalt) return;
    const u = blobUrl(Uint8Array.from(atob(inhalt), (c) => c.charCodeAt(0)), typ);
    vorschau = u;
    return () => URL.revokeObjectURL(u);
  });
  $effect(() => () => {
    if (url) URL.revokeObjectURL(url);
  });

  async function laden(): Promise<string | undefined> {
    if (url) return url;
    fehler = "";
    laedt = true;
    try {
      const daten = await konto.nachrichten.dateiLaden(gruppe, n.id);
      url = blobUrl(daten, bild ? datei.typ : "application/octet-stream");
      return url;
    } catch (e) {
      fehler = e instanceof Error ? e.message : "Die Datei konnte nicht geladen werden.";
      return undefined;
    } finally {
      laedt = false;
    }
  }

  // Images load right away (that also lets the server drop the blob after every recipient).
  $effect(() => {
    if (bild && !url && !fehler) void laden();
  });

  async function speichern() {
    const u = await laden();
    if (!u) return;
    const a = document.createElement("a");
    a.href = u;
    a.download = dateinameSauber(datei.name);
    a.rel = "noopener";
    document.body.append(a);
    a.click();
    a.remove();
  }
</script>

<div class="anhang" class:bild>
  {#if bild && (url || vorschau)}
    <img src={url || vorschau} alt={dateinameSauber(datei.name)} class:unscharf={!url} decoding="async" />
  {/if}
  {#if bild && !url && !vorschau && !fehler}
    <Skelett art="flaeche" text="Bild wird geladen" />
  {/if}
  <div class="datei">
    <span class="name">{dateinameSauber(datei.name)}</span>
    <span class="groesse">{groesseText(datei.groesse)}</span>
    <button class="knopf zweit klein" type="button" onclick={speichern} disabled={laedt}>
      Speichern
    </button>
  </div>
  {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
</div>

<style>
  .anhang { display: grid; gap: .4rem; min-width: 0; }
  img {
    display: block; max-width: min(100%, 20rem); max-height: 20rem; width: auto; height: auto;
    border-radius: calc(var(--radius) - 2px); background: var(--bg);
  }
  img.unscharf { filter: blur(6px); min-width: 8rem; min-height: 6rem; object-fit: cover; }
  .datei { display: flex; align-items: center; gap: .5rem; flex-wrap: wrap; min-width: 0; }
  .name { font-weight: 600; overflow-wrap: anywhere; min-width: 0; flex: 1 1 8rem; }
  .groesse { color: inherit; opacity: .8; font-size: .85rem; }
  .fehlertext { margin: 0; }
</style>
