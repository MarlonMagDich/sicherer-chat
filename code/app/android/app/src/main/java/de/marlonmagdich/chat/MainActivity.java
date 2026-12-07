package de.marlonmagdich.chat;

import android.os.Bundle;
import androidx.activity.EdgeToEdge;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        // App-local plugins (not npm packages) must be registered before the bridge starts.
        registerPlugin(SchluesselablagePlugin.class);
        super.onCreate(savedInstanceState);
        EdgeToEdge.enable(this);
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
