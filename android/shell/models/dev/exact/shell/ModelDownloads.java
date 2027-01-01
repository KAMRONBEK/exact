package dev.exact.shell;

import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

/** One per mounted surface. A hidden surface keeps its requests until it draws again. */
public final class ModelDownloads implements AutoCloseable {
    public interface Reply {
        void finish(boolean shown, String error);
    }

    public interface ClipsReply {
        void finish(String clips, String error);
    }

    private static final int CHUNK = 32 << 10;
    private static final int LIMIT = 96 << 20;
    public static final String NOT_READY = "Wait for a world with model places to be ready.";
    public static final String CLOSED = "Model preview closed.";
    private final ExactWorldSurface surface;
    private final HashMap<String, Request> active = new HashMap<>();
    // Keep only one bundle in flight, including while JNI waits for a frame.
    private final ScheduledThreadPoolExecutor worker = new ScheduledThreadPoolExecutor(1);
    private final ScheduledThreadPoolExecutor timer = new ScheduledThreadPoolExecutor(1);
    private final ExecutorService disconnects = Executors.newSingleThreadExecutor();
    private final ExecutorService expirations = Executors.newFixedThreadPool(2);
    private final int limit;
    private final int timeoutMillis;
    private boolean closed;

    public ModelDownloads(ExactWorldSurface surface) {
        this(surface, LIMIT, 30000);
    }

    ModelDownloads(ExactWorldSurface surface, int limit, int timeoutMillis) {
        if (surface == null) throw new IllegalArgumentException("Supply the mounted world surface.");
        this.surface = surface;
        this.limit = limit;
        this.timeoutMillis = timeoutMillis;
        worker.setRemoveOnCancelPolicy(true);
        timer.setRemoveOnCancelPolicy(true);
    }

    /** Supply a direct HTTPS URL or null to clear. Replies may run on any calling or worker thread. */
    public void send(String place, URL url, Reply reply) {
        if (reply == null) throw new IllegalArgumentException("Supply a model reply.");
        sendWithClips(place, url, (clips, error) -> reply.finish(clips != null, error));
    }

    /** A load answers with the JSON array of [name, seconds] pairs, a clear with null. */
    public void sendWithClips(String place, URL url, ClipsReply reply) {
        if (reply == null) throw new IllegalArgumentException("Supply a model reply.");
        Request previous = null;
        String refusal = null;
        synchronized (active) {
            if (closed) {
                refusal = CLOSED;
            } else if (place == null || place.isEmpty()) {
                refusal = "Name a model place reserved by the game.";
            } else if (url != null && (!"https".equals(url.getProtocol())
                    || url.getHost() == null || url.getHost().isEmpty())) {
                refusal = "Supply an HTTPS model URL.";
            } else if (!ready()) {
                refusal = NOT_READY;
            } else if (active.size() == 2 && !active.containsKey(place)) {
                refusal = "Wait for one of the two model places to finish.";
            } else {
                Request request = new Request(place, url, reply);
                previous = active.put(place, request);
                if (previous != null) previous.cancel();
                request.job = worker.schedule(request, 0, TimeUnit.SECONDS);
            }
        }
        if (previous != null) previous.reply.finish(null, "Model request replaced.");
        if (refusal != null) reply.finish(null, refusal);
    }

    private boolean ready() {
        synchronized (surface.handleLock) {
            return surface.ready && !surface.destroyed && surface.handle != 0;
        }
    }

    @Override public void close() {
        ArrayList<Request> pending;
        synchronized (active) {
            if (closed) return;
            closed = true;
            pending = new ArrayList<>(active.values());
            active.clear();
            for (Request request : pending) request.cancel();
            timer.shutdown();
            disconnects.shutdown();
            expirations.shutdown();
            worker.shutdown();
        }
        for (Request request : pending) request.reply.finish(null, CLOSED);
    }

    private final class Request implements Runnable {
        final String place;
        final URL url;
        final ClipsReply reply;
        ScheduledFuture<?> job;
        ScheduledFuture<?> deadline;
        HttpURLConnection connection;

        Request(String place, URL url, ClipsReply reply) {
            this.place = place;
            this.url = url;
            this.reply = reply;
        }

        // Called under the map lock. Disconnect can block behind a read.
        void cancel() {
            job.cancel(false);
            if (deadline != null) deadline.cancel(false);
            disconnect();
        }

        // Cancellation and normal completion share one cleanup under the map lock.
        void disconnect() {
            if (connection == null) return;
            disconnects.execute(connection::disconnect);
            connection = null;
        }

        void expire() {
            synchronized (active) {
                if (active.get(place) != this || deadline == null) return;
                active.remove(place);
                cancel();
                expirations.execute(() -> reply.finish(null, "Model download exceeded 30 seconds."));
            }
        }

        @Override public void run() {
            String clips = null;
            String error = null;
            try {
                byte[] bytes = url == null ? null : download();
                synchronized (active) {
                    if (active.get(place) != this) return;
                    if (deadline != null) deadline.cancel(false);
                    deadline = null;
                }
                clips = WorldModels.sendWithClips(surface, place, bytes);
            } catch (Throwable failure) {
                error = failure.getMessage();
                if (error == null) error = "Could not load the model.";
            }
            synchronized (active) {
                if (active.get(place) != this) return;
                active.remove(place);
                if (deadline != null) deadline.cancel(false);
            }
            reply.finish(clips, error);
        }

        byte[] download() throws IOException {
            HttpURLConnection source = (HttpURLConnection) url.openConnection();
            try {
                source.setInstanceFollowRedirects(false);
                source.setConnectTimeout(timeoutMillis);
                source.setReadTimeout(timeoutMillis);
                source.setRequestProperty("Accept-Encoding", "identity");
                synchronized (active) {
                    if (active.get(place) != this) throw new IOException(CLOSED);
                    connection = source;
                    deadline = timer.schedule(this::expire, timeoutMillis, TimeUnit.MILLISECONDS);
                }
                int status = source.getResponseCode();
                if (status != 200) throw new IOException("Expected HTTP 200, received " + status + ".");
                long length = source.getContentLengthLong();
                if (length > limit) throw tooLarge();
                try (InputStream input = source.getInputStream()) {
                    return read(input, (int) length);
                }
            } finally {
                synchronized (active) { disconnect(); }
            }
        }

        byte[] read(InputStream input, int length) throws IOException {
            if (length >= 0) {
                byte[] bytes = new byte[length];
                int at = 0;
                while (at < length) {
                    checkActive();
                    int count = input.read(bytes, at, Math.min(CHUNK, length - at));
                    if (count < 0) throw new IOException("Incomplete model bundle.");
                    at += count;
                }
                checkActive();
                if (input.read() != -1) throw new IOException("Incorrect model length.");
                return bytes;
            }

            ArrayList<byte[]> chunks = new ArrayList<>();
            int size = 0;
            while (size < limit) {
                checkActive();
                int offset = size % CHUNK;
                if (offset == 0) chunks.add(new byte[Math.min(CHUNK, limit - size)]);
                byte[] chunk = chunks.get(chunks.size() - 1);
                int count = input.read(chunk, offset, chunk.length - offset);
                if (count < 0) break;
                size += count;
            }
            checkActive();
            if (size == limit && input.read() != -1) throw tooLarge();
            byte[] bytes = new byte[size];
            int at = 0;
            for (int i = 0; i < chunks.size(); i++) {
                byte[] chunk = chunks.set(i, null);
                int count = Math.min(chunk.length, size - at);
                System.arraycopy(chunk, 0, bytes, at, count);
                at += count;
            }
            return bytes;
        }

        void checkActive() throws IOException {
            synchronized (active) {
                if (active.get(place) != this) throw new IOException(CLOSED);
            }
        }

        IOException tooLarge() {
            return new IOException("Load a model bundle of at most 96 MiB.");
        }
    }
}
