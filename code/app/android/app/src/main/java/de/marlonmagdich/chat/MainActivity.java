package de.marlonmagdich.chat;

import android.content.pm.ApplicationInfo;
import android.os.Bundle;
import android.webkit.WebView;
import androidx.activity.EdgeToEdge;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        // App-local plugins (not npm packages) must be registered before the bridge starts.
        registerPlugin(SchluesselablagePlugin.class);
        registerPlugin(BildschirmPlugin.class);
        super.onCreate(savedInstanceState);
        EdgeToEdge.enable(this);
        // Release builds: WebView debugging stays off whatever the config says (T05).
        if ((getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) == 0) WebView.setWebContentsDebuggingEnabled(false);
        BildschirmPlugin.anwenden(this, BildschirmPlugin.gewaehlt(this));
        getBridge().setWebViewClient(new AppWebViewClient(getBridge()));
    }

    @Override
    public void onResume() {
        super.onResume();
        WeckDienst.sichtbar = true;
    }

    @Override
    public void onPause() {
        WeckDienst.sichtbar = false;
        super.onPause();
    }
}
