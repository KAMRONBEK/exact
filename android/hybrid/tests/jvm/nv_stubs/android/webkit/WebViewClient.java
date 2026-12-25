package android.webkit;

import android.graphics.Bitmap;

public class WebViewClient {
    public void onPageStarted(WebView view, String url, Bitmap icon) {}
    public void onPageFinished(WebView view, String url) {}
    public void onReceivedHttpError(WebView view, WebResourceRequest request, WebResourceResponse response) {}
    public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {}
    public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) { return false; }
    public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {}
    public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) { return false; }
}
