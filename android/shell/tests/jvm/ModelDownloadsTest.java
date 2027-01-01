package dev.exact.shell;

import java.io.*;
import java.net.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

final class ModelDownloadsTest {
    static class Transfer extends HttpURLConnection {
        final CountDownLatch started = new CountDownLatch(1);
        final CountDownLatch stopped = new CountDownLatch(1);
        final byte[] body;
        Thread reader;
        long length = -1;
        int status = 200;
        public long getContentLengthLong() { return length; }
        Transfer(byte[] body) {
            super(null);
            this.body = body;
        }
        URL address() throws IOException {
            return new URL(null, "https://localhost/model", new URLStreamHandler() {
                protected URLConnection openConnection(URL url) { return Transfer.this; }
            });
        }
        public void connect() {}
        public boolean usingProxy() { return false; }
        public void disconnect() { stopped.countDown(); }
        public int getResponseCode() { return getInstanceFollowRedirects() ? 302 : status; }
        public InputStream getInputStream() {
            reader = Thread.currentThread();
            started.countDown();
            if (body == null) await(stopped);
            return new ByteArrayInputStream(body == null ? new byte[]{9} : body);
        }
    }

    static void await(CountDownLatch event) {
        try {
            if (!event.await(10, TimeUnit.SECONDS)) throw new AssertionError("missing event");
        } catch (InterruptedException e) { throw new AssertionError(e); }
    }

    static void admission(ExactWorldSurface surface) throws Exception {
        try (ModelDownloads ignored = new ModelDownloads(null)) {
            throw new AssertionError("accepted null surface");
        } catch (IllegalArgumentException expected) {}
        BlockingQueue<String> errors = new LinkedBlockingQueue<>();
        ModelDownloads.Reply reply = (shown, error) -> errors.add(String.valueOf(error));
        try (ModelDownloads requests = new ModelDownloads(surface)) {
            try {
                requests.send("stage", null, null);
                throw new AssertionError("accepted null reply");
            } catch (IllegalArgumentException expected) {}
            requests.send("", null, reply);
            expect(errors, "Name a model place reserved by the game.");
            for (String address : new String[]{"http://localhost/model", "https:///model"}) {
                requests.send("stage", new URL(address), reply);
                if (!"Supply an HTTPS model URL.".equals(errors.poll())) throw new AssertionError(address);
            }
            Transfer blocked = new Transfer(null);
            surface.ready = false;
            requests.send("stage", blocked.address(), reply);
            surface.ready = true;
            surface.destroyed = true;
            requests.send("stage", blocked.address(), reply);
            surface.destroyed = false;
            for (int i = 0; i < 2; i++) {
                expect(errors, "Wait for a world with model places to be ready.");
            }
            requests.send("one", blocked.address(), reply);
            await(blocked.started);
            requests.send("two", null, reply);
            requests.send("three", null, reply);
            expect(errors, "Wait for one of the two model places to finish.");
        }
        expect(errors, "Model preview closed.");
        expect(errors, "Model preview closed.");
    }

    static void bounds(ExactWorldSurface surface) throws Exception {
        BlockingQueue<String> errors = new LinkedBlockingQueue<>();
        ModelDownloads.Reply reply = (shown, error) -> errors.add(String.valueOf(error));
        try (ModelDownloads requests = new ModelDownloads(surface, 4, 30000)) {
            Transfer exact = new Transfer(new byte[]{0, -1, 1}) {
                public InputStream getInputStream() {
                    return new ByteArrayInputStream(body) {
                        public int read(byte[] bytes, int offset, int length) {
                            if (bytes.length != body.length) throw new AssertionError("extra buffer");
                            return super.read(bytes, offset, length);
                        }
                    };
                }
            };
            exact.length = exact.body.length;
            requests.send("stage", exact.address(), (shown, error) -> errors.add(shown + " " + error));
            expect(errors, "true null");
            Transfer longFile = new Transfer(new byte[3]);
            longFile.length = 2;
            requests.send("stage", longFile.address(), reply);
            expect(errors, "Incorrect model length.");
            requests.send("stage", new Transfer(new byte[5]).address(), reply);
            expect(errors, "Load a model bundle of at most 96 MiB.");
            Transfer failed = new Transfer(null) {
                public InputStream getInputStream() { throw new OutOfMemoryError("allocation failed"); }
            };
            requests.send("stage", failed.address(), reply);
            expect(errors, "allocation failed");
        }
    }

    static void deadline(ExactWorldSurface surface) throws Exception {
        Transfer stalled = new Transfer(null);
        CountDownLatch release = new CountDownLatch(1);
        BlockingQueue<String> errors = new LinkedBlockingQueue<>();
        try (ModelDownloads requests = new ModelDownloads(surface, 4, 100)) {
            requests.send("stage", stalled.address(), (shown, error) -> {
                errors.add(error);
                await(release);
            });
            expect(errors, "Model download exceeded 30 seconds.");
            await(stalled.stopped);
            requests.send("other", new Transfer(null).address(),
                    (shown, error) -> errors.add("second " + error));
            if (!"second Model download exceeded 30 seconds.".equals(errors.poll(3, TimeUnit.SECONDS)))
                throw new AssertionError("first callback blocked the second deadline");
        } finally {
            release.countDown();
        }
    }

    static void stalledDisconnect(ExactWorldSurface surface) throws Exception {
        CountDownLatch release = new CountDownLatch(1);
        AtomicInteger calls = new AtomicInteger();
        Transfer first = new Transfer(null) {
            public void disconnect() {
                calls.incrementAndGet();
                super.disconnect();
                await(release);
            }
        };
        Transfer next = new Transfer(null);
        BlockingQueue<String> errors = new LinkedBlockingQueue<>();
        ModelDownloads.Reply reply = (shown, error) -> errors.add(String.valueOf(error));
        try (ModelDownloads requests = new ModelDownloads(surface, 4, 100)) {
            requests.send("one", first.address(), reply);
            requests.send("two", next.address(), reply);
            expect(errors, "Model download exceeded 30 seconds.");
            await(next.started);
            expect(errors, "Model download exceeded 30 seconds.");
        } finally {
            release.countDown();
        }
        await(next.stopped);
        if (calls.get() != 1) throw new AssertionError("duplicate disconnect");
    }

    static void frame(ExactWorldSurface surface) throws Exception {
        BlockingQueue<String> replies = new LinkedBlockingQueue<>();
        try (ModelDownloads requests = new ModelDownloads(surface)) {
            requests.send("held", new Transfer(new byte[]{1}).address(),
                    (shown, error) -> replies.add("load " + shown + " " + error));
            WorldModels.send(surface, "await-load", null);
            try {
                requests.send("clear", null,
                        (shown, error) -> replies.add("clear " + shown + " " + error));
                if (replies.poll(250, TimeUnit.MILLISECONDS) != null)
                    throw new AssertionError("clear overtook the frame");
            } finally {
                WorldModels.send(surface, "release-load", null);
            }
            expect(replies, "load true null");
            expect(replies, "clear false null");
        }
    }

    static void exercise(ExactWorldSurface surface) throws Exception {
        frame(surface);
        Transfer held = new Transfer(new byte[]{1});
        BlockingQueue<String> closed = new LinkedBlockingQueue<>();
        try (ModelDownloads controller = new ModelDownloads(surface)) {
            controller.send("held", held.address(), (shown, error) -> closed.add(String.valueOf(error)));
            WorldModels.send(surface, "await-load", null);
        }
        try {
            expect(closed, "Model preview closed.");
            if (!held.reader.isAlive()) throw new AssertionError("frame wait ended before release");
        } finally {
            WorldModels.send(surface, "release-load", null);
        }
        held.reader.join(10000);
        if (held.reader.isAlive() || !closed.isEmpty()) throw new AssertionError("late frame reply");
        admission(surface);
        bounds(surface);
        deadline(surface);
        stalledDisconnect(surface);
        BlockingQueue<String> replies = new LinkedBlockingQueue<>();
        BlockingQueue<String> replaced = new LinkedBlockingQueue<>();
        Transfer first = new Transfer(null);
        Transfer last = new Transfer(null);
        ModelDownloads requests = new ModelDownloads(surface);
        try {
            requests.send("stage", first.address(), (shown, error) -> replaced.add("first " + error));
            await(first.started);
            requests.sendWithClips("stage", new Transfer(new byte[]{0, -1, 1}).address(),
                    (clips, error) -> replies.add("load " + clips + " " + error));
            await(first.stopped);
            expect(replaced, "first Model request replaced.");
            expect(replies, "load [[\"Left\",0.5],[\"Look up ↑\",1.25],[\"Right\",2.0]] null");
            requests.send("stage", null, (shown, error) -> replies.add("clear " + shown + " " + error));
            expect(replies, "clear false null");
            if (!replaced.isEmpty()) throw new AssertionError("duplicate reply");
            Transfer oversized = new Transfer(new byte[0]);
            oversized.length = (96 << 20) + 1;
            requests.send("stage", oversized.address(), (shown, error) -> replies.add(error));
            expect(replies, "Load a model bundle of at most 96 MiB.");
            if (oversized.started.getCount() == 0) throw new AssertionError("read oversized body");
            Transfer shortFile = new Transfer(new byte[1]);
            shortFile.length = 2;
            requests.send("stage", shortFile.address(), (shown, error) -> replies.add(error));
            expect(replies, "Incomplete model bundle.");
            Transfer redirect = new Transfer(new byte[0]);
            redirect.status = 302;
            requests.send("stage", redirect.address(), (shown, error) -> replies.add(error));
            expect(replies, "Expected HTTP 200, received 302.");
            requests.send("stage", last.address(), (shown, error) -> replies.add("last " + error));
            await(last.started);
        } finally {
            requests.close();
        }
        await(last.stopped);
        last.reader.join(10000);
        if (last.reader.isAlive()) throw new AssertionError("worker still running");
        expect(replies, "last Model preview closed.");
        requests.close();
        requests.send("stage", null, (shown, error) -> replies.add("late " + error));
        expect(replies, "late Model preview closed.");
        if (!replies.isEmpty()) throw new AssertionError("duplicate close reply");
    }

    static void expect(BlockingQueue<String> replies, String expected) throws Exception {
        String actual = replies.poll(10, TimeUnit.SECONDS);
        if (!expected.equals(actual)) throw new AssertionError(expected + " got " + actual);
    }
}
