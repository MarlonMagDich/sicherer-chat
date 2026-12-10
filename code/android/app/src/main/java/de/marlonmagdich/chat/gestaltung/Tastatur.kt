package de.marlonmagdich.chat.gestaltung

import android.text.InputType
import android.view.inputmethod.EditorInfo
import androidx.compose.runtime.Composable
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.PlatformTextInputMethodRequest

/**
 * Keyboard hardening for every text input of the app (BA-25 T02):
 * - `IME_FLAG_NO_PERSONALIZED_LEARNING` on all inputs: the keyboard must not learn words, keep
 *   a history or sync typed text („Inkognito“ in Gboard and others).
 * - Password inputs (passphrases) additionally get `TYPE_TEXT_FLAG_NO_SUGGESTIONS`.
 * Wraps the whole UI once, so no input can miss it.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun TastaturOhneLernen(inhalt: @Composable () -> Unit) {
    InterceptPlatformTextInput(
        interceptor = { anfrage, weiter ->
            val geaendert = PlatformTextInputMethodRequest { info ->
                anfrage.createInputConnection(info).also { tastaturHaerten(info) }
            }
            weiter.startInputMethod(geaendert)
        },
        content = inhalt,
    )
}

/** Applied to the EditorInfo after Compose filled it (also used by the test). */
fun tastaturHaerten(info: EditorInfo) {
    info.imeOptions = info.imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
    val variante = info.inputType and InputType.TYPE_MASK_VARIATION
    val klasse = info.inputType and InputType.TYPE_MASK_CLASS
    val passwort = (klasse == InputType.TYPE_CLASS_TEXT &&
        (variante == InputType.TYPE_TEXT_VARIATION_PASSWORD || variante == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD ||
            variante == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)) ||
        (klasse == InputType.TYPE_CLASS_NUMBER && variante == InputType.TYPE_NUMBER_VARIATION_PASSWORD)
    if (passwort && klasse == InputType.TYPE_CLASS_TEXT) {
        info.inputType = (info.inputType or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS) and InputType.TYPE_TEXT_FLAG_AUTO_CORRECT.inv()
    }
}
