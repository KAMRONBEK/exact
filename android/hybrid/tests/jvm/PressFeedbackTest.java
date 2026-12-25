package exact.android;

import android.animation.ValueAnimator;
import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Canvas;
import android.os.SystemClock;
import android.view.MotionEvent;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import kotlin.Unit;
import static android.view.MotionEvent.*;
import static exact.android.SceneKt.*;

// Drive the production canvas through a press and read the paint it records. The easing stand-in is linear.
final class PressFeedbackTest {
    private static final int GREY = 0xFF808080, WHITE = 0xFFFFFFFF;
    private static final int OPACITY = 1, ABSOLUTE = 2, SCALE = 4, BACKGROUND = 8;

    private final Context context = new Context();
    private final SceneState scene = new SceneState();
    private final SceneNode port = new SceneNode(1);
    private final SceneNode button = new SceneNode(2);
    private final SceneNode plain = new SceneNode(3);
    private final ExactCanvasView canvas;
    private int presses, overlaySyncs, overlayFill;
    private long now = 1000;

    private PressFeedbackTest(int flags, float opacity, float scale, int background) {
        context.getResources().getDisplayMetrics().density = 1f;
        port.setWidth(400);
        port.setHeight(700);
        port.setChildren(new int[]{2, 3});
        for (var node : new SceneNode[]{button, plain}) {
            node.setParentId(1);
            node.setFlags(FLAG_PRESSABLE);
            node.setWidth(200);
            node.setHeight(100);
            node.setBgColor(GREY);
            scene.getNodes().put(node.getId(), node);
        }
        plain.setY(200);
        scene.getNodes().put(1, port);
        scene.setRoots(new int[]{1});
        style(flags, opacity, scale, background);
        canvas = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> Unit.INSTANCE,
                (id, y) -> Unit.INSTANCE,
                (rev, id, gen, kind, value) -> { if (kind == PressDetailKt.ACTIVATE) presses++; return Unit.INSTANCE; },
                () -> Unit.INSTANCE);
        canvas.setSizeForTest(400, 700);
        canvas.setVideoTransformListener$main(() -> {
            overlaySyncs++;
            overlayFill = button.getBgColor();
            return Unit.INSTANCE;
        });
        SystemClock.setUptimeMillisForTest(now);
    }

    private void style(int flags, float opacity, float scale, int background) {
        var row = ByteBuffer.allocate(14).put((byte) (0x10 | flags))
                .putFloat(opacity).putFloat(scale).putInt(background).put((byte) 0);
        scene.readPress$main(button, row.flip());
        check(row.position() == 13, "the press record left the field tag unread");
    }

    private static void check(boolean ok, String why) {
        if (!ok) throw new AssertionError(why);
    }

    private void touch(int action, float y) {
        var event = MotionEvent.obtain(1, now, action, 80, y, 0);
        canvas.onTouchEvent(event);
        event.recycle();
    }

    /** Show the last frame, let time pass, and return how [y]'s box paints after the next frame or timer. */
    private String after(long ms, float y) {
        canvas.getViewTreeObserver().dispatchFrameCommitForTest();
        return whileBusy(ms, y);
    }

    /** The same, with the last frame still waiting for the display. */
    private String whileBusy(long ms, float y) {
        now += ms;
        SystemClock.setUptimeMillisForTest(now);
        var task = canvas.frameForTest != null ? canvas.frameForTest : canvas.delayedForTest;
        canvas.frameForTest = null;
        canvas.delayedForTest = null;
        if (task != null) task.run();
        return paint(y);
    }

    private String paint(float y) {
        var restingOpacity = button.getOpacity();
        var target = new Canvas() {
            @Override public boolean isHardwareAccelerated() { return false; }
        };
        canvas.onDraw(target);
        check(button.getBgColor() == GREY && button.getOpacity() == restingOpacity, "pressed paint stayed on the scene");
        float scale = 1f;
        int alpha = 255;
        float top = 0f;
        for (var op : target.ops) {
            if (op.op.equals("translate")) top = op.t;
            if (op.op.equals("scale")) scale = op.l;
            if (op.op.startsWith("saveLayer")) alpha = op.alpha;
            if (op.op.equals("restore")) {
                scale = 1f;
                alpha = 255;
            }
            if (!op.op.equals("drawRect") && !op.op.equals("drawPath")) continue;
            if (op.t == y || top == y) return String.format("%.3f %d %08x", scale, alpha, op.color);
        }
        return "nothing";
    }

    private static final String RESTING = "1.000 255 ff808080";

    private void expect(String want, String got, String when) {
        check(want.equals(got), when + ": expected " + want + ", got " + got);
    }

    private static PressFeedbackTest all() {
        return new PressFeedbackTest(OPACITY | SCALE | BACKGROUND, 0.6f, 0.9f, WHITE);
    }

    private static void heldThenLifted() {
        var t = all();
        t.expect(RESTING, t.paint(0), "before the press");
        t.touch(ACTION_DOWN, 50);
        t.expect("0.950 204 ffc0c0c0", t.after(60, 0), "halfway in");
        t.expect("0.900 153 ffffffff", t.after(60, 0), "held");
        check(t.canvas.frameForTest == null && t.canvas.delayedForTest == null, "a still press asked for frames");
        t.expect("0.900 153 ffffffff", t.after(5000, 0), "still held");
        check(t.overlaySyncs == 2, "views over the canvas saw " + t.overlaySyncs + " changes");
        check(t.overlayFill == WHITE, "a native view over the pressed control painted the resting fill");
        t.overlayFill = 0;
        t.canvas.onSceneUpdated();
        t.expect("0.900 153 ffffffff", t.after(16, 0), "held through an update");
        check(t.overlayFill == WHITE, "an update left a native view with the resting fill");
        check(t.canvas.frameForTest == null, "a still press asked for frames after an update");
        t.touch(ACTION_UP, 50);
        check(t.presses == 1, "the press did not fire");
        t.expect("0.950 204 ffc0c0c0", t.after(60, 0), "halfway out");
        t.expect(RESTING, t.after(60, 0), "returned");
        check(t.overlayFill == GREY, "a native view kept the pressed fill");
        check(t.canvas.frameForTest == null, "a finished press asked for frames");
    }

    private static void lateFrame() {
        var t = all();
        t.touch(ACTION_DOWN, 50);
        t.expect("0.975 230 ffa0a0a0", t.after(30, 0), "the first frame");
        t.expect("0.975 230 ffa0a0a0", t.whileBusy(30, 0), "a frame was drawn behind a late one");
        t.expect("0.925 179 ffdfdfdf", t.after(30, 0), "the next frame catches up");
    }

    private static void quickTap() {
        var t = all();
        t.touch(ACTION_DOWN, 50);
        t.after(20, 0);
        t.touch(ACTION_UP, 50);
        t.expect("0.900 153 ffffffff", t.after(100, 0), "a quick tap reaches the pressed look");
        t.expect(RESTING, t.after(120, 0), "and returns");
    }

    private static void withoutAnimations() {
        ValueAnimator.enabled = false;
        var t = all();
        t.touch(ACTION_DOWN, 50);
        t.expect("0.900 153 ffffffff", t.paint(0), "the pressed look comes at once");
        t.after(120, 0);
        t.touch(ACTION_UP, 50);
        t.expect(RESTING, t.paint(0), "and goes at once");
        ValueAnimator.enabled = true;
    }

    /** Glass and an opaque gradient cover the pressed fill, so a style with nothing else leaves the ripple. */
    private static void coveredFill() throws ReflectiveOperationException {
        for (int flags : new int[]{BACKGROUND, BACKGROUND | SCALE}) {
            for (boolean glass : new boolean[]{true, false}) {
                var t = new PressFeedbackTest(flags, 1f, flags == BACKGROUND ? 1f : 0.9f, WHITE);
                if (glass) t.button.setBackdrop$main(new MaterialBackdrop(10, GREY));
                else t.scene.getGradients$main().applyTail(gradient(2), t.scene, true);
                t.touch(ACTION_DOWN, 50);
                var ripple = ExactCanvasView.class.getDeclaredField("ripple");
                ripple.setAccessible(true);
                boolean plays = ((PressRipple) ripple.get(t.canvas)).getTargetId() == 2;
                check(plays == (flags == BACKGROUND),
                        "the ripple of " + (glass ? "glass" : "a gradient") + " with press style " + flags);
            }
        }
    }

    /** A whole gradient table with one opaque gradient on [id]. */
    private static ByteBuffer gradient(int id) {
        return ByteBuffer.allocate(50).putInt(0x45584752).put((byte) 1).putInt(0).putInt(1).putInt(id)
                .putFloat(0f).putFloat(0f).putFloat(1f).putFloat(0f)
                .put((byte) 2).putFloat(0f).putInt(WHITE).putFloat(1f).putInt(GREY).flip();
    }

    private static void slideOff() {
        var t = all();
        t.touch(ACTION_DOWN, 50);
        t.after(60, 0);
        t.touch(ACTION_MOVE, 90);
        t.expect("0.975 230 ffa0a0a0", t.after(60, 0), "a press that slid off turns back at once");
        t.touch(ACTION_UP, 90);
        t.expect(RESTING, t.after(60, 0), "slid off");
        check(t.presses == 0, "a press that slid off fired");
    }

    private static void insideScroller() {
        var t = all();
        t.port.setKind(KIND_SCROLL);
        t.port.setFlags(FLAG_SCROLLS);
        t.port.setContentHeight(1400);
        t.touch(ACTION_DOWN, 50);
        t.expect(RESTING, t.after(99, 0), "a touch that may scroll waits");
        check(t.canvas.frameForTest == null && t.canvas.delayedForTest != null, "waiting ran frames");
        t.after(1, 0);
        t.expect("0.900 153 ffffffff", t.after(120, 0), "then plays");
        t.touch(ACTION_CANCEL, 50);
        t.after(120, 0);
        t.touch(ACTION_DOWN, 50);
        t.after(20, 0);
        t.touch(ACTION_MOVE, 10);
        t.touch(ACTION_MOVE, 5);
        t.expect(RESTING, t.after(200, 0), "a scroll showed the pressed look");
        check(t.port.getScrollY() > 0, "the list did not scroll");
        t = all();
        t.port.setKind(KIND_SCROLL);
        t.port.setFlags(FLAG_SCROLLS);
        t.port.setContentHeight(1400);
        t.touch(ACTION_DOWN, 50);
        t.after(20, 0);
        t.touch(ACTION_UP, 50);
        t.expect("0.900 153 ffffffff", t.after(120, 0), "a tap sooner than the wait plays at once");
    }

    private static void sceneChanges() {
        for (int change = 0; change < 4; change++) {
            var t = all();
            t.touch(ACTION_DOWN, 50);
            t.after(120, 0);
            if (change == 0) t.button.setFlags(FLAG_PRESSABLE | FLAG_DISABLED);
            if (change == 1) t.button.setGeneration(9);
            if (change == 2) t.scene.readPress$main(t.button, ByteBuffer.wrap(new byte[1]));
            if (change == 3) {
                // A whole scene may give each control the node object that another one had.
                t.button.setId(3);
                t.plain.setId(2);
                t.scene.getNodes().put(3, t.button);
                t.scene.getNodes().put(2, t.plain);
            }
            t.canvas.onSceneUpdated();
            t.expect(RESTING, t.paint(0), "change " + change + " kept the pressed look");
        }
        var gone = all();
        gone.touch(ACTION_DOWN, 50);
        gone.after(60, 0);
        gone.canvas.detachForTest();
        check(gone.canvas.frameForTest == null, "a detached canvas kept its press running");
        gone.expect(RESTING, gone.paint(0), "a detached canvas kept the pressed look");
        // The app may repaint the control while it returns.
        var t = new PressFeedbackTest(OPACITY, 0.5f, 1f, 0);
        t.touch(ACTION_DOWN, 50);
        t.after(120, 0);
        t.button.setOpacity(0.8f);
        t.expect("1.000 102 ff808080", t.paint(0), "a relative opacity follows its resting value");
        t.style(OPACITY | ABSOLUTE, 0.5f, 1f, 0);
        t.expect("1.000 128 ff808080", t.paint(0), "an absolute one replaces it");
    }

    private static void bounds() {
        var t = new PressFeedbackTest(SCALE, 1f, 0.5f, 0);
        t.touch(ACTION_DOWN, 50);
        t.after(120, 0);
        check(CanvasPointerKt.hitTest(t.canvas, 5, 5, 0, false).getPressableId() == 2, "the pressed scale moved the touch target");
        check(t.canvas.gestureTransform$main(2).getScale() == 0.5f, "views over the canvas ignore the pressed scale");
        t.touch(ACTION_UP, 50);
        t.touch(ACTION_DOWN, 250);
        t.expect("0.750 255 ff808080", t.after(60, 0), "the next touch cut the first control's return short");
        t.expect(RESTING, t.paint(200), "a control with no style of its own changed");
    }

    /** The window has no background, so what a shrunk page uncovers would keep its old pixels. */
    private static void pressedPage() {
        var t = new PressFeedbackTest(SCALE, 1f, 0.5f, 0);
        t.scene.setRoots(new int[]{2});
        t.button.setParentId(0);
        t.button.setWidth(400);
        t.button.setHeight(700);
        t.canvas.becomeGround();
        t.expect(RESTING, t.paint(0), "a page that fills the window");
        t.touch(ACTION_DOWN, 50);
        var ground = String.format("1.000 255 %08x", new ExactThemeState().surfaceArgb(false));
        t.expect(ground, t.after(120, 0), "around a page that shrank");
        t.touch(ACTION_UP, 50);
        t.expect(RESTING, t.after(120, 0), "a page that returned");
    }

    /** The canvas records a lifted row once, on a press that is still returning, and replays it until the drop. */
    private static void liftedRow() {
        var t = all();
        t.port.setKind(KIND_SCROLL);
        t.port.setFlags(FLAG_SCROLLS);
        t.touch(ACTION_DOWN, 50);
        t.after(100, 0);
        t.after(120, 0);
        t.touch(ACTION_CANCEL, 50);
        t.expect("0.910 163 fff2f2f2", t.after(12, 0), "a cancelled press returns");
        t.scene.getGestureNodeIds().add(2);
        t.scene.setGesturesVersion(1);
        Native.liftedRow = 2;
        t.canvas.syncGesturesFromScene$main();
        Native.liftedRow = 0;
        var lifted = new java.util.ArrayList<String>();
        t.canvas.onDraw(new Canvas() {
            @Override public void drawRenderNode(android.graphics.RenderNode node) {
                for (var op : node.recorded.ops) lifted.add(op.op + String.format(" %d %08x", op.alpha, op.color));
            }
        });
        check(lifted.equals(java.util.List.of("drawRect 255 ff808080")), "the lifted row kept its press: " + lifted);
    }

    /** Run this against an app that plays a press and links no gestures. */
    static final class Alone {
        public static void main(String[] args) {
            var t = new PressFeedbackTest(OPACITY | SCALE, 0.5f, 0.5f, 0);
            t.port.setWidth(200);
            t.port.setHeight(100);
            t.port.setBgColor(WHITE);
            t.port.setChildren(new int[]{2});
            var field = new SceneNode(4);
            field.setKind(KIND_FIELD);
            field.setParentId(2);
            field.setX(20);
            field.setY(10);
            field.setWidth(80);
            field.setHeight(40);
            t.scene.getNodes().put(4, field);
            t.scene.getEditableIds().add(4);
            var root = new FieldScrollLayout(t.context);
            var host = new ExactFieldHost(t.context, "test", root, t.scene, t.canvas, () -> true, null,
                    (i, r, g, v, s, done) -> {}, (i, r, g, v, s, done) -> {},
                    (i, r, g, focus) -> Unit.INSTANCE, () -> false);
            var edit = new GrowingEditText(t.context);
            root.addView(edit, new android.widget.FrameLayout.LayoutParams(0, 0));
            host.bindings.put(4, host.new FieldBinding(4, edit, null));
            t.expect(RESTING, t.paint(0), "a card that covers its page");
            t.touch(ACTION_DOWN, 50);
            t.expect("1.000 255 ffffffff", t.after(120, 0), "the page behind a card that shrank");
            var at = (android.widget.FrameLayout.LayoutParams) edit.getLayoutParams();
            check(edit.getScaleX() == 0.5f && edit.getAlpha() == 0.5f && at.leftMargin == 60 && at.topMargin == 30,
                    "the editor left its pressed card: " + edit.getScaleX() + " " + edit.getAlpha() + " at "
                            + at.leftMargin + "," + at.topMargin);
            t.touch(ACTION_UP, 50);
            t.expect(RESTING, t.after(120, 0), "released");
            check(edit.getScaleX() == 1f && edit.getAlpha() == 1f, "the editor did not return with its card");
        }
    }

    static void run() throws ReflectiveOperationException {
        heldThenLifted();
        lateFrame();
        quickTap();
        withoutAnimations();
        coveredFill();
        slideOff();
        insideScroller();
        sceneChanges();
        bounds();
        pressedPage();
        liftedRow();
        System.out.println("PressFeedbackTest passed");
    }
}
