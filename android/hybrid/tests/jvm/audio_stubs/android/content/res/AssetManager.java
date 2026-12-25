package android.content.res;

import java.io.File;

public record AssetManager(File root) {
    public AssetFileDescriptor openFd(String name) { return new AssetFileDescriptor(); }
}
