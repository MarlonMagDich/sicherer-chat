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
    // Release builds never allow WebView debugging (T05); debug builds keep it for development.
    webContentsDebuggingEnabled: false,
  },
  plugins: {
    PushNotifications: { presentationOptions: [] },
  },
};

export default config;
