package exact.android;

import android.app.Activity;
import android.hardware.display.DisplayManager;
import android.os.Handler;
import android.view.Display;
import java.util.ArrayList;
import java.util.List;
import kotlin.Unit;

final class ScreenTurnTest {
    private ScreenTurnTest() {}

    /** A window whose reports are its size and the turn that goes with it. */
    private static final class Window {
        final Activity activity = new Activity();
        final DisplayManager displays = new DisplayManager();
        final List<String> reports = new ArrayList<>();
        final ExactWindowInsets insets;

        Window(int width, int height) {
            activity.screen = new Display();
            activity.screen.current = new Display.Mode(width, height, 60f);
            activity.services.put(DisplayManager.class, displays);
            var made = new ExactWindowInsets[1];
            // Only the older way to measure the first window has a stand-in.
            SdkLevel.at(29, () -> made[0] = new ExactWindowInsets(activity, 1f, sample -> {
                ScreenTurnKt.sendTurn(sample, 1);
                reports.add((int) sample.getWidth() + "x" + (int) sample.getHeight() + " " + ScreenTurnNative.sent);
                return Unit.INSTANCE;
            }));
            insets = made[0];
            ScreenTurnKt.watchTurn(insets, activity);
            activity.callbacks.onActivityStarted(activity);
            size(width, height);
            reports.clear();
        }

        void size(int width, int height) { insets.resample(width, height); }

        void turn(int rotation) {
            activity.screen.rotation = rotation;
            for (var listener : List.copyOf(displays.listeners)) listener.onDisplayChanged(0);
        }

        /** The window has had time to take its new size. */
        void settle() {
            for (var late : List.copyOf(Handler.delayed)) {
                Handler.delayed.remove(late);
                late.getKey().run();
            }
        }

        void expect(String label, String... expected) {
            if (!reports.equals(List.of(expected))) throw new AssertionError(label + ": " + reports);
            reports.clear();
        }
    }

    static void run() {
        for (int level : new int[] {29, 36}) SdkLevel.at(level, () -> {
            Handler.delayed.clear();
            var phone = new Window(400, 800);
            if (!Handler.delayed.isEmpty()) throw new AssertionError("idle timer on start");
            var config = phone.activity.getResources().getConfiguration();
            config.fontScale = 1.299f;
            phone.size(400, 800);
            phone.expect("below the threshold");
            config.fontScale = 1.3f;
            phone.size(400, 800);
            phone.expect("large text at the threshold", "400x800 8");
            config.fontScale = 2f;
            phone.size(400, 800);
            phone.expect("the same category and font metrics");
            config.fontScale = 1f;
            phone.size(400, 800);
            phone.expect("standard text again", "400x800 0");
            phone.activity.screen.rotation = 2;
            phone.displays.listeners.get(0).onDisplayChanged(7);
            phone.expect("a change to another display has no effect");
            phone.turn(1);
            phone.expect("a quarter turn waits for its size");
            phone.size(800, 400);
            phone.expect("one report has both", "800x400 1");
            if (!Handler.delayed.isEmpty()) throw new AssertionError("timer after layout");
            phone.settle();
            phone.turn(3);
            phone.expect("half a turn keeps the size", "800x400 3");
            phone.turn(3);
            phone.settle();
            phone.expect("nothing changed");
            phone.turn(2);
            phone.size(400, 800);
            phone.expect("upside down", "400x800 2");

            // A floating window keeps its size. The next turn waits again.
            phone.turn(1);
            phone.expect("a floating window waits");
            var waiting = Handler.delayed.get(0);
            phone.turn(1);
            if (Handler.delayed.get(0) != waiting) throw new AssertionError("display noise postponed the deadline");
            var retained = phone.insets.getCurrent();
            phone.settle();
            if (ScreenTurnKt.preferences(retained, true) != 5) throw new AssertionError("changed the earlier sample");
            phone.expect("a floating window", "400x800 1");
            phone.turn(0);
            phone.expect("the next quarter turn waits");
            phone.settle();
            phone.expect("the next quarter turn", "400x800 0");

            // Another app turns the display while this one is stopped.
            phone.turn(1);
            phone.activity.callbacks.onActivityStopped(phone.activity);
            if (!phone.displays.listeners.isEmpty()) throw new AssertionError("a stopped activity listens");
            phone.settle();
            phone.activity.screen.rotation = 2;
            phone.expect("a stopped activity reports nothing");
            phone.activity.callbacks.onActivityStarted(phone.activity);
            phone.expect("the way it was turned meanwhile", "400x800 2");
            phone.activity.callbacks.onActivityStopped(phone.activity);

            phone.activity.callbacks.onActivityDestroyed(phone.activity);
            if (phone.activity.callbacks != null) throw new AssertionError("lifecycle callback after destroy");

            // The tablet is naturally landscape, which the turn says with 4.
            Handler.delayed.clear();
            var tablet = new Window(1200, 800);
            if (ScreenTurnKt.preferences(tablet.insets.getCurrent(), false) != 8) {
                throw new AssertionError("a naturally wide display at launch");
            }
            tablet.turn(1);
            tablet.expect("a tablet waits for its size");
            tablet.size(800, 1200);
            tablet.turn(3);
            tablet.expect("a tablet", "800x1200 5", "800x1200 7");
        });
        System.out.println("ScreenTurnTest passed");
    }
}
