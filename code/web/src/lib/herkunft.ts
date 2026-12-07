// Where the API lives and which origin share links use. The web build talks to its own origin;
// the app shells (origin https://localhost / capacitor://localhost) talk to the public site, and
// invite/contact links must point there too.
import { erkennen } from "../plattform";

export const OEFFENTLICH = "https://chat.marlonmagdich.de";

export function apiBasis(umgebung?: string): string {
  return erkennen().nativ ? OEFFENTLICH : (umgebung ?? "");
}

export function linkHerkunft(): string {
  return erkennen().nativ ? OEFFENTLICH : location.origin;
}
