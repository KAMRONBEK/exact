package exact.android;

import android.app.ApplicationExitInfo;
import android.content.res.AssetManager;
import java.io.FileNotFoundException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import kotlin.Unit;

/** The parts of the update client that decide without the system. */
public final class UpdatesTest {
    public static void main(String[] args) throws Exception {
        filesOfOneRelease();
        aRefusedLinkKeepsTheUpdate();
        anOpenWindowKeepsItsRelease();
        windowsOpenInTurn();
        endsOfALaunch();
        aLaunchOfAnotherApk();
        aFailedDownloadKeepsTheApp();
        System.out.println("UpdatesTest passed");
    }

    private static ReleaseFiles release(Map<String, byte[]> update) {
        ReleaseFiles files = new ReleaseFiles(new AssetManager());
        files.setUpdate(CompletableFuture.completedFuture(update));
        return files;
    }

    private static String read(ReleaseFiles files, String name) throws Exception {
        return new String(files.open(name).readAllBytes());
    }

    private static void filesOfOneRelease() throws Exception {
        check(read(release(null), "app.ibc").equals("APK app.ibc"), "the embedded release");
        Map<String, byte[]> update = new HashMap<>();
        update.put("app.plan", "new plan".getBytes());
        update.put("app.ibc", null);
        update.put("vectors.bin", "new icons".getBytes());
        check(read(release(update), "app.plan").equals("new plan"), "the update's plan");
        check(read(release(update), "vectors.bin").equals("new icons"), "the update's icons");
        String paired = null;
        try {
            paired = read(release(update), "app.ibc");
        } catch (FileNotFoundException expected) {
        }
        check(paired == null, "an update never runs with a file of the APK: " + paired);
    }

    /** The windows of a process that runs an update, whose refusal selects the APK's release. */
    private static ReleaseWindows windows(List<String> dropped) {
        Map<String, byte[]> update = new HashMap<>();
        update.put("app.plan", "new plan".getBytes());
        ReleaseFiles files = release(update);
        return new ReleaseWindows(files, refusal -> {
            dropped.add(String.valueOf(refusal));
            files.setUpdate(CompletableFuture.completedFuture(null));
            return Unit.INSTANCE;
        });
    }

    private static void aRefusedLinkKeepsTheUpdate() {
        List<String> dropped = new ArrayList<>();
        List<String> opened = new ArrayList<>();
        long session = windows(dropped).open((files, start) -> {
            opened.add(start);
            check(opened.size() < 3, "a refused link opens the app without it: " + opened);
            if (!"/".equals(start)) throw new IllegalStateException("no such route");
            return 7L;
        });
        check(session == 7 && dropped.isEmpty(), "a refused link keeps the update: " + dropped);
    }

    private static void anOpenWindowKeepsItsRelease() {
        List<String> dropped = new ArrayList<>();
        ReleaseWindows windows = windows(dropped);
        long first = windows.open((files, start) -> plan(files).equals("new plan") ? 0L : 7L);
        check(first == 7 && dropped.size() == 1, "a refused update gives way to the release before");

        dropped.clear();
        windows = windows(dropped);
        windows.open((files, start) -> 7L);
        long second = windows.open((files, start) -> 0L);
        check(second == 0 && dropped.isEmpty(), "an open window keeps its release");
    }

    /** The second window starts while the first one still opens the update that it then refuses. */
    private static void windowsOpenInTurn() throws Exception {
        ReleaseWindows windows = windows(new ArrayList<>());
        AtomicBoolean started = new AtomicBoolean();
        AtomicReference<String> second = new AtomicReference<>();
        Thread other = new Thread(() -> windows.open((files, start) -> {
            second.set(plan(files));
            return 8L;
        }));
        windows.open((files, start) -> {
            if (!plan(files).equals("new plan")) return 7L;
            if (!started.getAndSet(true)) other.start();
            long end = System.nanoTime() + 60_000_000_000L;
            while (other.getState() != Thread.State.BLOCKED && second.get() == null) {
                check(System.nanoTime() < end, "the second window neither waits nor opens");
                Thread.onSpinWait();
            }
            return 0L;
        });
        other.join();
        check("APK app.plan".equals(second.get()), "windows open in turn: " + second.get());
    }

    private static String plan(ReleaseFiles files) {
        try {
            return read(files, "app.plan");
        } catch (Exception failure) {
            throw new AssertionError(failure);
        }
    }

    private static void endsOfALaunch() {
        int[] crashes = {
            ApplicationExitInfo.REASON_CRASH,
            ApplicationExitInfo.REASON_CRASH_NATIVE,
            ApplicationExitInfo.REASON_ANR,
            ApplicationExitInfo.REASON_INITIALIZATION_FAILURE,
        };
        for (int reason : crashes) end(reason, 0, 7, 2_000);
        int[] stops = {
            ApplicationExitInfo.REASON_LOW_MEMORY,
            ApplicationExitInfo.REASON_USER_REQUESTED,
            ApplicationExitInfo.REASON_USER_STOPPED,
            ApplicationExitInfo.REASON_PERMISSION_CHANGE,
            ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE,
            ApplicationExitInfo.REASON_DEPENDENCY_DIED,
            ApplicationExitInfo.REASON_OTHER,
            ApplicationExitInfo.REASON_FREEZER,
            ApplicationExitInfo.REASON_PACKAGE_STATE_CHANGE,
            ApplicationExitInfo.REASON_PACKAGE_UPDATED,
        };
        for (int reason : stops) end(reason, 0, 7, -1);
        end(ApplicationExitInfo.REASON_SIGNALED, 9, 7, -1);
        end(ApplicationExitInfo.REASON_SIGNALED, 11, 7, 2_000);
        // Unknown ends keep the rule for a launch without a report.
        end(ApplicationExitInfo.REASON_EXIT_SELF, 1, 0, -1);
        end(ApplicationExitInfo.REASON_UNKNOWN, 0, 0, -1);
        check(PriorExit.Companion.of(7, -5, ApplicationExitInfo.REASON_CRASH, 0).getCrashed() == 0,
            "a clock that moved back leaves a crash a crash");
    }

    private static void aLaunchOfAnotherApk() {
        String apk = "a".repeat(64);
        byte[] name = ("exact.launch " + apk + " 7 1000").getBytes();
        check(name.length <= 128 - 20, "the system keeps 128 bytes of a name");
        kotlin.Pair<Long, Long> launch = PriorExit.Companion.launch(name, apk);
        check(launch.getFirst() == 7 && launch.getSecond() == 1000, "a launch of this APK: " + launch);
        check(PriorExit.Companion.launch(name, "b".repeat(64)) == null, "another APK's launch is not this one's");
        check(PriorExit.Companion.launch(null, apk) == null, "a process that ran no update has no name");
        check(PriorExit.Companion.launch("other".getBytes(), apk) == null, "a name the app chose");
    }

    private static void aFailedDownloadKeepsTheApp() {
        try {
            UpdateDownloadKt.attempt(() -> {
                throw new OutOfMemoryError("no room for the file");
            });
        } catch (OutOfMemoryError failure) {
            throw new AssertionError("a failed download ends the app", failure);
        }
    }

    private static void end(int reason, int status, long boot, long crashed) {
        PriorExit prior = PriorExit.Companion.of(7, 2_000, reason, status);
        check(prior.getBoot() == boot && prior.getCrashed() == crashed,
            "reason " + reason + ": boot " + prior.getBoot() + ", crashed " + prior.getCrashed());
    }

    private static void check(boolean holds, String what) {
        if (!holds) throw new AssertionError(what);
    }
}
