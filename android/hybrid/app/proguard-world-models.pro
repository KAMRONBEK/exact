# JNI_OnLoad registers these methods by name.
-keep class dev.exact.shell.WorldModels {
    private static native <methods>;
}
-keep class exact.android.WorldModelNative {
    public static native <methods>;
}
