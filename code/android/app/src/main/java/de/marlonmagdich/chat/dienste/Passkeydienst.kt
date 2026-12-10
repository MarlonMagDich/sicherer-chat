package de.marlonmagdich.chat.dienste

import android.util.Base64
import androidx.credentials.CreatePublicKeyCredentialRequest
import androidx.credentials.CreatePublicKeyCredentialResponse
import androidx.credentials.CredentialManager
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PublicKeyCredential
import androidx.credentials.exceptions.CreateCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.NoCredentialException
import androidx.fragment.app.FragmentActivity
import de.marlonmagdich.chat.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import uniffi.klient.PasskeyAntwort
import uniffi.klient.PlattformFehler
import uniffi.klient.Passkeys
import java.security.SecureRandom

/**
 * Passkeys and security keys (YubiKey) with the WebAuthn PRF extension via Credential Manager
 * (`Passkeys`): the PRF output wraps the store key. Relying party = the chat domain; Android
 * needs `/.well-known/assetlinks.json` with the app's signing certificate there. Passkeys in
 * Google Password Manager or another provider may sync – the unlock settings say so (T05). The
 * core calls these methods on a worker thread; they block there while the system sheet runs.
 */
class Passkeydienst(private val aktivitaet: () -> FragmentActivity?) : Passkeys {
    companion object {
        const val RP = "chat.marlonmagdich.de"

        /**
         * Offered only when this build may use passkeys: needs the asset links of the release
         * signing key on the website (BA-25), until then the option stays hidden.
         */
        val verfuegbar: Boolean get() = BuildConfig.PASSKEYS

        private val zufall = SecureRandom()
        private fun zufall(n: Int) = ByteArray(n).also { zufall.nextBytes(it) }
        fun b64(b: ByteArray): String = Base64.encodeToString(b, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
        fun aus64(s: String): ByteArray = Base64.decode(s, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)

        /** PRF output of a WebAuthn response JSON (`clientExtensionResults.prf.results.first`). */
        fun prfAus(json: JSONObject): ByteArray? = json.optJSONObject("clientExtensionResults")
            ?.optJSONObject("prf")?.optJSONObject("results")?.optString("first")?.takeIf { it.isNotEmpty() }?.let(::aus64)

        fun prfAktiv(json: JSONObject): Boolean =
            json.optJSONObject("clientExtensionResults")?.optJSONObject("prf")?.optBoolean("enabled") ?: false
    }

    /** Account name shown in the passkey manager. */
    @Volatile var kontoName = "Sicherer Chat"

    private fun prf(eingabe: ByteArray) = JSONObject().put("prf", JSONObject().put("eval", JSONObject().put("first", b64(eingabe))))

    override fun anlegen(eingabe: ByteArray): PasskeyAntwort {
        val a = aktivitaet() ?: throw fehler("Keine sichtbare App")
        val anfrage = JSONObject()
            .put("challenge", b64(zufall(32)))
            .put("rp", JSONObject().put("id", RP).put("name", "Sicherer Chat"))
            .put("user", JSONObject().put("id", b64(zufall(16))).put("name", kontoName).put("displayName", kontoName))
            .put("pubKeyCredParams", JSONArray().put(JSONObject().put("type", "public-key").put("alg", -7))
                .put(JSONObject().put("type", "public-key").put("alg", -257)))
            .put("authenticatorSelection", JSONObject().put("residentKey", "preferred").put("userVerification", "required"))
            .put("extensions", prf(eingabe))
        val antwort = try {
            runBlocking(Dispatchers.Main) {
                CredentialManager.create(a).createCredential(a, CreatePublicKeyCredentialRequest(anfrage.toString()))
            } as? CreatePublicKeyCredentialResponse ?: throw fehler("unerwartete Antwort")
        } catch (e: CreateCredentialCancellationException) {
            throw PlattformFehler.Abgebrochen()
        } catch (e: PlattformFehler) {
            throw e
        } catch (e: Exception) {
            throw fehler("Passkey anlegen: ${e.javaClass.simpleName}")
        }
        val json = JSONObject(antwort.registrationResponseJson)
        val id = aus64(json.getString("rawId"))
        prfAus(json)?.let { return PasskeyAntwort(id, it) }
        if (!prfAktiv(json)) throw fehler("Passkey ohne PRF")
        // Some authenticators evaluate PRF only on assertion: follow-up assertion.
        return pruefen(listOf(id), eingabe)
    }

    override fun pruefen(erlaubt: List<ByteArray>, eingabe: ByteArray): PasskeyAntwort {
        val a = aktivitaet() ?: throw fehler("Keine sichtbare App")
        val liste = JSONArray()
        erlaubt.forEach { liste.put(JSONObject().put("type", "public-key").put("id", b64(it))) }
        val anfrage = JSONObject()
            .put("challenge", b64(zufall(32)))
            .put("rpId", RP)
            .put("allowCredentials", liste)
            .put("userVerification", "required")
            .put("extensions", prf(eingabe))
        val antwort = try {
            runBlocking(Dispatchers.Main) {
                CredentialManager.create(a).getCredential(a, GetCredentialRequest(listOf(GetPublicKeyCredentialOption(anfrage.toString()))))
            }
        } catch (e: GetCredentialCancellationException) {
            throw PlattformFehler.Abgebrochen()
        } catch (e: NoCredentialException) {
            throw fehler("Kein passender Passkey")
        } catch (e: Exception) {
            throw fehler("Passkey prüfen: ${e.javaClass.simpleName}")
        }
        val c = antwort.credential as? PublicKeyCredential ?: throw fehler("unerwartete Antwort")
        val json = JSONObject(c.authenticationResponseJson)
        val prf = prfAus(json) ?: throw fehler("Passkey ohne PRF")
        return PasskeyAntwort(aus64(json.getString("rawId")), prf)
    }

    private fun fehler(grund: String) = PlattformFehler.Fehlgeschlagen(grund)
}
