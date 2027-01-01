package exact.android;

import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Canvas;
import android.graphics.RenderNode;
import android.view.MotionEvent;
import android.view.VelocityTracker;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.List;
import kotlin.Unit;
import static exact.android.SceneMetadataKt.*;

/** A group is drawn at the same device pixels directly and from its recording. */
public final class PixelGridTest {
    private static final int PAGE = 1, OUTER = 2, GROUP = 3, IMAGE = 4, LABEL = 5, SYMBOL = 6, CLIP = 7, CHILD = 8;
    private static final float SIDE = 24.25f;

    record Mark(String op, float l, float t, float r, float b) {}

    private static float round(float v) { return (float) Math.floor(v + 0.5f); }

    static final class Place implements Cloneable {
        float x, y, scale = 1;
        Place copy() { try { return (Place) clone(); } catch (CloneNotSupportedException e) { throw new AssertionError(e); } }
    }

    /** What reaches the screen, in device pixels. */
    static void flatten(Canvas canvas, Place at, List<Mark> to) {
        var saved = new ArrayList<Place>();
        var nodes = new ArrayList<>(canvas.drawn.entrySet());
        for (int i = 0; i <= canvas.ops.size(); i++) {
            while (!nodes.isEmpty() && nodes.get(0).getValue() == i) {
                RenderNode node = nodes.remove(0).getKey();
                var inner = at.copy();
                inner.x += node.x * at.scale;
                inner.y += node.y * at.scale;
                flatten(node.recorded, inner, to);
            }
            if (i == canvas.ops.size()) return;
            var o = canvas.ops.get(i);
            switch (o.op) {
                case "save", "saveLayer", "saveLayerAlpha" -> saved.add(at.copy());
                case "restore" -> {
                    at = saved.get(o.alpha - 1);
                    while (saved.size() >= o.alpha) saved.remove(saved.size() - 1);
                }
                case "translate" -> { at.x += o.l * at.scale; at.y += o.t * at.scale; }
                case "scale" -> at.scale *= o.l;
                default -> to.add(new Mark(o.op, at.x + o.l * at.scale, at.y + o.t * at.scale, at.x + o.r * at.scale, at.y + o.b * at.scale));
            }
        }
    }

    static final class Page {
        final SceneState scene = new SceneState();
        final ExactCanvasView view;
        final float density;

        Page(float density, float fraction) {
            this.density = density;
            var context = new Context();
            context.getResources().getDisplayMetrics().density = density;
            view = new ExactCanvasView(context, scene, new TextMeasurer(density, null, null), new ImageStore(),
                new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> Unit.INSTANCE, (id, y) -> Unit.INSTANCE,
                (revision, id, generation, kind, value) -> Unit.INSTANCE, () -> Unit.INSTANCE);
            view.setSizeForTest(2000, 2000);
            float past = fraction / density;
            // The list is drawn anew in each frame, and the two groups in it have recordings of their own.
            node(PAGE, 0, 0, 0, 700, 700, OUTER).setFlags(SceneKt.FLAG_SCROLLS);
            node(OUTER, PAGE, 16 / density + past, 16 / density + past, 400, 400, GROUP, 9, 10, 11);
            for (int spare = 9; spare < 12; spare++) node(spare, OUTER, 0, 0, 1, 1);
            node(GROUP, OUTER, 8 / density + past, 8 / density + past, 300, 200, IMAGE, LABEL, SYMBOL, CLIP);
            var image = node(IMAGE, GROUP, 4.25f, 6.5f, SIDE, SIDE);
            image.setKind(SceneKt.KIND_IMAGE);
            image.setImageUrl("https://example.com/logo.png");
            var label = node(LABEL, GROUP, 32.75f, 6.5f, 100, 20);
            label.setKind(SceneKt.KIND_TEXT);
            label.setText("Label");
            label.setFontSize(16);
            label.setLineHeight(20);
            var symbol = node(SYMBOL, GROUP, 140.25f, 6.5f, SIDE, SIDE);
            symbol.setKind(SceneKt.KIND_IMAGE);
            symbol.setImageUrl("exact-vec:0,0,24,24,1:M0,0;L24,0;L24,24;Z");
            symbol.setTextFlags(16);
            symbol.setTextColor(0xff000000);
            var clip = node(CLIP, GROUP, 10.25f, 50.5f, 60.25f, 40.25f, CHILD);
            clip.setClipEnabled(true);
            clip.setClipW(60.25f);
            clip.setClipH(40.25f);
            node(CHILD, CLIP, 0, 0, 60.25f, 40.25f).setBgColor(0xff00ff00);
            scene.setRoots(new int[]{PAGE});
        }

        SceneNode node(int id, int parent, float x, float y, float w, float h, int... children) {
            var node = new SceneNode(id);
            node.setParentId(parent);
            node.setX(x);
            node.setY(y);
            node.setWidth(w);
            node.setHeight(h);
            node.setChildren(children);
            scene.getNodes().put(id, node);
            return node;
        }

        /** Moves [id] by `transform: translate()`, in layout units and in percent of its own size. */
        void translate(int id, float x, float y, float percentX) {
            var tail = ByteBuffer.allocate(37).order(ByteOrder.LITTLE_ENDIAN);
            tail.putInt(0x45585446).put((byte) 0).putInt(0).putInt(1);
            tail.putInt(id).putFloat(x).putFloat(y).putFloat(percentX).putFloat(0).putFloat(0).flip();
            scene.getTransforms$main().applyTail(tail, scene);
        }

        List<Mark> draw(boolean cached) {
            var screen = new Canvas() {
                @Override public boolean isHardwareAccelerated() { return cached; }
            };
            view.draw(screen);
            if (cached == screen.drawn.isEmpty()) throw new AssertionError("the page drew " + screen.drawn.size() + " recordings");
            var marks = new ArrayList<Mark>();
            flatten(screen, new Place(), marks);
            return marks;
        }
    }

    private static Mark only(List<Mark> marks, String op) {
        // The list clips before anything in it.
        var found = marks.stream().filter(m -> m.op.equals(op)).toList();
        if (found.size() != (op.equals("clipRect") ? 2 : 1)) throw new AssertionError("the page drew " + marks);
        return found.get(found.size() - 1);
    }

    static void near(float expected, float actual, String label) {
        if (Math.abs(expected - actual) > 0.01f) throw new AssertionError(label + ": expected " + expected + ", got " + actual);
    }

    static void same(List<Mark> expected, List<Mark> actual, String label) {
        if (expected.size() != actual.size()) throw new AssertionError(label + ": " + expected + " became " + actual);
        for (int i = 0; i < expected.size(); i++) {
            Mark a = expected.get(i), b = actual.get(i);
            if (!a.op.equals(b.op)) throw new AssertionError(label + ": " + a + " became " + b);
            near(a.l, b.l, label + ", left of " + a.op);
            near(a.t, b.t, label + ", top of " + a.op);
            near(a.r, b.r, label + ", right of " + a.op);
            near(a.b, b.b, label + ", bottom of " + a.op);
        }
    }

    /** The pixels of a translated group follow from where it is shown, and its recording from the same place. */
    private static void followsTranslation(float density) {
        var page = new Page(density, 0);
        page.scene.getNodes().get(GROUP).setWidth(301);
        for (float shift : new float[]{0.25f, 0.4f, -0.5f, 0.75f}) {
            String at = "translated by " + shift + " of a pixel at " + density;
            page.translate(GROUP, 160 + shift / density, shift / density, -50);
            var recorded = page.draw(true);
            same(page.draw(false), recorded, at);
            float left = 24 + shift + 9.5f * density, top = 24 + shift;
            var image = only(recorded, "drawBitmap");
            near(round(left + 4.25f * density), image.l, "the left of the image, " + at);
            near(round(top + 6.5f * density), image.t, "the top of the image, " + at);
            near(round(left + (4.25f + SIDE) * density), image.r, "the right of the image, " + at);
            near(left + 32.75f * density, only(recorded, "drawText").l, "the label, " + at);
            var clip = only(recorded, "clipRect");
            near(round(left + 70.5f * density), clip.r, "the right of the clip, " + at);
        }
    }

    /** A box that has lost its last child cuts at the same pixels as before, inside its borders. */
    private static void keepsClipOfEmptied(float density) {
        var page = new Page(density, 0);
        var paint = page.view.getPrimitives$main();
        paint.getGrid().whole = true;
        for (float past : new float[]{-0.4f, 0, 0.25f, 0.45f}) {
            paint.getGrid().x = paint.getGrid().y = past;
            var box = page.node(20, OUTER, 0, 0, 30.3f, 20.3f);
            box.setBorderLeft(1.3f);
            box.setBorderTop(1.3f);
            box.setBorderRight(1.3f);
            box.setBorderBottom(1.3f);
            box.setClipX(1.3f);
            box.setClipY(1.3f);
            box.setClipW(27.7f);
            box.setClipH(17.7f);
            float w = CanvasPrimitivesKt.pixelsAcross(past, 30.3f * density), h = CanvasPrimitivesKt.pixelsAcross(past, 20.3f * density);
            var cut = new ArrayList<Mark>();
            for (boolean full : new boolean[]{true, false}) {
                box.setClipEnabled(full);
                var canvas = new Canvas();
                paint.clipChildren(canvas, box, w, h, false);
                flatten(canvas, new Place(), cut);
            }
            same(cut.subList(0, 1), cut.subList(1, 2), "an emptied box " + past + " past a pixel at " + density);
        }
    }

    /** A gesture that holds the box at another height moves the clip of the emptied box with it. */
    private static void keepsHeldHeightOfEmptied(float density) {
        var page = new Page(density, 0);
        var paint = page.view.getPrimitives$main();
        paint.getGrid().whole = true;
        var box = page.node(20, OUTER, 0, 0, 40, 100);
        box.setBorderBottom(4);
        for (float held : new float[]{60, 140}) {
            var canvas = new Canvas();
            paint.clipChildren(canvas, box, 40 * density, held * density, false);
            near(round((held - 4) * density), canvas.ops.get(0).b, "the clip of an emptied box held at " + held + ", at " + density);
        }
    }

    private static void sharesOnlyPaintedImages() {
        var page = new Page(1, 0);
        var card = page.node(GROUP, OUTER, 0, 0, 30, 20, IMAGE, CHILD);
        card.setClipEnabled(true);
        card.setClipW(30);
        card.setClipH(20);
        page.node(CHILD, GROUP, 5, 5, 10, 10).setBgColor(0xff00ff00);
        var photo = page.node(IMAGE, GROUP, 0, 0, 30, 20);
        photo.setKind(SceneKt.KIND_FIELD);
        photo.setOpacity(0);
        SharePicturesKt.sharePicture(page.view, card, 600);
        photo.setKind(SceneKt.KIND_IMAGE);
        var refused = new ArrayList<String>();
        for (String state : List.of("empty", "transparent", "covered", "clipped", "loading")) {
            photo.setImageUrl(state.equals("empty") ? "" : "loading");
            photo.setOpacity(state.equals("transparent") ? 0 : 1);
            photo.setFlags(state.equals("covered") ? SceneKt.FLAG_COVERED : 0);
            photo.setX(state.equals("clipped") ? 50 : 0);
            try {
                var picture = SharePicturesKt.sharePicture(page.view, card, 600);
                if (picture.getPixel(6, 6) != 0xff00ff00)
                    throw new AssertionError("lost the visible child");
            } catch (IllegalStateException error) {
                refused.add(state);
            }
        }
        if (!refused.equals(List.of("loading"))) throw new AssertionError("refused " + refused);
    }

    private static void sharesInsideASheet() {
        var page = new Page(2, 0);
        page.view.setRenderRootOverride(OUTER);
        page.view.setSizeForTest(240, 120);
        var sheet = page.node(OUTER, PAGE, 25, 450, 120, 100, GROUP);
        sheet.setFlags(SceneKt.FLAG_DIALOG_ROOT);
        page.translate(OUTER, 5, 10, 0);
        var card = page.node(GROUP, OUTER, 10, 12, 30, 20);
        card.setBgColor(0xff00ff00);
        var picture = SharePicturesKt.sharePicture(page.view, card, 2400);
        if (picture.getPixel(0, 0) != 0xff00ff00) throw new AssertionError("lost the card on the sheet");
        card.setY(61);
        try {
            SharePicturesKt.sharePicture(page.view, card, 2400);
            throw new AssertionError("shared below the sheet's viewport");
        } catch (IllegalStateException expected) {
            // The sheet's content extends beyond its visible surface.
        }
    }

    private static void sharesPastHiddenOverlays() {
        var page = new Page(1, 0);
        var card = page.node(GROUP, OUTER, 0, 0, 60, 40, CLIP);
        card.setBgColor(0xff00ff00);
        var box = page.node(CLIP, GROUP, 0, 0, 20, 20, CHILD);
        box.setFlags(SceneKt.FLAG_SCROLLS);
        var overlay = page.node(CHILD, CLIP, 0, 0, 10, 10);
        var timing = new CanvasTiming(0, 1, 0.2f, 0, 0, 0, 0);
        box.setMotion$main(new CanvasMotion(0, 0, 0, 0, 0, 1, null, timing, null, 0, 0, 0, null, 0, 1, null));
        page.scene.getMotionIds$main().add(CLIP);
        rebuildGestureAncestors(page.scene);
        page.scene.setGesturesVersion(1);
        page.view.syncGesturesFromScene$main();
        var sample = page.view.gestureTransform$main(CLIP);
        for (int kind : new int[]{SceneKt.KIND_FIELD, SceneKt.KIND_VIDEO, SceneKt.KIND_FRAME, SceneKt.KIND_NATIVE_VIEW}) {
            overlay.setKind(kind);
            var refused = new ArrayList<String>();
            for (var state : List.of("clipped", "faded", "gesture", "visible")) {
                overlay.setY(state.equals("clipped") ? 26 : 0);
                sample.setOpacityOverride(state.equals("faded") ? 0 : 1);
                sample.setOpacity(state.equals("gesture") ? 0 : 1);
                try {
                    var picture = SharePicturesKt.sharePicture(page.view, card, 2400);
                    if (picture.getPixel(35, 5) != 0xff00ff00) throw new AssertionError("lost the card");
                } catch (IllegalStateException expected) {
                    refused.add(state);
                }
            }
            if (!refused.equals(List.of("visible"))) throw new AssertionError("kind " + kind + " refused " + refused);
        }
    }

    /** A geometry-only change pins the mounted group without changing its layout. */
    private static void sticky(Page page, boolean pinned) {
        var scene = page.scene;
        var group = scene.getNodes().get(GROUP);
        var outer = scene.getNodes().get(OUTER);
        outer.setRenderDirty(false);
        int version = scene.getTransforms$main().getVersion$main();
        int layout = scene.getNativeViewLayoutSeq();
        var delta = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN);
        delta.putLong(scene.getRevision() + 1).putInt(scene.getGeneration()).put((byte) 0);
        delta.putInt(1).putInt(PAGE).putInt(0).putInt(0).putInt(1);
        delta.putInt(GROUP).put((byte) SceneKt.MASK_GEOM).putInt(group.getGeneration());
        delta.put((byte) group.getKind()).put((byte) 0).putInt(group.getFlags()).putInt(OUTER);
        delta.putFloat(group.getX()).putFloat(group.getY()).putFloat(group.getWidth()).putFloat(group.getHeight());
        delta.put((byte) (pinned ? 128 : 0));
        for (int i = 0; i < 4; i++) delta.putInt(0);
        scene.applyDelta(java.util.Arrays.copyOf(delta.array(), delta.position()));
        if (!outer.getRenderDirty() || !scene.getAxTopologyChanged() || scene.getNativeViewLayoutSeq() == layout
                || scene.getTransforms$main().getVersion$main() == version) {
            throw new AssertionError("stale parent or accessibility bounds after sticky=" + pinned);
        }
    }

    private static void pinnedGroup(float density) throws ReflectiveOperationException {
        var page = new Page(density, 0);
        var scene = page.scene;
        var port = scene.getNodes().get(PAGE);
        port.setContentHeight(3000);
        port.setScrollY(100);
        var group = scene.getNodes().get(GROUP);
        group.setFlags(SceneKt.FLAG_PRESSABLE);
        group.setLabel("Header");
        scene.enableAccessibilityTracking();
        scene.setTrackNativeViews(true);
        sticky(page, true);
        var bounds = new android.graphics.Rect();
        page.view.getAccessibilityNodeProvider().createAccessibilityNodeInfo(GROUP).getBoundsInScreen(bounds);
        near(0, bounds.top, "the pinned accessibility frame");
        var uniform = scene.getUniform$main();
        var moves = uniform.moves$main(page.view, false);
        if (moves.length != 5 || moves[0] != GROUP) throw new AssertionError("missing uniform header");
        near(round(port.getScrollY() * density) - 24, moves[2], "uniform displacement");
        var held = page.draw(false);
        near(round(6.5f * density), only(held, "drawBitmap").t, "the pinned picture");
        for (float offset : new float[]{100.25f, 100.49f, 100.51f, 100.75f}) {
            port.setScrollY(offset / density);
            same(held, page.draw(false), "steady across a fractional scroll");
        }
        var draws = UniformPage.class.getDeclaredField("draws");
        draws.setAccessible(true);
        for (int step = 1; step <= 8; step++) {
            CanvasTouchMathKt.moveScroll(port, 0, (100.75f + step * 0.375f) / density);
            same(held, page.draw(true), "steady during a drag after placement");
            // Uniform places the parent at a whole pixel before the canvas draws the moving group.
            draws.setBoolean(uniform, true);
            float dy = scene.getTransforms$main().dy(group, density, page.view) * density;
            draws.setBoolean(uniform, false);
            near(uniform.moves$main(page.view, false)[2], dy, "uniform and its canvas agree during a drag");
        }
        sticky(page, false);
        near(0, scene.getTransforms$main().dy(group), "unpin the mounted box");
        sticky(page, true);
        group.setGestureSpec("drag()");
        scene.getGestureNodeIds().add(GROUP);
        page.view.syncGesturesFromScene$main();
        same(held, page.draw(false), "sampling a resting gesture preserves the pin");
    }

    private static Page photo(float density, float height) {
        var page = new Page(density, 0);
        var nodes = page.scene.getNodes();
        nodes.get(PAGE).setContentHeight(34000);
        nodes.get(GROUP).setY(0);
        nodes.get(IMAGE).setY(0);
        nodes.get(IMAGE).setHeight(height);
        return page;
    }

    private static void sameBox(boolean cached, float row, float scroll, float height, float shift, float origin) {
        var page = photo(2.625f, height);
        var port = page.scene.getNodes().get(PAGE);
        var outer = page.scene.getNodes().get(OUTER);
        port.setY(origin);
        outer.setY(row);
        port.setScrollY(scroll);
        var before = only(page.draw(cached), "drawBitmap");
        outer.setY(row + shift);
        port.setScrollY(scroll + shift);
        var after = only(page.draw(cached), "drawBitmap");
        same(List.of(before), List.of(after), "row " + row + ", cached " + cached);
        near(round((origin + (row - scroll)) * page.density), before.t, "visible top");
        near(round((origin + (row - scroll) + height) * page.density), before.b, "visible bottom");
    }

    private static void movesRecording(float density) {
        var page = photo(density, 174.984375f);
        var port = page.scene.getNodes().get(PAGE);
        var outer = page.scene.getNodes().get(OUTER);
        outer.setY(100);
        var initial = page.draw(true);
        float top = only(initial, "drawBitmap").t;
        var recording = outer.getRenderNode().recorded.ops;
        recording.add(new Canvas.DrawOp("kept", 0, 0, 0, 0, 0, 0, false, false));
        for (int i = 1; i <= 60; i++) {
            float y = i * 0.375f;
            CanvasTouchMathKt.moveScroll(port, 0, y);
            var mark = only(page.draw(true), "drawBitmap");
            near(top - round(y * density), mark.t, "drag at " + y);
            if (!recording.get(recording.size() - 1).op.equals("kept"))
                throw new AssertionError("recorded again at " + y);
        }
        var held = only(page.draw(true), "drawBitmap");
        outer.setY(101);
        port.setScrollY(port.getScrollY() + 1);
        same(List.of(held), List.of(only(page.draw(true), "drawBitmap")), "prepend after drag");
        outer.setY(100);
        port.setScrollY(0);
        same(initial, page.draw(false), "jump to zero");
    }

    private static void scrollOrigin(boolean clamp) {
        var page = photo(2.625f, 174.984375f);
        var port = page.scene.getNodes().get(PAGE);
        page.scene.getNodes().get(OUTER).setY(100);
        port.setScrollY(5);
        var expected = page.draw(false);
        CanvasTouchMathKt.moveScroll(port, 0, 5.25f);
        if (clamp) port.setContentHeight(port.getHeight() + 5);
        var request = clamp ? null : new ScrollRequest(0, null, 5f, 1, false, null);
        applyScrollBounds(port, null, request, false, () -> Unit.INSTANCE);
        same(expected, page.draw(true), clamp ? "clamp" : "authored jump");
        if (clamp) return;
        CanvasTouchMathKt.moveScroll(port, 0, 5.25f);
        port.reset(PAGE);
        port.setFlags(SceneKt.FLAG_SCROLLS);
        port.setWidth(700);
        port.setHeight(700);
        port.setContentHeight(34000);
        port.setChildren(new int[]{OUTER});
        port.setScrollY(5);
        same(expected, page.draw(true), "new mount");
    }

    private static void touch(Page page, int action, float y) {
        var event = MotionEvent.obtain(1, 20 + action, action, 80, y, 0);
        event.setPointerIdForTest(7);
        if (!page.view.onTouchEvent(event)) throw new AssertionError("unhandled drag");
        event.recycle();
    }

    private static void flingRecording() {
        var page = photo(2.625f, 174.984375f);
        var port = page.scene.getNodes().get(PAGE);
        var row = page.scene.getNodes().get(OUTER);
        row.setY(110);
        port.setFlags(0);
        var token = port.inputIdentity$main();
        port.setFlags(SceneKt.FLAG_SCROLLS);
        port.setKind(SceneKt.KIND_SCROLL);
        port.setScrollY(5);
        page.view.syncGesturesFromScene$main();
        var initial = only(page.draw(true), "drawBitmap");
        var recording = row.getRenderNode().recorded.ops;
        recording.add(new Canvas.DrawOp("kept", 0, 0, 0, 0, 0, 0, false, false));
        VelocityTracker.yForTest.put(7, -400f);
        touch(page, MotionEvent.ACTION_DOWN, 316);
        touch(page, MotionEvent.ACTION_MOVE, 259.75f);
        var dragged = only(page.draw(true), "drawBitmap");
        touch(page, MotionEvent.ACTION_UP, 259.75f);
        VelocityTracker.yForTest.remove(7);
        same(List.of(dragged), List.of(only(page.draw(true), "drawBitmap")), "release");
        page.view.frameForTest.run();
        var flung = only(page.draw(true), "drawBitmap");
        if (dragged.t >= initial.t || flung.t >= dragged.t) throw new AssertionError("drag or fling stalled");
        if (token != port.inputIdentity$main() || !recording.get(recording.size() - 1).op.equals("kept"))
            throw new AssertionError("lost mount or recording during fling");
        row.setY(110.125f);
        port.setScrollY(port.getScrollY() + 0.125f);
        same(List.of(flung), List.of(only(page.draw(true), "drawBitmap")), "fractional prepend");
    }

    private static void nestedScroll(boolean cached) {
        var page = photo(2.625f, 174.984375f);
        var nodes = page.scene.getNodes();
        var inner = nodes.get(OUTER);
        inner.setFlags(SceneKt.FLAG_SCROLLS);
        inner.setContentWidth(1000);
        nodes.get(PAGE).setScrollY(5);
        inner.setY(10);
        nodes.get(GROUP).setX(10);
        nodes.get(IMAGE).setX(0);
        nodes.get(IMAGE).setWidth(174.984375f);
        inner.setScrollX(5);
        var before = only(page.draw(cached), "drawBitmap");
        inner.setScrollX(6);
        nodes.get(GROUP).setX(11);
        inner.setY(11);
        nodes.get(PAGE).setScrollY(6);
        same(List.of(before), List.of(only(page.draw(cached), "drawBitmap")), "nested scrollers");
        inner.setContentHeight(500);
        inner.setScrollY(2.5f);
        nodes.get(GROUP).setY(2.5f);
        same(List.of(before), List.of(only(page.draw(cached), "drawBitmap")), "two vertical scrollers");
    }

    private static void heldPlacement() {
        var page = photo(2.625f, 174.984375f);
        var nodes = page.scene.getNodes();
        var port = nodes.get(PAGE);
        port.setScrollY(5);
        nodes.get(OUTER).setY(10);
        var placement = page.scene.getPlacements$main();
        placement.attach(report -> Unit.INSTANCE, node -> Unit.INSTANCE);
        var mounts = ByteBuffer.allocate(36).putInt(0x504c5845).putInt(1).putInt(PAGE).putInt(0).putInt(0);
        placement.read(page.scene, mounts.flip(), new int[0]);
        placement.commit(page.scene);
        var original = page.draw(false);
        CanvasTouchMathKt.moveScroll(port, 0, 5.25f);
        port.setContentHeight(port.getHeight() + 5);
        placement.read(page.scene, mounts.rewind(), new int[0]);
        placement.commit(page.scene);
        same(original, page.draw(true), "list placement clamp");
        port.setContentHeight(34000);
        placement.begin(page.scene, PAGE, new Object());
        var before = only(page.draw(true), "drawBitmap");
        nodes.get(OUTER).setY(11);
        mounts.clear().position(16).putInt(7).putInt(1).putInt(1).putInt(11).putFloat(1);
        placement.read(page.scene, mounts.flip(), new int[0]);
        placement.commit(page.scene);
        near(5, port.getScrollY(), "held offset");
        near(6, placement.shown(page.scene, port, port.getScrollY()), "shown offset");
        same(List.of(before), List.of(only(page.draw(true), "drawBitmap")), "held prepend");
    }

    public static void main(String[] args) throws ReflectiveOperationException {
        flingRecording();
        scrollOrigin(false);
        scrollOrigin(true);
        heldPlacement();
        for (boolean cached : new boolean[]{false, true}) {
            nestedScroll(cached);
            sameBox(cached, 10, 5, 174.984375f, 1, 0);
            sameBox(cached, 1549.25f, 1437.4286f, 175.0625f, 19, 0);
            for (float row : new float[]{1010, 1212})
                sameBox(cached, row, 942.796875f, 150, 31476.25f, 0.11328125f / 2.625f);
        }
        movesRecording(2.625f);
        movesRecording(3);
        sharesInsideASheet();
        sharesPastHiddenOverlays();
        sharesOnlyPaintedImages();
        for (float density : new float[]{1, 2.625f}) {
            keepsHeldHeightOfEmptied(density);
            followsTranslation(density);
            pinnedGroup(density);
            keepsClipOfEmptied(density);
            for (float fraction : new float[]{0, 0.25f, 0.5f, 0.75f}) {
                String at = fraction + " of a pixel at " + density;
                var page = new Page(density, fraction);
                var direct = page.draw(false);
                for (int i = 0; i < 4; i++) {
                    same(direct, page.draw(true), "recorded at " + at);
                    same(direct, page.draw(false), "direct again at " + at);
                }

                // Every edge is the one nearest to the layout, whatever the groups around it start at.
                float group = 24 + 2 * fraction;
                var image = only(direct, "drawBitmap");
                near(round(group + 4.25f * density), image.l, "the left of the image, " + at);
                near(round(group + 6.5f * density), image.t, "the top of the image, " + at);
                near(round(group + (4.25f + SIDE) * density), image.r, "the right of the image, " + at);
                near(round(group + (6.5f + SIDE) * density), image.b, "the bottom of the image, " + at);
                var child = only(direct, "drawRect");
                near(round(group + 10.25f * density), child.l, "the left of the child, " + at);
                near(round(group + 90.75f * density), child.b, "the bottom of the child, " + at);
                same(List.of(new Mark("clipRect", child.l, child.t, child.r, child.b)), List.of(only(direct, "clipRect")), "the clip of the child, " + at);

                // The platform rounds the baseline once, so the label keeps its place in the layout.
                near(group + 32.75f * density, only(direct, "drawText").l, "the label, " + at);
                // It keeps its size, in the middle of a box that can be a pixel larger or smaller.
                var symbol = only(direct, "drawPath");
                float left = round(group + 140.25f * density), right = round(group + (140.25f + SIDE) * density);
                near((left + right - SIDE * density) / 2, symbol.l, "the symbol, " + at);

                // A recording holds for every place that has the same rest of a pixel, and for no other.
                var scroller = page.scene.getNodes().get(PAGE);
                scroller.setContentHeight(5000);
                scroller.setScrollY(8 / density);
                var recorded = page.scene.getNodes().get(OUTER).getRenderNode().recorded.ops;
                recorded.add(new Canvas.DrawOp("kept", 0, 0, 0, 0, 0, 0, false, false));
                page.draw(true);
                if (!recorded.get(recorded.size() - 1).op.equals("kept")) throw new AssertionError("a scroll recorded the group again, " + at);
                var outer = page.scene.getNodes().get(OUTER);
                outer.setY(outer.getY() + 0.375f / density);
                same(page.draw(false), page.draw(true), "moved by a part of a pixel, " + at);
            }
        }
        System.out.println("PixelGridTest passed");
    }
}
