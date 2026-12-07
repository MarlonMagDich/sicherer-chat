// Device hints for the guided registration (BA-16 T04): which home-screen guide fits.

export type System = "ios" | "android" | "anderes";

/** iPhone/iPad (iPadOS reports itself as a Mac with touch) or Android, from the user agent. */
export function mobilesSystem(ua: string, beruehrungspunkte = 0): System {
  if (/iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && beruehrungspunkte > 1)) return "ios";
  if (/Android/.test(ua)) return "android";
  return "anderes";
}

/** Whether the web app already runs from the home screen (installed PWA). */
export function istEigenstaendig(): boolean {
  if (typeof window === "undefined") return false;
  const ios = (navigator as Navigator & { standalone?: boolean }).standalone === true;
  return ios || window.matchMedia?.("(display-mode: standalone)").matches === true;
}
