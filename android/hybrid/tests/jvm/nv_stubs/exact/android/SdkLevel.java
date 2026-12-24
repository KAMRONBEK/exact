package exact.android;

import android.os.Build;
import sun.misc.Unsafe;

/** The JVM's android.jar reports a level that has no stretch. */
final class SdkLevel {
    private SdkLevel() {}

    @SuppressWarnings("deprecation")
    static void at(int level, Runnable body) {
        try {
            var field = Unsafe.class.getDeclaredField("theUnsafe");
            field.setAccessible(true);
            var unsafe = (Unsafe) field.get(null);
            var sdk = Build.VERSION.class.getField("SDK_INT");
            // Reading it runs the class initializer, which would overwrite the level.
            int jvm = sdk.getInt(null);
            unsafe.putInt(unsafe.staticFieldBase(sdk), unsafe.staticFieldOffset(sdk), level);
            try {
                body.run();
            } finally {
                unsafe.putInt(unsafe.staticFieldBase(sdk), unsafe.staticFieldOffset(sdk), jvm);
            }
        } catch (ReflectiveOperationException e) {
            throw new AssertionError(e);
        }
    }
}
