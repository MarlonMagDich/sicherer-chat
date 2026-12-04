import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { initSync, gateRundlauf } from "./pkg/kern.js";

describe("kern (wasm)", () => {
  it("runs the OpenMLS 0x004E + ML-DSA-65 gate", () => {
    initSync({ module: readFileSync(new URL("./pkg/kern_bg.wasm", import.meta.url)) });
    expect(gateRundlauf()).toMatch(/^ok: suite 0x004E, 6 messages, epoch 3, 3 members/);
  });
});
