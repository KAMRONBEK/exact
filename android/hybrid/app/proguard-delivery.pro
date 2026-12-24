# Opt-in R8 keep rules for APKs with a signed delivery.json (P9).
-keep class exact.android.ExactDeliveryApplication {
    public <init>();
}
-keep class exact.android.DeliveryNative {
    public static native <methods>;
}
