// Native `Kamera`: Google's on-device code scanner (ML Kit, no camera permission for the app);
// QR from a photo uses the same decoder as the web build.
import { BarcodeFormat, BarcodeScanner } from "@capacitor-mlkit/barcode-scanning";
import type { Kamera } from "../typen";
import { WebKamera } from "../web/kamera";

export class NativKamera implements Kamera {
  private web = new WebKamera();

  verfuegbar(): boolean {
    return true;
  }

  async scannen(): Promise<string | null> {
    const { available } = await BarcodeScanner.isGoogleBarcodeScannerModuleAvailable();
    if (!available) await BarcodeScanner.installGoogleBarcodeScannerModule();
    const { barcodes } = await BarcodeScanner.scan({ formats: [BarcodeFormat.QrCode] });
    return barcodes[0]?.rawValue ?? null;
  }

  oeffnen(): Promise<() => void> {
    return Promise.reject(new Error("nativ: scannen() verwenden"));
  }

  async qrLesen(): Promise<string | null> {
    return null;
  }

  qrAusBild(bild: Blob): Promise<string | null> {
    return this.web.qrAusBild(bild);
  }
}
