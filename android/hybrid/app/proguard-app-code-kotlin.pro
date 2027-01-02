# Opt-in R8 keep rules for APKs that ship Kotlin compiled app code (`app.kt`, LLP 1279, P9).
# The JNI shim (`exact_kotlin_app.c`) looks up these classes and methods by name across JNI.
-keep class exact.app.JniBridge {
    private static native void nativeWake(long, long, long);
    private static native void nativeCloseFd(int);
    private static native void nativeRetainView(long);
    private static native void nativeDropView(long);
    public static void setAndroidContext(java.lang.Object);
    private static exact.app.JniSession openWithLoader(java.lang.String, java.lang.ClassLoader, long, long, long);
}
-keep class exact.app.JniSession {
    private java.nio.ByteBuffer turn(java.nio.ByteBuffer, long[], java.nio.ByteBuffer[]);
    private void release();
    private void close();
    private void invokeMainClosure(long, int, java.lang.Object, java.lang.Object, java.lang.Object);
    private void dropMainClosure(long);
}
-keep class ExactAppEntry {
    public <init>(boolean);
    public static byte[] encodedExports();
}
-keep class ExactDirectBridge {
    public static *;
}
-keep class exact.module.**.ExactAppEntry {
    public <init>(boolean);
    public static byte[] encodedExports();
}
-keep class exact.module.**.ExactDirectBridge {
    public static *;
}
-keep class exact.app.ExactCoroutinesBridge {
    public <init>();
}
