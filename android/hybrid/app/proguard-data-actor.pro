# Opt-in R8 keep rules for development APKs whose `dataActor` opens WebSockets (LLP 1192 D1, P9).
-keep class exact.android.DataActorNative {
    public static native <methods>;
}
-keep class exact.android.LibrarySocketsNative {
    public static native <methods>;
}
-keep class exact.android.LibrarySocketsFactory {
    public exact.android.LibrarySocketsPool open(long);
}
-keepclassmembers class * extends exact.android.LibrarySocketsFactory {
    public exact.android.LibrarySocketsPool open(long);
}
-keep interface exact.android.LibrarySocketsPool {
    public void connect(long, java.nio.ByteBuffer);
    public void send(long, long, int, java.nio.ByteBuffer);
    public void read(long, int);
    public void closeSocket(long, int, java.lang.String);
    public void dropSocket(long);
    public void close();
}
-keepclassmembers class * implements exact.android.LibrarySocketsPool {
    public void connect(long, java.nio.ByteBuffer);
    public void send(long, long, int, java.nio.ByteBuffer);
    public void read(long, int);
    public void closeSocket(long, int, java.lang.String);
    public void dropSocket(long);
    public void close();
}
