package de.marlonmagdich.chat.gestaltung

// Design tokens of web/src/stil/tokens.css (mmd.studio look), platform-neutral values.
// The Compose side (Thema.kt) turns them into colours, type and shapes; TokensTest keeps the
// colours in sync with the CSS file (same values as the iOS app, BA-22).

/** sRGB colour as 0xRRGGBB plus opacity. */
data class Farbwert(val rgb: Long, val deckkraft: Float = 1f)

/** A token with its dark (default) and light value. */
data class Farbpaar(val dunkel: Farbwert, val hell: Farbwert)

object Tokens {
    /** CSS custom property name → colour pair, as in tokens.css. */
    val farben: Map<String, Farbpaar> = mapOf(
        "bg" to Farbpaar(Farbwert(0x0C0C0E), Farbwert(0xF6F6F7)),
        "fl" to Farbpaar(Farbwert(0x161619), Farbwert(0xFFFFFF)),
        "text" to Farbpaar(Farbwert(0xF5F5F6), Farbwert(0x0C0C0E)),
        "leise" to Farbpaar(Farbwert(0x9A9AA3), Farbwert(0x5C5C66)),
        "grau" to Farbpaar(Farbwert(0x777780), Farbwert(0x8A8A93)),
        "rand" to Farbpaar(Farbwert(0x2B2B30), Farbwert(0xDCDCE0)),
        "rand-hover" to Farbpaar(Farbwert(0x55555E), Farbwert(0xA0A0A8)),
        "akzent" to Farbpaar(Farbwert(0xF5F5F6), Farbwert(0x0C0C0E)),
        "knopf" to Farbpaar(Farbwert(0xF5F5F6), Farbwert(0x0C0C0E)),
        "knopf-text" to Farbpaar(Farbwert(0x0C0C0E), Farbwert(0xFFFFFF)),
        "feld-rand" to Farbpaar(Farbwert(0x6E6E78), Farbwert(0x85858F)),
        "kopf-bg" to Farbpaar(Farbwert(0x0C0C0E, 0.78f), Farbwert(0xF6F6F7, 0.8f)),
        "gut" to Farbpaar(Farbwert(0x5FD68A), Farbwert(0x1A6E2F)),
        "gefahr" to Farbpaar(Farbwert(0xFF8A80), Farbwert(0xB3261E)),
    )

    fun farbe(name: String): Farbpaar = farben[name] ?: error("unbekanntes Token $name")

    // Sizes in dp (1rem = 16 px).
    const val RADIUS = 10f
    const val RADIUS_KARTE = 18f
    const val TIPPFLAECHE = 48f // Android minimum touch target (iOS: 44 pt)
    const val FELD_POLSTER_WAAGRECHT = 12f
    const val FELD_POLSTER_SENKRECHT = 9.6f
    const val KNOPF_POLSTER_WAAGRECHT = 17.6f
    const val KNOPF_POLSTER_SENKRECHT = 8.8f
    const val KARTE_POLSTER_WAAGRECHT = 19.2f
    const val KARTE_POLSTER_SENKRECHT = 17.6f
    /** Max. content width (`--breite` 46rem) – matters on large phones in landscape only. */
    const val BREITE = 736f

    /** Spacing scale (.25rem steps used in the CSS). */
    object Abstand {
        const val XS = 4f
        const val S = 8f
        const val M = 16f
        const val L = 24f
        const val XL = 36f
    }

    /** Letter spacing of the headings in em (h1 -.03em, h2 .12em uppercase). */
    const val LAUFWEITE_H1 = -0.03f
    const val LAUFWEITE_H2 = 0.12f
    /** Disabled primary button opacity. */
    const val DECKKRAFT_INAKTIV = 0.72f
}
