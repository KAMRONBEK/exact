package exact.android;

import android.animation.ValueAnimator;
import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.os.SystemClock;
import android.view.MotionEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import kotlin.Unit;
import static android.view.MotionEvent.*;
import static exact.android.SceneKt.*;
import static exact.android.ScrollZoomKt.*;

// Zooms a photo of 400 by 300 in a scroller of 400 by 600, inside a pager of two such pages.
final class ScrollZoomTest {
    private static final int ZOOMS = FLAG_FIELD_BLUR;

    private final SceneState scene = new SceneState();
    private final SceneNode pager = node(1, 0, KIND_SCROLL);
    private final SceneNode port = node(2, 1, KIND_SCROLL);
    private final SceneNode photo = node(3, 2, KIND_IMAGE);
    private final ExactCanvasView canvas;
    private String saved;
    private long now = 1000;

    private ScrollZoomTest() {
        this(300);
    }

    private ScrollZoomTest(float height) {
        var context = new Context();
        context.getResources().getDisplayMetrics().density = 1f;
        size(pager, 400, 600);
        pager.setFlags(FLAG_SCROLLS);
        pager.setContentWidth(800);
        pager.setContentHeight(600);
        pager.setChildren(new int[]{2});
        size(port, 400, 600);
        port.setContentWidth(400);
        port.setContentHeight(Math.max(600, height));
        port.setChildren(new int[]{3});
        size(photo, 400, height);
        scene.setRoots(new int[]{1});
        scene.getScrollableIds().addAll(List.of(1, 2));
        canvas = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> Unit.INSTANCE, (id, y) -> Unit.INSTANCE,
                (revision, id, generation, kind, value) -> {
                    if (kind == 83) saved = value;
                    return Unit.INSTANCE;
                }, () -> Unit.INSTANCE);
        canvas.setSizeForTest(400, 600);
        most(4);
        at(0);
    }

    private SceneNode node(int id, int parent, int kind) {
        var node = new SceneNode(id);
        node.setParentId(parent);
        node.setKind(kind);
        scene.getNodes().put(id, node);
        return node;
    }

    private static void size(SceneNode node, float width, float height) {
        node.setWidth(width);
        node.setHeight(height);
    }

    /** As the wire brings it. */
    private void most(float zoom) {
        port.setFlags(FLAG_SCROLLS | ZOOMS);
        readZoom(scene, port, ByteBuffer.allocate(20).putFloat(zoom).putFloat(1).putFloat(.5f).putFloat(.5f).putFloat(1).flip());
        canvas.onSceneUpdated();
    }

    private static void check(boolean ok, String why) {
        if (!ok) throw new AssertionError(why);
    }

    private void at(int later) {
        now += later;
        SystemClock.setUptimeMillisForTest(now);
    }

    private void send(int action, float x, float y, float... second) {
        var event = MotionEvent.obtain(now, now, action, x, y, 0);
        event.setPointerIdForTest(0);
        if (second.length > 0) event.setSecondForTest(1, second[0], second[1]);
        canvas.onTouchEvent(event);
        event.recycle();
    }

    /** Spreads two fingers about a point, from 100 px apart to this much more. */
    private void pinch(float x, float y, float by) {
        send(ACTION_DOWN, x - 50, y);
        send(ACTION_POINTER_DOWN | 1 << 8, x - 50, y, x + 50, y);
        send(ACTION_MOVE, x - 50 * by, y, x + 50 * by, y);
    }

    private void lift() {
        send(ACTION_POINTER_UP | 1 << 8, 0, 300, 400, 300);
        send(ACTION_UP, 0, 300);
    }

    private void drag(float fromX, float fromY, float x, float y) {
        send(ACTION_DOWN, fromX, fromY);
        send(ACTION_MOVE, fromX + (x - fromX) / 2, fromY + (y - fromY) / 2);
        send(ACTION_MOVE, x, y);
        send(ACTION_UP, x, y);
    }

    private void tap(float x, float y) {
        send(ACTION_DOWN, x, y);
        at(40);
        send(ACTION_UP, x, y);
        at(60);
    }

    private void frame(int later) {
        at(later);
        var frame = canvas.frameForTest;
        canvas.frameForTest = null;
        if (frame != null) frame.run();
    }

    private void shows(String why, float zoom, float x, float y) {
        float scale = port.getZoom$main().getScale();
        check(Math.abs(scale - zoom) < 0.01f && Math.abs(port.getScrollX() - x) < 0.6f && Math.abs(port.getScrollY() - y) < 0.6f,
                why + ": zoom " + scale + " at " + port.getScrollX() + ", " + port.getScrollY());
    }

    /** Where the canvas draws the left top corner of the photo. */
    private void starts(String why, float x, float y) {
        var sample = canvas.restingTransform$main(3);
        float left = photo.getX() + (sample == null ? 0 : sample.getTx() - (sample.getScale() - 1) * photo.getWidth() / 2);
        float top = photo.getY() + (sample == null ? 0 : sample.getTy() - (sample.getScale() - 1) * photo.getHeight() / 2);
        check(Math.abs(left - x) < 0.01f && Math.abs(top - y) < 0.01f, why + ": " + left + ", " + top);
    }

    private static void remount() {
        var tall = new ScrollZoomTest(1000);
        check(tall.canvas.getAccessibilityNodeProvider().performAction(2,
                AccessibilityNodeInfo.ACTION_SCROLL_FORWARD, null), "reader at fit");
        check("1.0,0.5,0.7".equals(tall.saved), "reader centre at fit " + tall.saved);
        try {
            readZoom(tall.scene, tall.port, ByteBuffer.allocate(20).putFloat(4).putFloat(1)
                    .putFloat(.5f).putFloat(.5f).putFloat(2).flip());
            throw new AssertionError("invalid zoom flag accepted");
        } catch (IllegalStateException expected) {
            check(expected.getMessage().contains("zoom"), "invalid zoom flag");
        }
        var test = new ScrollZoomTest(600);
        test.pinch(100, 240, 2);
        check(test.saved == null, "no intermediate positions");
        test.lift();
        test.frame(400);
        test.shows("settled", 2, 100, 240);
        check("2.0,0.375,0.45".equals(test.saved), "saved " + test.saved);
        var fields = test.saved.split(",");
        test.port.setGeneration(test.port.getGeneration() + 1);
        var row = ByteBuffer.allocate(20).putFloat(4);
        for (String field : fields) row.putFloat(Float.parseFloat(field));
        readZoom(test.scene, test.port, row.putFloat(1).flip());
        test.resize(0, 0);
        test.resize(600, 400);
        test.shows("restored after a turn", 2, 150, 160);
        test.most(4);
        test.shows("a later input cannot move the photo", 2, 150, 160);
        test.photo.setImageUrl("next");
        test.canvas.onSceneUpdated();
        test.shows("new photo", 1, 0, 0);
        check("2.0,0.375,0.45".equals(test.saved), "a source change is not a gesture");
    }

    private static void pinches() {
        var test = new ScrollZoomTest();
        test.starts("a smaller photo is in the middle", 0, 150);
        test.pinch(200, 300, 2);
        test.shows("under the fingers", 2, 200, 0);
        test.starts("as high as the port", 0, 0);
        test.send(ACTION_MOVE, 0, 300, 400, 300);
        test.shows("a still pinch", 4, 600, 300);
        test.send(ACTION_MOVE, -200, 300, 600, 300);
        test.shows("the most", 4, 600, 300);
        test.lift();
        test.pinch(200, 300, 0.1f);
        test.shows("the least", 1, 0, 0);
        test.starts("the middle again", 0, 150);
        test.lift();
        check(test.canvas.restingTransform$main(3) != null, "the middle is a transform");
        // A photo that fills the port at zoom 1 has none.
        check(new ScrollZoomTest(600).canvas.restingTransform$main(3) == null, "no transform at 1");
    }

    private static void aLongPageKeepsItsPlace() {
        var test = new ScrollZoomTest(1000);
        test.starts("the layout", 0, 0);
        check(test.port.getMaxScrollY() == 400, "the extent of the layout");
        test.pinch(200, 300, 2);
        test.shows("a page", 2, 200, 300);
        check(test.port.getMaxScrollY() == 1400 && test.port.getMaxScrollX() == 400, "the extent grows");
    }

    private static void pansToItsEdgeBeforeThePager() {
        var test = new ScrollZoomTest();
        test.drag(300, 300, 100, 300);
        check(test.pager.getScrollX() > 0 && test.port.getScrollX() == 0, "the pager moves at zoom 1");

        test = new ScrollZoomTest();
        test.pinch(200, 300, 2);
        test.lift();
        test.drag(300, 300, 200, 300);
        check(test.pager.getScrollX() == 0 && test.port.getScrollX() > 250, "the photo moves: " + test.port.getScrollX());
        test.drag(390, 300, 0, 300);
        test.shows("the edge", 2, 400, 0);
        check(test.pager.getScrollX() == 0, "the pager waits for the next drag");
        test.drag(300, 300, 100, 300);
        test.shows("still the edge", 2, 400, 0);
        check(test.pager.getScrollX() > 0, "the pager moves from the edge");

        // The remaining finger pans after a pinch.
        test = new ScrollZoomTest();
        test.pinch(200, 300, 2);
        test.send(ACTION_POINTER_UP | 1 << 8, 100, 300, 300, 300);
        test.send(ACTION_MOVE, 150, 300);
        test.shows("the finger that stays", 2, 150, 0);
        test.send(ACTION_CANCEL, 150, 300);
    }

    private static void doubleTaps() {
        var test = new ScrollZoomTest();
        test.tap(100, 300);
        test.shows("one tap", 1, 0, 0);
        test.tap(100, 300);
        test.frame(0);
        test.frame(100);
        float half = test.port.getZoom$main().getScale();
        check(half > 1 && half < 2, "it glides: " + half);
        test.frame(300);
        test.shows("the point stays", 2, 100, 0);
        check(test.canvas.frameForTest == null, "the end");
        test.at(1000);
        test.tap(100, 300);
        test.tap(100, 300);
        test.frame(400);
        test.shows("back", 1, 0, 0);

        test.at(1000);
        test.tap(100, 300);
        test.at(400);
        test.tap(100, 300);
        check(test.canvas.frameForTest == null, "two slow taps");
        test.at(1000);
        test.most(1.5f);
        ValueAnimator.enabled = false;
        test.tap(100, 300);
        test.tap(100, 300);
        ValueAnimator.enabled = true;
        test.shows("at once, no further than the most", 1.5f, 50, 0);

        var plain = new ScrollZoomTest();
        plain.port.setMotion$main(new CanvasMotion(0, 0, 32, 0, 0, 1, null, null, null, 0, 0, 0, null, 0, 1, null));
        plain.tap(100, 300);
        plain.tap(100, 300);
        check(plain.canvas.frameForTest == null, "manipulation has no double tap");
        plain.at(1000);
        plain.pinch(200, 300, 2);
        plain.shows("manipulation keeps the pinch", 2, 200, 0);
    }

    private void touchAction(SceneNode node, int policy) {
        node.setMotion$main(new CanvasMotion(0, 0, policy, 0, 0, 1, null, null, null, 0, 0, 0, null, 0, 1, null));
    }

    private static void pinchZoomKeepsOnlyThePinch() {
        for (boolean onPhoto : new boolean[]{true, false}) {
            var test = new ScrollZoomTest();
            test.touchAction(onPhoto ? test.photo : test.port, 33);
            test.drag(300, 300, 100, 300);
            check(test.pager.getScrollX() == 0, "one finger moves no scroller, on the photo: " + onPhoto);
            test.pinch(200, 300, 2);
            test.shows("pinch-zoom on the photo: " + onPhoto, 2, 200, 0);
            test.lift();
            float x = test.port.getScrollX();
            test.drag(300, 300, 250, 300);
            check(test.port.getScrollX() > x && test.pager.getScrollX() == 0, "one finger moves the enlarged photo");
        }
        var none = new ScrollZoomTest();
        none.touchAction(none.photo, 1);
        none.pinch(200, 300, 2);
        none.shows("none closes the pinch", 1, 0, 0);
    }

    private static void startsAgain() {
        var test = new ScrollZoomTest();
        test.pinch(200, 300, 2);
        test.lift();
        test.canvas.onSceneUpdated();
        test.shows("another scene", 2, 200, 0);
        test.most(1.5f);
        test.shows("a lower limit", 1.5f, 200, 0);
        test.photo.setImageUrl("other.jpg");
        test.canvas.onSceneUpdated();
        test.shows("another photo", 1, 0, 0);
        test.pinch(200, 300, 1.2f);
        test.lift();
        test.port.setFlags(FLAG_SCROLLS);
        readZoom(test.scene, test.port, ByteBuffer.allocate(0));
        test.canvas.onSceneUpdated();
        check(test.port.getMaxScrollX() == 0, "no zoom left");
        check(test.canvas.restingTransform$main(3) == null, "no transform left");
    }

    private static List<String> actions(ScrollZoomTest test, SceneNode node) {
        var info = AccessibilityNodeInfo.obtain();
        offerZoom(test.scene, info, node);
        var names = new ArrayList<String>();
        for (var action : info.getActionList()) names.add(String.valueOf(action.getLabel()));
        return names;
    }

    private static void readersZoom() {
        ValueAnimator.enabled = false;
        var test = new ScrollZoomTest();
        for (var node : List.of(test.port, test.photo)) check(actions(test, node).equals(List.of("Zoom in")), "at 1");
        check(actions(test, test.pager).isEmpty(), "the pager does not zoom");
        check(zoomByAction(test.scene, test.canvas, test.photo, 0x02060000), "in");
        test.shows("about the middle", 2, 200, 0);
        check(actions(test, test.port).equals(List.of("Zoom in", "Zoom out")), "at 2");
        check(zoomByAction(test.scene, test.canvas, test.port, 0x02060000), "in again");
        check(actions(test, test.port).equals(List.of("Zoom out")), "at 4");
        check(!zoomByAction(test.scene, test.canvas, test.port, 0x02060000), "no further");
        ValueAnimator.enabled = true;
    }

    /** The sizes that the canvas asks for, in order, when only `ready` has a bitmap. */
    private static List<String> asks(ScrollZoomTest test, String ready) {
        var sizes = new ArrayList<String>();
        pictureFor(test.scene, test.photo, 400, 300, (w, h) -> {
            sizes.add(w + "x" + h);
            return ready.equals(w + "x" + h) ? Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888) : null;
        });
        return sizes;
    }

    private static void sharpens() {
        var test = new ScrollZoomTest();
        check(asks(test, "").equals(List.of("400x300")), "one bitmap at 1");
        test.pinch(200, 300, 1.5f);
        check(asks(test, "").equals(List.of("800x600", "400x300")), "the first bitmap until the sharp one is ready");
        check(asks(test, "800x600").equals(List.of("800x600")), "the sharp one");
        test.lift();
        test.pinch(200, 300, 0.8f);
        check(asks(test, "800x600").equals(List.of("800x600")), "the same one while the photo is zoomed");
        test.lift();
        test.pinch(200, 300, 0.1f);
        check(asks(test, "").equals(List.of("400x300")), "one bitmap again");
        test.lift();
        check(detailOf(test.scene, test.photo, 1080, 1080) == 1, "none at 1");
        test.pinch(200, 300, 4);
        check(detailOf(test.scene, test.photo, 1024, 100) == 2, "no side above 2048");
        float large = detailOf(test.scene, test.photo, 1500, 1500);
        check(large < 1.4f, "within the cache: " + large);
    }

    private void resize(int width, int height) {
        size(port, width, height);
        size(photo, width, height);
        port.setContentWidth(width);
        port.setContentHeight(height);
        canvas.onSceneUpdated();
    }

    private static void turns() {
        for (int x : new int[]{200, 120}) {
            var test = new ScrollZoomTest(600);
            test.photo.setImageUrl("square");
            test.photo.setObjectFit(SceneMetadataKt.FIT_CONTAIN);
            test.canvas.onSceneUpdated();
            test.canvas.draw(new android.graphics.Canvas());
            int y = x == 200 ? 300 : 240;
            test.tap(x, y);
            test.tap(x, y);
            test.frame(400);
            test.shows("portrait", 2, x, y);
            // The square stays 400 wide. Its margins move from top and bottom to left and right.
            check(detailOf(test.scene, test.photo, 1500, 500) == 1,
                    "the square at 2x already fits the ordinary landscape decode");
            var previous = Bitmap.createBitmap(400, 400, Bitmap.Config.ARGB_8888);
            pictureFor(test.scene, test.photo, 400, 600, (w, h) -> previous);
            test.resize(600, 400);
            check(pictureFor(test.scene, test.photo, 600, 400, (w, h) -> null) == previous,
                    "keep showing the photo while the new size decodes");
            test.shows("landscape", 2, x + 100, y - 100);
            test.resize(400, 600);
            test.shows("back in portrait", 2, x, y);
            test.photo.setImageUrl("another");
            test.canvas.onSceneUpdated();
            check(pictureFor(test.scene, test.photo, 400, 600, (w, h) -> null) == null,
                    "the replacement never shows the previous photo");
        }
        var wheel = new ScrollZoomTest(600);
        wheel.pinch(200, 300, 2);
        wheel.lift();
        var step = MotionEvent.obtain(1, wheel.now, ACTION_SCROLL, 100, 300, 0);
        step.wheelForTest = -60;
        check(CanvasScrollKt.scrollByWheel(wheel.canvas, step, false), "wheel pans the zoomed photo");
        wheel.shows("after the wheel", 2, 200, 360);
        wheel.canvas.getWheelEnd$main().run();
        String wheelSaved = wheel.saved;
        wheel.resize(600, 400);
        wheel.shows("turn after the wheel", 2, 300, 240);

        var reader = new ScrollZoomTest(600);
        reader.pinch(200, 300, 2);
        reader.lift();
        check(reader.canvas.getAccessibilityNodeProvider().performAction(2,
                AccessibilityNodeInfo.ACTION_SCROLL_FORWARD, null), "reader scrolls forward");
        reader.shows("after the reader scrolls", 2, 200, 600);
        check("2.0,0.5,0.55".equals(wheelSaved) && "2.0,0.5,0.75".equals(reader.saved),
                "wheel and reader centres: " + wheelSaved + " and " + reader.saved);
        reader.resize(600, 400);
        reader.shows("turn after the reader scrolls", 2, 300, 400);

        var limited = new ScrollZoomTest(600);
        limited.pinch(160, 300, 4);
        limited.lift();
        limited.shows("before the limit", 4, 480, 900);
        size(limited.photo, 800, 600);
        limited.port.setContentWidth(800);
        limited.most(2);
        limited.shows("the child doubles as the zoom halves", 2, 480, 300);

        var content = new ScrollZoomTest(600);
        content.tap(100, 300);
        content.tap(100, 300);
        content.frame(400);
        size(content.photo, 800, 600);
        content.port.setContentWidth(800);
        content.canvas.onSceneUpdated();
        content.shows("child alone doubles in width", 2, 400, 300);
        size(content.photo, 180, 600);
        content.port.setContentWidth(400);
        content.canvas.onSceneUpdated();
        content.shows("the new edge limits the pan", 2, 0, 300);

        var plain = new ScrollZoomTest(600);
        plain.resize(600, 400);
        plain.shows("at rest", 1, 0, 0);
        plain.resize(400, 600);
        plain.shows("at rest again", 1, 0, 0);
    }

    static void run() {
        turns();
        remount();
        pinches();
        aLongPageKeepsItsPlace();
        pansToItsEdgeBeforeThePager();
        doubleTaps();
        pinchZoomKeepsOnlyThePinch();
        startsAgain();
        readersZoom();
        sharpens();
        System.out.println("ScrollZoomTest passed");
    }
}
