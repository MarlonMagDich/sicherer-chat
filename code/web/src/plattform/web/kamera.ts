// Web camera stub: QR reading via the BarcodeDetector API where the browser offers it;
// camera access and a fallback decoder follow with BA-06.
import type { Kamera } from "../typen";

interface Detektor {
  detect(quelle: HTMLVideoElement): Promise<{ rawValue: string }[]>;
}
type DetektorKlasse = new (o: { formats: string[] }) => Detektor;

function klasse(): DetektorKlasse | undefined {
  return (globalThis as { BarcodeDetector?: DetektorKlasse }).BarcodeDetector;
}

export class WebKamera implements Kamera {
  verfuegbar(): boolean {
    return klasse() !== undefined;
  }

  async qrLesen(quelle: HTMLVideoElement): Promise<string | null> {
    const K = klasse();
    if (!K) return null;
    const [treffer] = await new K({ formats: ["qr_code"] }).detect(quelle);
    return treffer?.rawValue ?? null;
  }
}
