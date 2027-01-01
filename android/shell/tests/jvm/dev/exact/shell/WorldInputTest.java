package dev.exact.shell;

import android.app.Activity;
import android.hardware.input.InputManager;

public final class WorldInputTest {
    private static native String calls();

    public static void main(String[] args) {
        Activity activity = new Activity();
        InputManager inputs = activity.getSystemService(InputManager.class);
        int[] touches = {0};
        ExactWorldSurface.Listener events = new ExactWorldSurface.Listener() {
            public void onReady() {}
            public void onTouch(android.view.MotionEvent event) { touches[0]++; }
            public void onFailure(String message) { throw new AssertionError(message); }
            public void onRecord(String json) {}
        };
        String original = activity.getFilesDir().getAbsolutePath();
        ExactWorldSurface world = new ExactWorldSurface(activity, original, "world", events);
        if (inputs.listener != null) inputs.listener.onInputDeviceRemoved(5);
        activity.runMainCallbacks();
        android.view.SurfaceView view = world.attachTo(new android.widget.FrameLayout());
        android.view.MotionEvent down = new android.view.MotionEvent();
        if (view.dispatchTouchEvent(down)) throw new AssertionError("clipped touch");
        down.x = 2;
        if (!view.dispatchTouchEvent(down) || touches[0] != 1) throw new AssertionError("visible touch");
        world.ready = false;
        if (view.dispatchTouchEvent(down) || touches[0] != 1) throw new AssertionError("unready touch");
        world.ready = true;
        InputManager.InputDeviceListener listener = inputs.listener;
        if (listener == null) throw new AssertionError("world missed controller removal");
        listener.onInputDeviceAdded(7);
        listener.onInputDeviceChanged(7);
        listener.onInputDeviceRemoved(7);
        world.onDestroy();
        if (inputs.listener != null) throw new AssertionError("world leaked its listener");
        // A callback already queued when the native holder retained the handle.
        listener.onInputDeviceRemoved(8);
        if (!calls().equals("remove:7;destroy:42;")) throw new AssertionError(calls());
        String expected = new java.io.File(activity.getFilesDir(), "canvas-b3RoZXI").getAbsolutePath();
        ExactWorldSurface other = new ExactWorldSurface(activity, expected, "other", events);
        other.onDestroy();
    }
}

// This fixture never requests OS text.
final class ExactWorldGlyphs {
    byte[] shapeLine(String text, float size, boolean bold) { throw new AssertionError(); }
    byte[] rasterizeGlyph(int face, int glyph, float size) { throw new AssertionError(); }
}
