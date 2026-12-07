import { describe, expect, it } from "vitest";
import { mobilesSystem } from "./geraet";

describe("mobilesSystem", () => {
  it("erkennt iPhone, iPad und Android", () => {
    expect(mobilesSystem("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15")).toBe("ios");
    expect(mobilesSystem("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", 5)).toBe("ios");
    expect(mobilesSystem("Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 Chrome/140 Mobile")).toBe("android");
  });
  it("Desktop ist kein mobiles System", () => {
    expect(mobilesSystem("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", 0)).toBe("anderes");
    expect(mobilesSystem("Mozilla/5.0 (X11; Linux x86_64) Chrome/140")).toBe("anderes");
  });
});
