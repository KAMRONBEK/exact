package android.net;

public class Uri {
    private final java.net.URI uri;

    private final String text;

    // java.net.URI refuses an address that ends before its host.
    private Uri(String value) {
        text = value;
        uri = java.net.URI.create(value.matches("https?:/{0,2}") ? "http:///" : value);
    }
    public static Uri parse(String value) { return new Uri(value); }
    public String getScheme() { return uri.getScheme(); }
    public String getHost() { return uri.getHost() == null && text.contains("://") ? "" : uri.getHost(); }
    @Override public String toString() { return text; }
}
