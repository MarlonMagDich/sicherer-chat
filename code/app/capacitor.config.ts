import type { CapacitorConfig } from "@capacitor/cli";

// Android (BA-14) and iOS (BA-15) shells around the same signed web build (D-16).
const config: CapacitorConfig = {
  appId: "de.marlonmagdich.chat",
  appName: "Sicherer Chat",
  webDir: "../web/dist",
  // Android serves the bundle from https://localhost (origin allowed by the server, T03).
  server: { androidScheme: "https", hostname: "localhost" },
  android: {
    allowMixedContent: false,
    captureInput: true,
    // `webContentsDebuggingEnabled` unset: Capacitor enables WebView debugging only in debuggable
    // (debug) builds, never in release (T05); the CI smoke test drives the debug build (T09).
  },
  plugins: {
    PushNotifications: { presentationOptions: [] },
  },
};

export default config;
