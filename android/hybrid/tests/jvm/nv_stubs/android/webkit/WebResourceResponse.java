package android.webkit;

import java.io.InputStream;
import java.util.Map;

public class WebResourceResponse {
    private final int status;
    public WebResourceResponse(String type, String encoding, int status, String reason, Map<String, String> headers, InputStream body) {
        this.status = status;
    }
    public int getStatusCode() { return status; }
}
