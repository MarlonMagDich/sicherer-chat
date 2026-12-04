import jsQR from "jsqr";
import qrcode from "qrcode-generator";
import { describe, expect, it } from "vitest";
import { codeNormal, qrKodieren, qrLesen, rahmenKodieren, rahmenLesen } from "./beziehung";

describe("Beziehung – Formate", () => {
  it("QR-Inhalt hin und zurück, fremde Codes abgelehnt", () => {
    const q = { name: "anna.b_1", fingerabdruck: new Uint8Array(16).fill(7), geheimnis: new Uint8Array(16).fill(9) };
    const t = qrKodieren(q);
    expect(qrLesen(t)).toEqual(q);
    expect(qrLesen("https://example.org")).toBeUndefined();
    expect(qrLesen(t.replace("anna", "Anna"))).toBeUndefined();
    expect(qrLesen(t + ":x")).toBeUndefined();
    expect(qrLesen(t.slice(0, -4))).toBeUndefined();
  });

  it("Rahmen hin und zurück", () => {
    const r = { weg: "code" as const, geheimnis: new Uint8Array([1, 2]), welcome: new Uint8Array([5, 6, 7]) };
    expect(rahmenLesen(rahmenKodieren(r))).toEqual(r);
    expect(() => rahmenLesen(new Uint8Array([2, 1, 0, 0]))).toThrow();
    expect(() => rahmenLesen(new Uint8Array([1, 9, 0, 0]))).toThrow();
  });

  it("Code-Normalform wie der Server", () => {
    expect(codeNormal(" ABCD-EFGH ijkl Oo ")).toBe("abcdefgh1jk100");
  });
});

it("der mitgelieferte Decoder liest den eigenen QR-Code", () => {
  const text = qrKodieren({
    name: "bert",
    fingerabdruck: new Uint8Array(16).fill(1),
    geheimnis: new Uint8Array(16).fill(2),
  });
  const q = qrcode(0, "M");
  q.addData(text);
  q.make();
  const n = q.getModuleCount();
  const px = 4;
  const seite = (n + 8) * px;
  const daten = new Uint8ClampedArray(seite * seite * 4).fill(255);
  for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++)
      if (q.isDark(y, x))
        for (let dy = 0; dy < px; dy++)
          for (let dx = 0; dx < px; dx++) {
            const i = (((y + 4) * px + dy) * seite + (x + 4) * px + dx) * 4;
            daten.fill(0, i, i + 3);
          }
  expect(jsQR(daten, seite, seite)?.data).toBe(text);
});
