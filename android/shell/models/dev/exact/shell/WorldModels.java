package dev.exact.shell;

/** Model operations for a worker that owns a converted bundle. */
public final class WorldModels {
    private WorldModels() {}

    private static native long acquire(long surface);
    private static native String submit(long worker, String place, byte[] bundle);

    /** Wait for the frame that encodes the change. Never call on the UI or frame thread. */
    public static boolean send(ExactWorldSurface surface, String place, byte[] bundle) {
        return sendWithClips(surface, place, bundle) != null;
    }

    /** On a worker, return the JSON array of [name, seconds] pairs, or null after a clear. */
    public static String sendWithClips(ExactWorldSurface surface, String place, byte[] bundle) {
        if (surface == null) {
            throw new IllegalArgumentException("Supply the mounted world surface.");
        }
        if (place == null || place.isEmpty()) {
            throw new IllegalArgumentException("Name a model place reserved by the game.");
        }
        long worker;
        synchronized (surface.handleLock) {
            worker = surface.destroyed || !surface.ready || surface.handle == 0
                    ? 0 : acquire(surface.handle);
        }
        if (worker == 0) {
            throw new IllegalStateException("Wait for a world with model places to be ready.");
        }
        return submit(worker, place, bundle);
    }
}
