package de.marlonmagdich.chat;

import android.os.Build;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.security.keystore.StrongBoxUnavailableException;
import android.util.Base64;
import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;
import java.nio.ByteBuffer;
import java.security.KeyStore;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Seals small blobs (the passphrase-wrapped data key) with a non-exportable AES-256-GCM key in
 * the Android Keystore (StrongBox if present). Format: version byte 1 | 12-byte IV | ciphertext+tag.
 */
@CapacitorPlugin(name = "Schluesselablage")
public class SchluesselablagePlugin extends Plugin {

    private static final String ALIAS = "sicherer-chat-ablage";
    private static final byte VERSION = 1;
    private static final byte[] AAD = "sicherer-chat/ablage/v1".getBytes(java.nio.charset.StandardCharsets.UTF_8);

    private static KeyStore keystore() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        return ks;
    }

    private static SecretKey schluessel(boolean anlegen) throws Exception {
        KeyStore ks = keystore();
        if (ks.containsAlias(ALIAS)) return (SecretKey) ks.getKey(ALIAS, null);
        if (!anlegen) throw new IllegalStateException("kein Geräteschlüssel");
        try {
            return erzeugen(Build.VERSION.SDK_INT >= Build.VERSION_CODES.P);
        } catch (StrongBoxUnavailableException e) {
            return erzeugen(false);
        }
    }

    private static SecretKey erzeugen(boolean strongBox) throws Exception {
        KeyGenParameterSpec.Builder b = new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setRandomizedEncryptionRequired(true);
        if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) b.setIsStrongBoxBacked(true);
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(b.build());
        return g.generateKey();
    }

    @PluginMethod
    public void versiegeln(PluginCall call) {
        byte[] klar = null;
        try {
            klar = Base64.decode(call.getString("daten", ""), Base64.NO_WRAP);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, schluessel(true));
            c.updateAAD(AAD);
            byte[] iv = c.getIV();
            byte[] geheim = c.doFinal(klar);
            ByteBuffer out = ByteBuffer.allocate(1 + iv.length + geheim.length);
            out.put(VERSION).put(iv).put(geheim);
            JSObject r = new JSObject();
            r.put("daten", Base64.encodeToString(out.array(), Base64.NO_WRAP));
            call.resolve(r);
        } catch (Exception e) {
            call.reject("versiegeln fehlgeschlagen");
        } finally {
            if (klar != null) Arrays.fill(klar, (byte) 0);
        }
    }

    @PluginMethod
    public void oeffnen(PluginCall call) {
        try {
            byte[] roh = Base64.decode(call.getString("daten", ""), Base64.NO_WRAP);
            if (roh.length < 1 + 12 + 16 || roh[0] != VERSION) throw new IllegalArgumentException("Format");
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.DECRYPT_MODE, schluessel(false), new GCMParameterSpec(128, roh, 1, 12));
            c.updateAAD(AAD);
            byte[] klar = c.doFinal(roh, 13, roh.length - 13);
            JSObject r = new JSObject();
            r.put("daten", Base64.encodeToString(klar, Base64.NO_WRAP));
            Arrays.fill(klar, (byte) 0);
            call.resolve(r);
        } catch (Exception e) {
            call.reject("öffnen fehlgeschlagen");
        }
    }

    @PluginMethod
    public void vergessen(PluginCall call) {
        try {
            KeyStore ks = keystore();
            if (ks.containsAlias(ALIAS)) ks.deleteEntry(ALIAS);
            call.resolve();
        } catch (Exception e) {
            call.reject("vergessen fehlgeschlagen");
        }
    }
}
