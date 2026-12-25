package android.content;

import android.content.res.Resources;
import android.view.accessibility.AccessibilityManager;

public class Context {
    public static final String ACCESSIBILITY_SERVICE = "accessibility";
    private final Resources resources = new Resources();
    private final AccessibilityManager accessibilityManager = new AccessibilityManager();
    private String pkg = "dev.exact.test";
    /** Holds the app's private folders. */
    public java.io.File storage = new java.io.File("no-storage");

    public final java.util.Map<Class<?>, Object> services = new java.util.HashMap<>();
    public Intent serviceIntent;
    public void startForegroundService(Intent intent) { serviceIntent = intent; }
    public static class App {
        public String loadLabel(Object manager) { return "Reader"; }
    }
    public App getApplicationInfo() { return new App(); }
    public Object getPackageManager() { return null; }

    public int edgePulls;
    public int edgeReleases;
    public boolean edgeStretched;
    /** Whether the next frame of a stretch is its last. */
    public boolean edgeSettles;

    public Resources getResources() { return resources; }
    public android.content.res.AssetManager getAssets() { return new android.content.res.AssetManager(); }
    public Context getApplicationContext() { return this; }
    public java.io.File getFilesDir() { return new java.io.File(storage, "files"); }
    public java.io.File getCacheDir() { return new java.io.File(storage, "caches"); }
    public String getPackageName() { return pkg; }
    public void setPackageNameForTest(String name) { pkg = name; }
    public AccessibilityManager getAccessibilityManagerForTest() { return accessibilityManager; }

    public Object getSystemService(String name) {
        if (ACCESSIBILITY_SERVICE.equals(name)) return accessibilityManager;
        return null;
    }

    @SuppressWarnings("unchecked")
    public <T> T getSystemService(Class<T> serviceClass) {
        if (AccessibilityManager.class.equals(serviceClass)) return (T) accessibilityManager;
        return serviceClass.cast(services.get(serviceClass));
    }
}
