package de.marlonmagdich.chat.logik

import java.text.Normalizer

/**
 * Typed or pasted contact/invite codes (R-34, AE-21): NFKC (fullwidth characters), every dash
 * variant becomes „-“, whitespace and invisible characters go. Core and server forgive the
 * same, this only keeps what is sent clean.
 */
object Codes {
    private val striche = Regex("[\\u2010-\\u2015\\u2212\\uFE63\\uFF0D]")
    private val weg = Regex("[\\s\\p{Z}\\u00AD\\u200B-\\u200D\\u2060\\uFEFF]")

    fun bereinigen(text: String): String =
        Normalizer.normalize(text, Normalizer.Form.NFKC).replace(weg, "").replace(striche, "-")
}
