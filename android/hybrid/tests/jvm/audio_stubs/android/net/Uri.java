package android.net;

import java.net.URI;

public record Uri(URI value) {
    public static Uri parse(String text) { return new Uri(URI.create(text)); }
    public String getScheme() { return value.getScheme(); }
    public String getHost() { return value.getHost(); }
    @Override public String toString() { return value.toString(); }
}
