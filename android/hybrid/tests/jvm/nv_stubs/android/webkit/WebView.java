package android.webkit;

import android.content.Context;
import android.view.ViewGroup;
import java.util.ArrayList;

public class WebView extends ViewGroup {
    private final WebSettings settings = new WebSettings();
    private final ArrayList<String> entries = new ArrayList<>();
    private WebViewClient client;
    private WebChromeClient chrome;
    private String title;
    private int index = -1;

    public WebView(Context context) { super(context); }
    public WebSettings getSettings() { return settings; }
    public void setWebViewClient(WebViewClient client) { this.client = client; }
    public WebViewClient getWebViewClient() { return client; }
    public void setWebChromeClient(WebChromeClient chrome) { this.chrome = chrome; }
    public WebChromeClient getWebChromeClient() { return chrome; }
    public void loadUrl(String url) {
        if (url.equals(getUrl())) return;
        entries.subList(index + 1, entries.size()).clear();
        entries.add(url);
        index++;
    }
    public String getUrl() { return index < 0 ? null : entries.get(index); }
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public boolean canGoBack() { return canGoBackOrForward(-1); }
    public boolean canGoForward() { return canGoBackOrForward(1); }
    public boolean canGoBackOrForward(int steps) {
        return index + steps >= 0 && index + steps < entries.size();
    }
    public void goBackOrForward(int steps) { index += steps; }
    public void reload() {}
    public void stopLoading() {}
    public void destroy() { index = -1; }
}
