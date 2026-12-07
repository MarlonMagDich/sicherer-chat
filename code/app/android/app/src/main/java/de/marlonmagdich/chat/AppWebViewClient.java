package de.marlonmagdich.chat;

import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;
import com.getcapacitor.Bridge;
import com.getcapacitor.BridgeWebViewClient;
import java.util.HashMap;
import java.util.Map;

/**
 * Adds the app's Content-Security-Policy to every page served from the bundled web build. The
 * bundle stays byte-identical to the signed web release (no meta tag patched in); the policy
 * matches the server's, except that the API may only be reached at chat.marlonmagdich.de.
 */
public class AppWebViewClient extends BridgeWebViewClient {

    static final String CSP = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; "
        + "connect-src 'self' https://chat.marlonmagdich.de wss://chat.marlonmagdich.de; "
        + "img-src 'self' blob:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'";

    public AppWebViewClient(Bridge bridge) {
        super(bridge);
    }

    @Override
    public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
        WebResourceResponse r = super.shouldInterceptRequest(view, request);
        if (r == null || !"localhost".equals(request.getUrl().getHost())) return r;
        Map<String, String> kopf = r.getResponseHeaders() == null ? new HashMap<>() : new HashMap<>(r.getResponseHeaders());
        if (!kopf.containsKey("Content-Security-Policy")) kopf.put("Content-Security-Policy", CSP);
        kopf.put("X-Content-Type-Options", "nosniff");
        kopf.put("Referrer-Policy", "no-referrer");
        r.setResponseHeaders(kopf);
        return r;
    }
}
