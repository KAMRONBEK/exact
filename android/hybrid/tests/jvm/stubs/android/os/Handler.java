package android.os;

import java.util.AbstractMap.SimpleEntry;
import java.util.ArrayList;
import java.util.Map;
import java.util.concurrent.ConcurrentLinkedQueue;

/** Keeps delayed messages for a test to take and run. */
public class Handler {
    public static final ArrayList<Map.Entry<Runnable, Long>> delayed = new ArrayList<>();

    /** Runs what the app posted. */
    public static void settle() {
        for (Runnable r = posted.poll(); r != null; r = posted.poll()) r.run();
    }

    private static final ConcurrentLinkedQueue<Runnable> posted = new ConcurrentLinkedQueue<>();

    public Handler(Looper looper) {}

    public final boolean post(Runnable r) {
        return posted.add(r);
    }

    public final boolean postDelayed(Runnable r, long delayMillis) {
        return delayed.add(new SimpleEntry<>(r, delayMillis));
    }

    public final void removeCallbacks(Runnable r) {
        delayed.removeIf(message -> message.getKey() == r);
    }
}
