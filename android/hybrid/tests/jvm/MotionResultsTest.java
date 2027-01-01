package exact.android;

import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Canvas;
import android.os.SystemClock;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import kotlin.Unit;
import static exact.android.SceneKt.*;

/** When the canvas answers for a motion that an action awaits. The motion library's doubles say what plays. */
final class MotionResultsTest {
    private static final int CARD = 2;
    private static final long PLAYER = (1L << 32) + CARD;
    private static final String FADE = "3 0.5 0 0 0";
    private static final String SLIDE = "0 240 0 0 0";

    private final SceneState scene = new SceneState();
    private final SceneNode page = new SceneNode(1);
    private final SceneNode card = new SceneNode(CARD);
    private final List<String> answers = new ArrayList<>();
    private final ExactCanvasView canvas;

    private MotionResultsTest() {
        MotionResultsNative.playing.clear();
        MotionResultsNative.player = 1;
        MotionResultsNative.starting = null;
        page.setWidth(400);
        page.setHeight(700);
        page.setChildren(new int[]{CARD});
        card.setParentId(1);
        card.setWidth(200);
        card.setHeight(80);
        scene.getNodes().put(1, page);
        scene.getNodes().put(CARD, card);
        scene.setRoots(new int[]{1});
        scene.setRevision(1);
        canvas = canvas();
        scene.setMotionResults$main(new MotionResults(scene, canvas, node -> null));
        SystemClock.setUptimeMillisForTest(1000);
        LayoutNative.part = 0;
        styled("");
    }

    private ExactCanvasView canvas() {
        var context = new Context();
        context.getResources().getDisplayMetrics().density = 1f;
        var made = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> Unit.INSTANCE, (id, y) -> Unit.INSTANCE,
                (revision, id, generation, kind, value) -> {
                    if (kind == 61) answers.add(value + " at " + revision);
                    return Unit.INSTANCE;
                }, () -> Unit.INSTANCE);
        made.setSizeForTest(400, 700);
        return made;
    }

    /** Gives the card a scale of its own, or keyframes. */
    private void styled(String wire) {
        var text = wire.getBytes(StandardCharsets.UTF_8);
        var row = ByteBuffer.allocate(96 + text.length).order(ByteOrder.LITTLE_ENDIAN);
        row.putInt(0x4e544f4d).putInt(1).putInt(CARD).putInt(0).putInt(0).putInt(0);
        row.putFloat(0).putFloat(0).putFloat(2).putFloat(2);
        row.putInt(wire.isEmpty() ? 0 : 128 | 16 | 32 | 256).put(new byte[24]);
        if (!wire.isEmpty()) row.putFloat(0).putFloat(0).putFloat(0).putInt(text.length).put(text);
        CanvasMotionKt.readMotion(scene, row.flip());
        SceneMetadataKt.rebuildGestureAncestors(scene);
        sync();
    }

    private void sync() {
        scene.setGesturesVersion(scene.getGesturesVersion() + 1);
        canvas.onSceneUpdated();
    }

    private static byte[] encodeTickets(int... tickets) {
        if (tickets.length == 0) return new byte[0];
        var buf = ByteBuffer.allocate(8 + tickets.length * 4).order(ByteOrder.LITTLE_ENDIAN);
        buf.putInt(0x45584D41).putInt(tickets.length / 2);
        for (int word : tickets) buf.putInt(word);
        return buf.array();
    }

    /** One update, which makes the players do what `change` says. The tickets come in pairs with their elements. */
    private void update(Runnable change, int... tickets) {
        scene.setRevision(scene.getRevision() + 1);
        var buf = ByteBuffer.wrap(encodeTickets(tickets)).order(ByteOrder.LITTLE_ENDIAN);
        MotionResultsKt.readAwaited(scene, buf);
        same(0, buf.remaining(), "the tickets are read");
        change.run();
        sync();
        scene.getMotionResults$main().settle();
    }

    private static void plays(String... tracks) { MotionResultsNative.playing.put(PLAYER, List.of(tracks)); }

    /** The next frame, and what it answers. */
    private List<String> frame() {
        answers.clear();
        var frames = new ArrayList<>(canvas.framesForTest);
        canvas.framesForTest.clear();
        frames.forEach(Runnable::run);
        return List.copyOf(answers);
    }

    private static void same(Object expected, Object actual, String why) {
        if (!java.util.Objects.equals(expected, actual)) throw new AssertionError(why + ": expected " + expected + ", got " + actual);
    }

    private void quiet() {
        same(List.of(), frame(), "nothing is left to answer");
        same(0, canvas.framesForTest.size(), "and no frame is asked for");
    }

    private static void answersOnceAfterTheLastTrack() {
        var trial = new MotionResultsTest();
        plays("@pulse");
        trial.update(() -> plays("@pulse", FADE, SLIDE), 7, CARD);
        same(List.of(), trial.frame(), "both play");
        plays("@pulse", SLIDE);
        same(List.of(), trial.frame(), "one plays on");
        plays("@pulse");
        same(List.of(), trial.frame(), "the last pose is not on the screen yet");
        same(List.of("7 finished at 2"), trial.frame(), "the animation of before is not awaited");
        trial.quiet();
    }

    private static void reversingTheListFinishesOnlyTheReturn() {
        var trial = new MotionResultsTest();
        trial.update(() -> plays("transform skewX(60deg) scale(1, 2)"), 7, CARD);
        trial.update(() -> plays("transform none"), 8, CARD);
        same(List.of("7 cancelled at 3"), trial.frame(), "reversed");
        plays("transform none ended");
        same(List.of(), trial.frame(), "show the resting list");
        same(List.of("8 finished at 3"), trial.frame(), "the return finished");
        trial.quiet();
    }

    private static void waitsForTheWindowToReturn() {
        var trial = new MotionResultsTest();
        trial.update(() -> plays(SLIDE), 7, CARD);
        trial.canvas.setWindowVisibilityForTest(android.view.View.GONE);
        plays();
        trial.quiet();
        trial.canvas.setWindowVisibilityForTest(android.view.View.VISIBLE);
        same(List.of(), trial.frame(), "first frame back shows the final pose");
        same(List.of("7 finished at 2"), trial.frame(), "the page can take focus again");
        trial.quiet();
    }

    private static void answersOnTheNextFrameIfNothingPlays() {
        var trial = new MotionResultsTest();
        plays(FADE);
        trial.update(() -> {}, 7, CARD, 8, 0);
        same(List.of("7 finished at 2", "8 finished at 2"), trial.frame(), "nothing started");
        trial.quiet();
    }

    private static void anUpdateThatTakesATrackOverCancels() {
        var trial = new MotionResultsTest();
        trial.update(() -> plays(FADE, SLIDE), 7, CARD);
        trial.update(() -> {});
        same(List.of(), trial.frame(), "another update leaves it alone");
        trial.update(() -> plays(FADE, "0 0 0 0 0"), 8, CARD);
        same(List.of("7 cancelled at 4"), trial.frame(), "turned around");
        trial.update(() -> {
            trial.page.setChildren(new int[0]);
            trial.scene.getNodes().remove(CARD);
            plays();
        });
        same(List.of("8 cancelled at 5"), trial.frame(), "removed");
        trial.quiet();
    }

    /** The clock goes on between the reading of an update and the last of its changes. */
    private static void aTrackThatEndsDuringAnotherUpdateIsNotCancelled() {
        var trial = new MotionResultsTest();
        trial.update(() -> plays(FADE, SLIDE), 7, CARD);
        trial.update(() -> plays(FADE + " ended", SLIDE));
        same(List.of(), trial.frame(), "the slide plays on");
        plays(FADE + " ended", SLIDE + " ended");
        trial.frame();
        same(List.of("7 finished at 3"), trial.frame(), "after the slide");
        trial.quiet();
    }

    /** An undo can arrive before the answer. The engine then has to know that the answer is older. */
    private static void anAnswerNamesTheRevisionThatTheMotionEndedIn() {
        for (boolean seen : new boolean[]{true, false}) {
            var trial = new MotionResultsTest();
            trial.update(() -> plays(SLIDE), 7, CARD);
            plays();
            if (seen) same(List.of(), trial.frame(), "ended");
            trial.update(() -> plays("0 0 0 0 0"));
            same(List.of("7 finished at 2"), trial.frame(), "ended before the undo");
        }
    }

    /** The box starts its keyframes when the page is in view, and the action waits for them. */
    private static void waitsForKeyframesThatNobodyHasSeen() {
        var trial = new MotionResultsTest();
        trial.page.setFlags(FLAG_COVERED);
        trial.update(() -> trial.styled("enter"), 7, CARD);
        same("enter", MotionResultsNative.starting, "asks for the keyframes to come");
        for (int i = 0; i < 3; i++) same(List.of(), trial.frame(), "covered");
        trial.page.setFlags(0);
        trial.update(() -> plays("@enter"));
        same(null, MotionResultsNative.starting, "they have started");
        plays();
        trial.frame();
        same(List.of("7 finished at 3"), trial.frame(), "after the keyframes");

        android.animation.ValueAnimator.enabled = false;
        trial.page.setFlags(FLAG_COVERED);
        trial.update(() -> trial.styled("leave"), 8, CARD);
        android.animation.ValueAnimator.enabled = true;
        same(List.of("8 finished at 4"), trial.frame(), "without system animations");
    }

    private static ByteBuffer timing() {
        return ByteBuffer.allocate(24).order(ByteOrder.LITTLE_ENDIAN).putInt(0).putFloat(1).putFloat(0)
                .putFloat(0).putFloat(0).putFloat(0).flip();
    }

    private static void joinsTheLayoutTransition() {
        var trial = new MotionResultsTest();
        var layout = trial.scene.getLayoutMotion$main();
        layout.read(trial.card, timing(), true);
        layout.commit(false);
        trial.update(() -> {
            trial.card.setWidth(300);
            layout.geometry(trial.card, trial.card.getGeneration(), 1, 0, 0, 200, 80);
            layout.commit(false);
            plays(FADE);
        }, 7, CARD);
        plays();
        same(List.of(), trial.frame(), "the box still grows");
        same(List.of(), trial.frame(), "and grows");
        LayoutNative.part = 1;
        same(List.of(), trial.frame(), "the clock has reached the end");
        same(List.of(), trial.frame(), "the box still shows the old sample");
        layout.doFrame(System.nanoTime());
        same(List.of(), trial.frame(), "the final pose has just been applied");
        same(List.of("7 finished at 2"), trial.frame(), "the box has grown");
        LayoutNative.part = 0;
    }

    /** An update that changes the timing of the box also takes its clock to the end. */
    private static void aLayoutTransitionThatEndsDuringAnotherUpdateIsNotCancelled() {
        var trial = new MotionResultsTest();
        var layout = trial.scene.getLayoutMotion$main();
        layout.read(trial.card, timing(), true);
        layout.commit(false);
        trial.update(() -> {
            trial.card.setWidth(300);
            layout.geometry(trial.card, trial.card.getGeneration(), 1, 0, 0, 200, 80);
            layout.commit(false);
            plays(SLIDE);
        }, 7, CARD);
        trial.update(() -> {
            LayoutNative.part = 1;
            layout.read(trial.card, timing(), true);
            layout.commit(false);
        });
        same(List.of(), trial.frame(), "the slide plays on");
        plays(SLIDE + " ended");
        trial.frame();
        same(List.of("7 finished at 3"), trial.frame(), "after the slide");
        LayoutNative.part = 0;
    }

    /** The scene reads the tickets after the exit. The window of an app in the background draws no frame of it. */
    private static void waitsForAnExitThatTheWindowDoesNotDraw() {
        for (boolean draws : new boolean[]{true, false}) {
            var trial = new MotionResultsTest();
            trial.scene.getExits$main().setView(trial.canvas);
            byte[] looks = "5 7 1 1 0 0.4;9 9 1 1 0 0".getBytes();
            var buf = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN);
            buf.putLong(2).putInt(0).put((byte) 3).putInt(1).putInt(CARD).putInt(CARD).putInt(looks.length).put(looks);
            buf.put(encodeTickets(7, CARD));
            buf.putInt(1).putInt(1).putInt(1).putInt(CARD);
            buf.putInt(0).putInt(1).putInt(1).put((byte) MASK_CHILDREN).putInt(0);
            for (int i = 0; i < 4; i++) buf.putInt(0);
            trial.scene.applyDelta(Arrays.copyOf(buf.array(), buf.position()));
            trial.sync();
            trial.scene.getMotionResults$main().settle();
            if (draws) trial.canvas.draw(new Canvas());
            same(List.of(), trial.frame(), "it leaves");
            SystemClock.setUptimeMillisForTest(1300);
            if (draws) trial.canvas.draw(new Canvas());
            same(List.of(), trial.frame(), "it has left");
            same(List.of("7 finished at 2"), trial.frame(), "after the exit");
            trial.quiet();
            trial.canvas.draw(new Canvas());
            same(0, ExitNative.live, "the next drawing lets go of the exit");
        }
    }

    /** An open dialog has a player of its own. */
    private static void asksTheCanvasThatShowsTheElement() {
        var trial = new MotionResultsTest();
        var sheet = trial.canvas();
        trial.scene.setMotionResults$main(new MotionResults(trial.scene, trial.canvas, node -> node == trial.card ? sheet : null));
        trial.update(() -> plays(FADE), 7, CARD);
        same(List.of("7 finished at 2"), trial.frame(), "the sheet's player has no such box");
        sheet.onSceneUpdated();
        plays();
        trial.update(() -> plays(FADE), 8, CARD);
        same(List.of(), trial.frame(), "the sheet plays it");
        plays();
        trial.frame();
        same(List.of("8 finished at 3"), trial.frame(), "the page answers");
    }

    private static void removingACardFromASheetCancelsItsMotion() {
        var trial = new MotionResultsTest();
        var sheet = trial.canvas();
        sheet.onSceneUpdated();
        trial.scene.setMotionResults$main(new MotionResults(trial.scene, trial.canvas, node -> sheet));
        // Only the sheet plays the transition.
        MotionResultsNative.player = 2;
        sheet.getGestures$main().setHandle$main(2);
        trial.update(() -> plays(SLIDE), 7, CARD);
        var buf = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN);
        buf.putLong(3).putInt(0).put((byte) 0);
        buf.putInt(1).putInt(1).putInt(1).putInt(CARD);
        buf.putInt(0).putInt(1).putInt(1).put((byte) MASK_CHILDREN).putInt(0);
        for (int i = 0; i < 4; i++) buf.putInt(0);
        trial.scene.applyDelta(Arrays.copyOf(buf.array(), buf.position()));
        trial.sync();
        trial.scene.getMotionResults$main().settle();
        same(List.of("7 cancelled at 3"), trial.frame(), "the card left the sheet mid-slide");
        trial.quiet();
    }

    private static void refusesTheTicketWithTheScene() {
        var trial = new MotionResultsTest();
        var buf = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN);
        buf.putLong(2).putInt(0).put((byte) 0);
        buf.put(encodeTickets(7, CARD));
        buf.putInt(1).putInt(1);
        for (int i = 0; i < 7; i++) buf.putInt(0);
        buf.put((byte) 1);
        try {
            trial.scene.applyDelta(Arrays.copyOf(buf.array(), buf.position()));
            throw new AssertionError("accepted a trailing byte");
        } catch (IllegalStateException e) {
            if (!e.getMessage().contains("trailing 1")) throw e;
            trial.scene.resetOnDecodeFailure();
        }
        trial.scene.getNodes().put(1, new SceneNode(1));
        trial.scene.setRoots(new int[]{1});
        trial.update(() -> {}, 8, 0);
        same(List.of("8 finished at 1"), trial.frame(), "only the recovery ticket");
        trial.quiet();
    }

    private static void destroyingThePageStopsTheAnswer() {
        var trial = new MotionResultsTest();
        trial.update(() -> {}, 7, 0);
        trial.canvas.getGestures$main().setHandle$main(0);
        trial.canvas.destroyGestures();
        same(0, trial.canvas.framesForTest.size(), "the page has no callback after destruction");
        trial.quiet();
    }

    private static void eachEntryKeepsItsOwnEnd() {
        var added = new MotionResultsTest();
        plays("@pulse");
        added.update(() -> plays("@pulse", "@pulse"), 7, CARD);
        same(List.of(), added.frame(), "the new first pulse is playing");
        plays("@pulse ended", "@pulse");
        added.frame();
        same(List.of("7 finished at 2"), added.frame(), "only the new pulse counts");
        added.quiet();

        var original = new MotionResultsTest();
        original.update(() -> plays("@pulse"), 7, CARD);
        original.update(() -> plays("@pulse", "@pulse"));
        same(List.of(), original.frame(), "the original pulse is still playing");
        plays("@pulse", "@pulse ended");
        original.frame();
        same(List.of("7 finished at 3"), original.frame(), "the new pulse cannot delay the original");
        original.quiet();

        var removed = new MotionResultsTest();
        removed.update(() -> plays("@pulse", "@pulse"), 7, CARD);
        removed.update(() -> plays("@pulse"));
        same(List.of("7 cancelled at 3"), removed.frame(), "the first pulse was removed");
        removed.quiet();

        var paused = new MotionResultsTest();
        paused.update(() -> plays("@pulse", "@pulse inactive"), 7, CARD);
        paused.update(() -> plays("@pulse"));
        same(List.of("7 cancelled at 3"), paused.frame(), "the paused entry kept the last slot");
        paused.quiet();

        var shorter = new MotionResultsTest();
        shorter.update(() -> plays("@pulse"), 7, CARD);
        shorter.update(() -> plays("@pulse ended"));
        same(List.of("7 finished at 3"), shorter.frame(), "the new end has passed");
        shorter.quiet();
    }

    private static void keepsTheAgeOfASurvivingEntry() {
        var extended = new MotionResultsTest();
        plays("@pulse ended");
        extended.update(() -> plays("@pulse"), 7, CARD);
        same(List.of("7 finished at 2"), extended.frame(), "extending pulse starts nothing");
        extended.quiet();

        var longer = new MotionResultsTest();
        plays("@pulse ended");
        longer.update(() -> plays("@flash", "@pulse"), 7, CARD);
        plays("@flash ended", "@pulse");
        longer.frame();
        same(List.of("7 finished at 2"), longer.frame(), "only flash delays the answer");
        longer.quiet();

        var covered = new MotionResultsTest();
        covered.page.setFlags(FLAG_COVERED);
        long before = SystemClock.elapsedRealtime();
        try {
            SystemClock.setElapsedRealtimeForTest(1400);
            covered.update(() -> covered.styled("@1000:pulse"), 8, CARD);
            SystemClock.setElapsedRealtimeForTest(1450);
            covered.update(() -> covered.styled("@1000:flash,pulse"));
            same("@1000:450:flash,pulse", MotionResultsNative.starting, "the pending list keeps its age");
            covered.page.setFlags(0);
            covered.update(() -> plays("@flash", "@pulse ended"));
            same(List.of("8 finished at 4"), covered.frame(), "the original wait follows only pulse");
        } finally {
            SystemClock.setElapsedRealtimeForTest(before);
        }
    }

    private static void onlyANewExplicitStartReplacesTheWait() {
        var restarted = new MotionResultsTest();
        restarted.styled("@1000:pulse");
        plays("@pulse ended");
        restarted.update(() -> {
            restarted.styled("@1500:pulse");
            plays("@pulse");
        }, 7, CARD);
        same(List.of(), restarted.frame(), "a new start opens a new wait");
        plays("@pulse ended");
        restarted.frame();
        same(List.of("7 finished at 2"), restarted.frame(), "the restarted pulse ended");
        restarted.quiet();

        var running = new MotionResultsTest();
        running.update(() -> {
            running.styled("@1000:pulse");
            plays("@pulse");
        }, 7, CARD);
        running.update(() -> running.styled("pulse"), 8, CARD);
        same(List.of("8 finished at 3"), running.frame(), "clearing the start keeps the original wait");
        running.update(() -> running.styled("@1000:pulse"), 9, CARD);
        same(List.of("7 cancelled at 4"), running.frame(), "setting the start again replaces the wait");
        plays("@pulse ended");
        running.frame();
        same(List.of("9 finished at 4"), running.frame(), "the new wait follows the new start");
        running.quiet();
    }

    static void run() {
        onlyANewExplicitStartReplacesTheWait();
        keepsTheAgeOfASurvivingEntry();
        eachEntryKeepsItsOwnEnd();
        removingACardFromASheetCancelsItsMotion();
        refusesTheTicketWithTheScene();
        destroyingThePageStopsTheAnswer();
        answersOnceAfterTheLastTrack();
        reversingTheListFinishesOnlyTheReturn();
        waitsForTheWindowToReturn();
        answersOnTheNextFrameIfNothingPlays();
        anUpdateThatTakesATrackOverCancels();
        aTrackThatEndsDuringAnotherUpdateIsNotCancelled();
        aLayoutTransitionThatEndsDuringAnotherUpdateIsNotCancelled();
        anAnswerNamesTheRevisionThatTheMotionEndedIn();
        waitsForKeyframesThatNobodyHasSeen();
        joinsTheLayoutTransition();
        waitsForAnExitThatTheWindowDoesNotDraw();
        asksTheCanvasThatShowsTheElement();
        System.out.println("MotionResultsTest passed");
    }
}

final class MotionResultsNative {
    static final Map<Long, List<String>> playing = new HashMap<>();
    static String starting;
    static long player;

    static String tracks(long handle, long node, double now, String waits) {
        if (handle != player) return "";
        starting = waits;
        var tracks = new ArrayList<>(playing.getOrDefault(node, List.of()));
        if (waits != null && !waits.isEmpty()) {
            // The test list spells out the names that the native player decodes from EXKA.
            String names = waits.substring(waits.lastIndexOf(':') + 1);
            for (String name : names.split(",")) tracks.add("@" + name);
        }
        return String.join("\n", tracks);
    }
}
