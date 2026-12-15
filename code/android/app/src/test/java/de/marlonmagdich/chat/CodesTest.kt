package de.marlonmagdich.chat

import de.marlonmagdich.chat.logik.Codes
import org.junit.Assert.assertEquals
import org.junit.Test

/** R-34: pasted „−“/„–“, odd spaces and fullwidth characters become a plain code. */
class CodesTest {
    @Test
    fun bereinigtStricheUndLeerzeichen() {
        for (text in listOf(
            "ab12−cd34−ef56",
            "ab12–cd34—ef56",
            "ab12‐cd34‑ef56",
            "ab12‒cd34―ef56",
            "ab12﹣cd34－ef56",
            " ab12-cd34-  ef56\n",
            "﻿ab12-​cd34-­ef56",
        )) {
            assertEquals(text, "ab12-cd34-ef56", Codes.bereinigen(text))
        }
        assertEquals("AB12-cd34", Codes.bereinigen("ＡＢ１２–cd34"))
    }
}
