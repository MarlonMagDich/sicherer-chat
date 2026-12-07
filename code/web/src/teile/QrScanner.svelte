<script lang="ts">
  // QR scanner: rear camera via plattform.Kamera, or a photo / screenshot of the code.
  // `gelesen` gets every recognised text and its source; returning true stops the camera. Only a
  // live camera scan may verify anything (PC-03): a photo can be a forwarded screenshot.
  import { onDestroy } from "svelte";
  import type { Kamera } from "../plattform";

  interface Props {
    kamera: Kamera;
    gelesen: (text: string, quelle: "kamera" | "foto") => Promise<boolean>;
    /** Error text from outside (shown under the buttons). */
    fehler?: string;
  }
  let { kamera, gelesen, fehler = $bindable("") }: Props = $props();

  let video: HTMLVideoElement | undefined = $state();
  let laeuft = $state(false);
  let stoppen: (() => void) | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  export function beenden() {
    clearTimeout(timer);
    stoppen?.();
    stoppen = undefined;
    laeuft = false;
  }

  async function starten() {
    fehler = "";
    if (kamera.scannen) {
      // Native system scanner (apps): one scan per tap, still a live camera scan.
      const text = await kamera.scannen().catch(() => {
        fehler = "Der Scanner ließ sich nicht öffnen. Du kannst stattdessen ein Foto des QR-Codes wählen.";
        return null;
      });
      if (text) await gelesen(text, "kamera");
      return;
    }
    if (!video) return;
    try {
      stoppen = await kamera.oeffnen(video);
    } catch {
      fehler = "Die Kamera ließ sich nicht öffnen. Du kannst stattdessen ein Foto des QR-Codes wählen.";
      return;
    }
    laeuft = true;
    const runde = async () => {
      if (!laeuft || !video) return;
      const text = await kamera.qrLesen(video).catch(() => null);
      if (text && (await gelesen(text, "kamera"))) {
        beenden();
        return;
      }
      timer = setTimeout(runde, 250);
    };
    void runde();
  }

  async function bildGewaehlt(e: Event) {
    const eingabe = e.currentTarget as HTMLInputElement;
    const datei = eingabe.files?.[0];
    eingabe.value = "";
    if (!datei) return;
    fehler = "";
    const text = await kamera.qrAusBild(datei).catch(() => null);
    if (!text) {
      fehler = "Auf dem Bild wurde kein QR-Code erkannt.";
      return;
    }
    if (await gelesen(text, "foto")) beenden();
  }

  onDestroy(beenden);
</script>

<!-- svelte-ignore a11y_media_has_caption -->
<video bind:this={video} class="vorschau" class:aktiv={laeuft} aria-label="Kamerabild"></video>
<div class="zeile">
  {#if laeuft}
    <button class="knopf zweit" type="button" onclick={beenden}>Kamera stoppen</button>
  {:else if kamera.verfuegbar()}
    <button class="knopf" type="button" onclick={starten}>Kamera starten</button>
  {/if}
  <label class="knopf zweit datei">
    Foto wählen
    <input type="file" accept="image/*" onchange={bildGewaehlt} data-test="qr-bild" />
  </label>
</div>
{#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}

<style>
  .vorschau { display: none; width: 100%; max-width: 22rem; border-radius: var(--radius); margin: .75rem 0; background: #000; }
  .vorschau.aktiv { display: block; }
  .zeile { margin-top: .5rem; }
  .datei { position: relative; overflow: hidden; display: inline-flex; align-items: center; cursor: pointer; }
  .datei input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
</style>
