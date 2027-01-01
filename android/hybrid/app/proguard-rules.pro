-keep class exact.android.ExactApplication {
    public *;
}
-keep interface exact.android.ExactAppHost {
    public *;
}
-keep interface exact.android.AuthFenceWaker {
    public void onAuthFenceWake();
}
-keep class exact.android.ExactFoldBridge {
    public *;
}
-keep class exact.android.WindowScheme {
    public native <methods>;
}
-keep class exact.android.ChildOrder
-keep class exact.android.ShareKt
-keep class exact.android.ShowFileKt
-keep class exact.android.MaterialBackdrop
-keep class exact.android.BoundShapes
-keep class exact.android.BoundDashes
-keep class exact.android.VectorLoops
-keep class exact.android.GestureController$StyleSlot
-keep class exact.android.ProgressKt
-keep class exact.android.TogglesKt
-keep class exact.android.SliderKt
-keep class exact.android.SpinbuttonKt
-keep class exact.android.StateWordsKt
-keep class exact.android.ButtonValueKt
-keep class exact.android.InterestKt
-keep class exact.android.DescriptionKt
-keep class exact.android.ExactPickerHost
-keep class exact.android.DropHost
-keep class exact.android.FileInputHost
-keep class exact.android.FileFoldersKt
-keep class exact.android.ShowPickerKt
-keep class exact.android.TimePickerKt
-keep class exact.android.SelectHost
-keep class exact.android.ExactActivity {
    public *;
}
-keep class exact.android.PlaybackService { public <init>(); }
-keep class exact.android.ExactDocumentActivity { public <init>(); }
-keep class exact.modules.exact_app_icon.LauncherActivity { public <init>(); }
-keep class exact.android.IconActivity
-keep class exact.android.ReminderClicks {
    private static native <methods>;
}
-keep class exact.android.QuietPush {
    private static native <methods>;
}
-keep class exact.android.HapticNative {
    public static native <methods>;
}
-keep class exact.android.SoundNative {
    public static native <methods>;
}
-keep class exact.android.SoundOutput {
    public static native <methods>;
}
-keep class exact.android.OpenUrlNative {
    public static native <methods>;
}
-keep class exact.android.SettingsNative {
    public native <methods>;
    public java.lang.String setting(java.lang.String, java.lang.String, int);
}
-keep class exact.android.orientation.OrientationNative {
    public static native <methods>;
}
-keep class exact.android.power.WakeNative {
    public static native <methods>;
}
-keep class exact.android.power.WindowNative {
    public static native <methods>;
}
-keep class exact.android.WallClockNative {
    public static native <methods>;
}
-keep class exact.android.CornerNative {
    public static native <methods>;
}
-keep class exact.android.ScreenTurnNative {
    public static native <methods>;
}
-keep class exact.android.LayerNative {
    public static native <methods>;
}
-keep class exact.android.PointersNative {
    public static native <methods>;
}
-keep class exact.android.MotionNative {
    public static native <methods>;
}
-keep class exact.android.CollectionNative {
    public static native <methods>;
}
-keep class exact.android.StreamNative {
    public static native <methods>;
}
-keep class exact.android.SocketStream
-keep class exact.android.LiveUpdateNative {
    public static native <methods>;
}
-keep class exact.android.UniformNative {
    public static native <methods>;
}
-keep class exact.android.DecoderNative {
    public static native <methods>;
}
-keep class exact.android.UniformScenes {
    public static native <methods>;
}
-keep class exact.android.PageNative {
    public static native <methods>;
}
-keep class exact.android.FrameCountNative {
    public static native <methods>;
}
-keep class exact.android.PlayerNative {
    public static native <methods>;
}
-keep class exact.android.PictureNative {
    public static native <methods>;
}
-keep class exact.android.CanvasCaptures
-keep class exact.android.SchemeNative {
    public static native <methods>;
}
# Keep the names that JNI finds, of the methods that the app calls.
-keepclasseswithmembernames class exact.modules.exact_clipboard.ExactClipboardSanitizer {
    native <methods>;
}
-keep class exact.android.ClipboardNative {
    public static native <methods>;
}
-keep class exact.android.CompositionNative {
    public static native <methods>;
}
-keep class exact.android.KeptSecretsNative {
    public static native <methods>;
}
-keep class exact.android.KeptSecretsCipher {
    public byte[] seal(boolean, java.lang.String, byte[]);
}
-keep class exact.android.QueryFolders {
    public java.lang.String folder(int);
}
-keep class exact.android.RustSources {
    public static native <methods>;
}
-keep class exact.android.Native {
    public static native <methods>;
    public static <methods>;
}
-keep class exact.android.images.ImageNative {
    public static native <methods>;
}
-keep class exact.android.PlacementNative {
    public static native <methods>;
}
-keep class exact.android.ExitNative {
    public static native <methods>;
}
-keep class exact.android.ChoiceNative {
    public static native <methods>;
}
-keep class exact.android.FocusNative {
    public static native <methods>;
}
-keep class exact.android.KeyNative {
    public static native <methods>;
}
-keep class exact.android.AnimationStartKt
-keep class exact.android.KeyframesNative {
    public static native <methods>;
}
-keep class exact.android.ListNative {
    public static native <methods>;
}
-keep class exact.android.LayoutNative {
    public static native <methods>;
}
-keep class exact.android.MotionResultsNative {
    public static native <methods>;
}
-keep class exact.android.PopoverNative {
    public static native <methods>;
}
-keep class exact.android.DialogNative {
    public static native <methods>;
    public static <methods>;
}
-keep class exact.android.DynamicPaletteNative {
    public static native <methods>;
}
-keep class exact.android.AtomNative {
    public static native <methods>;
}
-keep class exact.android.MarkdownNative {
    public static native <methods>;
}
-keep class exact.android.TextMeasurer {
    public java.lang.Object tier2Shaper;
    public void measure(java.lang.String, float, int, int, boolean, float, float, boolean, float, int, float[]);
}
-keepclassmembers class exact.android.PlanTextMeasurer {
    public void measureRuns(java.lang.String, float, int, int, boolean, float, float, boolean, float, int, float[], byte[]);
}
-keep class exact.android.Tier2Shaper {
    public <methods>;
}
# Android's default rules have this line too, and libraries refer to optional AndroidX classes.
-dontwarn androidx.**
-dontwarn android.net.http.**
-dontwarn kotlin.**
-dontwarn org.jetbrains.**
-dontwarn org.jspecify.annotations.**
-dontobfuscate
-keep class dev.exact.shell.ExactWorldSurface {
    private static native <methods>;
    private void onNativeStatus(java.lang.String);
    private void onNativeRecord(java.lang.String);
    private void onNativeHapticsAvailable();
    private void onNativeShakeWanted(boolean);
    private byte[] onNativeShapeLine(java.lang.String, float, boolean);
    private byte[] onNativeRasterizeGlyph(int, int, float);
}
-keep class dev.exact.shell.ExactWorldGlyphs {
    *;
}
-keep class dev.exact.shell.ExactSurfaceText {
    private static native <methods>;
}
-keep class exact.android.SurfaceKeyboard
-keep class dev.exact.shell.ExactAppSurface {
    private static native <methods>;
    private void onNativeMessage();
    private byte[] onNativeGlyph(java.lang.String, int, boolean, float, java.lang.String);
}
-keep class exact.android.WorldMotionNative {
    public static native <methods>;
}
-keep class exact.android.SurfaceNative {
    public static native <methods>;
}
-keep class exact.android.ExactNativeViewHost
-keep class exact.android.ExactModule
-keep class exact.android.ExactNativeInstance
-keep class exact.android.ExactNativeEvents
-keep interface exact.android.ExactModuleEntry {
    *;
}
-keep class exact.android.app.GeneratedExactModuleEntry {
    public <init>();
}
-keep class exact.android.LocalCalls {
    private native <methods>;
}
-keep class exact.android.app.GeneratedLocalCalls {
    public <init>();
}
-keep class exact.android.LaunchingApplication
-keep class exact.android.app.GeneratedLaunch {
    public <init>();
}
-keep class exact.android.app.ExactModuleRelease_*
-keep class exact.local.*.RustProvider {
    native <methods>;
}
-keep class exact.local.*.RustStream {
    native <methods>;
}
-keep class exact.android.NativeMeasurement {
    public static native <methods>;
}
-keep class exact.android.SlotNative {
    public static native <methods>;
}
