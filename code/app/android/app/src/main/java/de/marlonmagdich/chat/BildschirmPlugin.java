package de.marlonmagdich.chat;

import android.app.Activity;
import android.content.Context;
import android.view.WindowManager;
import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

/** „Bildschirmschutz“: FLAG_SECURE on the app window; the choice survives restarts. */
@CapacitorPlugin(name = "Bildschirm")
public class BildschirmPlugin extends Plugin {

    private static final String DATEI = "bildschirm";
    private static final String SCHUTZ = "schutz";

    static boolean gewaehlt(Context c) {
        return c.getSharedPreferences(DATEI, Context.MODE_PRIVATE).getBoolean(SCHUTZ, false);
    }

    static void anwenden(Activity a, boolean an) {
        if (an) a.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        else a.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
    }

    @PluginMethod
    public void schutz(PluginCall call) {
        boolean an = Boolean.TRUE.equals(call.getBoolean("an", false));
        getContext().getSharedPreferences(DATEI, Context.MODE_PRIVATE).edit().putBoolean(SCHUTZ, an).apply();
        getActivity().runOnUiThread(() -> {
            anwenden(getActivity(), an);
            call.resolve();
        });
    }

    @PluginMethod
    public void stand(PluginCall call) {
        JSObject r = new JSObject();
        r.put("an", gewaehlt(getContext()));
        call.resolve(r);
    }
}
