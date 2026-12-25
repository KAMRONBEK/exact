package android.content.res;

import java.io.Closeable;
import java.io.FileDescriptor;

public class AssetFileDescriptor implements Closeable {
    public FileDescriptor getFileDescriptor() { return new FileDescriptor(); }
    public long getStartOffset() { return 0; }
    public long getLength() { return 1; }
    @Override public void close() {}
}
