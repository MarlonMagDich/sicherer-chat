package de.marlonmagdich.chat

import androidx.biometric.BiometricPrompt
import de.marlonmagdich.chat.dienste.Biometrie
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** FE-04: a cancel by the system must not be silent like the user's own cancel. */
class BiometrieTest {
    @Test
    fun nurNutzerabbruchIstStill() {
        assertTrue(Biometrie.vomNutzer(BiometricPrompt.ERROR_USER_CANCELED))
        assertTrue(Biometrie.vomNutzer(BiometricPrompt.ERROR_NEGATIVE_BUTTON))
        assertFalse(Biometrie.vomNutzer(BiometricPrompt.ERROR_CANCELED))
        assertFalse(Biometrie.vomNutzer(BiometricPrompt.ERROR_LOCKOUT))
    }
}
