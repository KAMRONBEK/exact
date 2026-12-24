package android.webkit;

import android.content.Context;
import android.view.ViewGroup;

public class WebView extends ViewGroup {
    private final WebSettings settings = new WebSettings();
    private WebViewClient client;
    private String url;

    public WebView(Context context) { super(context); }
    public WebSettings getSettings() { return settings; }
    public void setWebViewClient(WebViewClient client) { this.client = client; }
    public WebViewClient getWebViewClient() { return client; }
    public void loadUrl(String url) { this.url = url; }
    public String getUrl() { return url; }
    public void destroy() { url = null; }
}
