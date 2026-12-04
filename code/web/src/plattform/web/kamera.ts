// Web camera: getUserMedia for the stream, QR reading via the BarcodeDetector API where the
// browser offers it, otherwise via the bundled jsQR decoder (Apache-2.0, loaded on demand).
import type { Kamera } from "../typen";

interface Detektor {
  detect(quelle: CanvasImageSource): Promise<{ rawValue: string }[]>;
}
type DetektorKlasse = new (o: { formats: string[] }) => Detektor;

function klasse(): DetektorKlasse | undefined {
  return (globalThis as { BarcodeDetector?: DetektorKlasse }).BarcodeDetector;
}

/** Largest side the fallback decoder looks at (keeps jsQR fast on big photos). */
const MAX_SEITE = 1024;

async function mitJsqr(quelle: CanvasImageSource, breite: number, hoehe: number): Promise<string | null> {
  if (!breite || !hoehe) return null;
  const faktor = Math.min(1, MAX_SEITE / Math.max(breite, hoehe));
  const b = Math.round(breite * faktor);
  const h = Math.round(hoehe * faktor);
  const leinwand = new OffscreenCanvas(b, h);
  const ctx = leinwand.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  ctx.drawImage(quelle, 0, 0, b, h);
  const bild = ctx.getImageData(0, 0, b, h);
  const { default: jsQR } = await import("jsqr");
  return jsQR(bild.data, b, h)?.data || null;
}

async function lesen(quelle: CanvasImageSource, breite: number, hoehe: number): Promise<string | null> {
  const K = klasse();
  if (K) {
    try {
      const [treffer] = await new K({ formats: ["qr_code"] }).detect(quelle);
      if (treffer) return treffer.rawValue;
    } catch {
      /* fall through to the bundled decoder */
    }
  }
  return mitJsqr(quelle, breite, hoehe);
}

export class WebKamera implements Kamera {
  verfuegbar(): boolean {
    return typeof navigator !== "undefined" && typeof navigator.mediaDevices?.getUserMedia === "function";
  }

  async oeffnen(video: HTMLVideoElement): Promise<() => void> {
    const strom = await navigator.mediaDevices.getUserMedia({
      video: { facingMode: "environment" },
      audio: false,
    });
    video.srcObject = strom;
    video.muted = true;
    video.playsInline = true;
    await video.play();
    return () => {
      for (const t of strom.getTracks()) t.stop();
      video.srcObject = null;
    };
  }

  async qrLesen(quelle: HTMLVideoElement): Promise<string | null> {
    if (quelle.readyState < 2) return null;
    return lesen(quelle, quelle.videoWidth, quelle.videoHeight);
  }

  async qrAusBild(bild: Blob): Promise<string | null> {
    const bitmap = await createImageBitmap(bild);
    try {
      return await lesen(bitmap, bitmap.width, bitmap.height);
    } finally {
      bitmap.close();
    }
  }
}
