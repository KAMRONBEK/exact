package android.content.res;

import java.io.ByteArrayInputStream;
import java.io.InputStream;

/** An APK in which every file holds its own name. */
public final class AssetManager {
    public InputStream open(String name) {
        return new ByteArrayInputStream(("APK " + name).getBytes());
    }
}
