package exact.android;

import android.animation.ValueAnimator;
import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Canvas;
import android.graphics.RenderNode;
import android.os.SystemClock;
import android.view.MotionEvent;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.List;
import kotlin.Unit;
import static exact.android.SceneKt.*;

// Elements that leave with `-exact-exit-animation` on the production canvas. One dp is one pixel.
final class ExitMotionTest {
    private static final int RED = 0xffff0000;
    private static final int GREEN = 0xff00ff00;
    private final SceneState scene = new SceneState();
    private final ExactCanvasView canvas;

    /** A page with a panel (2) at (20, 30). It holds a red box (3) at (10, 10) and a green one (4). */
    private ExitMotionTest() { this(1); }

    private ExitMotionTest(float density) {
        node(1, 0, 0, 0, 400, 700).setChildren(new int[]{2});
        node(2, 1, 20, 30, 200, 100).setChildren(new int[]{3, 4});
        node(3, 2, 10, 10, 50, 20).setBgColor(RED);
        scene.getNodes().get(3).setOpacity(0.8f);
        node(4, 2, 10, 40, 50, 20).setBgColor(GREEN);
        scene.setRoots(new int[]{1});
        canvas = canvas(density);
        scene.getExits$main().setView(canvas);
        SystemClock.setUptimeMillisForTest(1000);
    }

    private ExactCanvasView canvas(float density) {
        var context = new Context();
        context.getResources().getDisplayMetrics().density = density;
        var canvas = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> Unit.INSTANCE, (id, y) -> Unit.INSTANCE,
                (revision, id, generation, kind, value) -> Unit.INSTANCE, () -> Unit.INSTANCE);
        canvas.setSizeForTest(400, 700);
        return canvas;
    }

    private SceneNode node(int id, int parent, float x, float y, float width, float height) {
        var node = new SceneNode(id);
        node.setParentId(parent);
        node.setKind(KIND_BOX);
        node.setX(x);
        node.setY(y);
        node.setWidth(width);
        node.setHeight(height);
        scene.getNodes().put(id, node);
        return node;
    }

    /** Take `gone` out of `parent`. The first one plays an exit of two steps. */
    private void remove(int parent, int[] children, int... gone) {
        leave("5 7 0.5 0.6 30 0.4;9 9 0 0 0 0", parent, children, gone);
    }

    private void leave(String program, int parent, int[] children, int... gone) {
        leaveRow(program, parent, children, gone[0], gone);
    }

    private void leaveRow(String program, int parent, int[] children, int owner, int... gone) {
        var buf = ByteBuffer.allocate(512).order(ByteOrder.LITTLE_ENDIAN);
        byte[] looks = program.getBytes();
        buf.putLong(scene.getRevision() + 1).putInt(0).put((byte) 3).putInt(1).putInt(gone[0]).putInt(owner).putInt(looks.length).put(looks);
        buf.putInt(1).putInt(1).putInt(gone.length);
        for (int id : gone) buf.putInt(id);
        buf.putInt(0).putInt(1).putInt(parent).put((byte) MASK_CHILDREN).putInt(children.length);
        for (int id : children) buf.putInt(id);
        for (int i = 0; i < 4; i++) buf.putInt(0);
        scene.applyDelta(java.util.Arrays.copyOf(buf.array(), buf.position()));
    }

    /** What is drawn after so many milliseconds. */
    private Canvas at(int later) {
        SystemClock.setUptimeMillisForTest(1000 + later);
        var draw = new Canvas();
        canvas.draw(draw);
        return draw;
    }

    private static List<RenderNode> pictures(Canvas canvas) {
        return canvas.drawn.keySet().stream().filter(node -> node.label.equals("exit")).toList();
    }

    private static void same(Object expected, Object actual, String why) {
        if (!java.util.Objects.equals(expected, actual)) throw new AssertionError(why + ": expected " + expected + ", got " + actual);
    }

    private static int find(Canvas canvas, int color) {
        for (int i = 0; i < canvas.ops.size(); i++) if (canvas.ops.get(i).color == color) return i;
        return -1;
    }

    private void gone(int later, String why) {
        same(0, pictures(at(later)).size(), why);
        same(0, ExitNative.live, why + ", and nothing is kept");
        same(false, scene.getGestureAncestors().contains(2), why + ", and its container is recorded again");
    }

    private static void playsOverItsSiblings() {
        var trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        same("[50.0, 20.0, 0.0, 0.0, 1.0, 1.0, 0.0, " + (double) 0.8f + "]", ExitNative.started, "starts as it was");
        var draw = trial.at(0);
        var picture = pictures(draw).get(0);
        int before = draw.drawn.get(picture);
        same(true, find(draw, GREEN) >= 0 && find(draw, GREEN) < before, "over its sibling");
        var place = draw.ops.get(before - 1);
        same(List.of("translate", 10f - 32, 10f - 32), List.of(place.op, place.l, place.t), "where it was");
        same(true, find(picture.recorded, RED) >= 0, "holds the element");
        same(false, picture.recorded.ops.stream().anyMatch(op -> op.op.startsWith("saveLayer")), "its opacity once");
        same(0.8f, picture.alpha, "with its opacity");
        same(picture, pictures(trial.at(100)).get(0), "one picture for all frames");
        same(List.of(5f, 7f, 0.5f, 0.6f, 30f, 0.4f),
            List.of(picture.x, picture.y, picture.scaleX, picture.scaleY, picture.rotation, picture.alpha), "on its way");
        trial.gone(300, "the exit is over");
    }

    /** The panel and the element round to pixels, each from its place in the layout. */
    private static void startsOnThePixelsItHad() {
        var trial = new ExitMotionTest();
        for (int id : new int[]{2, 3}) {
            var node = trial.scene.getNodes().get(id);
            node.setX(node.getX() + 0.35f);
            node.setY(node.getY() + 0.35f);
        }
        trial.remove(2, new int[]{4}, 3);
        var draw = trial.at(0);
        var place = draw.ops.get(draw.drawn.get(pictures(draw).get(0)) - 1);
        same(List.of("translate", 11f - 32, 11f - 32), List.of(place.op, place.l, place.t), "where it was drawn");
        trial.gone(300, "an element between two pixels");
    }

    /** All that the element holds starts at the pixels it had, at any place between two pixels. */
    private static void startsAsItWasDrawn() {
        for (float density : new float[]{1, 2.625f}) for (float past : new float[]{0, 0.3f, 0.5f, 0.8f}) for (int video : new int[]{0, 2, 3}) {
            var trial = new ExitMotionTest(density);
            var panel = trial.scene.getNodes().get(2);
            panel.setX(20 + past / density);
            panel.setY(30 + past / density);
            panel.setChildren(new int[]{3});
            // The canvas keeps a box that holds a video where the layout puts it: the panel, and then the card too.
            if (video > 0) trial.canvas.setVideoAncestorCheck(id -> id <= video);
            var card = trial.node(3, 2, 10.2f, 10.2f, 50.4f, 20.3f);
            card.setBgColor(RED);
            card.setChildren(new int[]{5, 7});
            var clip = trial.node(5, 3, 3.3f, 2.4f, 20.3f, 10.7f);
            clip.setClipEnabled(true);
            clip.setClipW(20.3f);
            clip.setClipH(10.7f);
            clip.setChildren(new int[]{6});
            trial.node(6, 5, 1.7f, 1.2f, 30.6f, 30.6f).setBgColor(GREEN);
            var label = trial.node(7, 3, 25.3f, 2.4f, 100, 20);
            label.setKind(KIND_TEXT);
            label.setText("Label");
            label.setFontSize(16);
            label.setLineHeight(20);
            var move = ByteBuffer.allocate(37).order(ByteOrder.LITTLE_ENDIAN);
            move.putInt(0x45585446).put((byte) 0).putInt(0).putInt(1);
            move.putInt(3).putFloat(4.7f).putFloat(2.9f).putFloat(0).putFloat(0).putFloat(0).flip();
            trial.scene.getTransforms$main().applyTail(move, trial.scene);
            var was = marks(trial.at(0));
            trial.remove(2, new int[0], 3, 5, 6, 7);
            var why = past + " of a pixel at " + density + (video > 0 ? " with a video in box " + video : "");
            same(4, was.size(), "a card, a clip, a box and a label, " + why);
            PixelGridTest.same(was, marks(trial.at(0)), "starts " + why);
            trial.gone(300, why);
        }
    }

    private static List<PixelGridTest.Mark> marks(Canvas canvas) {
        var marks = new java.util.ArrayList<PixelGridTest.Mark>();
        PixelGridTest.flatten(canvas, new PixelGridTest.Place(), marks);
        return marks;
    }

    private static void leavesAnEmptyContainer() {
        var trial = new ExitMotionTest();
        trial.remove(2, new int[0], 3, 4);
        var panel = trial.scene.getNodes().get(2);
        panel.setWidth(0);
        panel.setHeight(0);
        same(1, pictures(trial.at(0)).size(), "the last element of a panel that has closed up");
        trial.gone(300, "over in the empty panel");
    }

    /** The engine gives a box its clip only while the box has children. */
    private static void isCutByABoxThatItLeavesEmpty() {
        var trial = new ExitMotionTest();
        var panel = trial.scene.getNodes().get(2);
        panel.setClipEnabled(true);
        panel.setClipW(200);
        panel.setClipH(100);
        trial.remove(2, new int[]{4}, 3);
        same(List.of("clipRect 0.0 0.0 200.0 100.0"), clips(trial.at(0)), "by a box that keeps a child");
        trial.gone(300, "in a box that cuts");

        for (float radius : new float[]{0, 20}) {
            trial = new ExitMotionTest();
            panel = trial.scene.getNodes().get(2);
            panel.setClipEnabled(true);
            panel.setBorderLeft(2);
            panel.setBorderTop(3);
            panel.setBorderRight(4);
            panel.setBorderBottom(5);
            panel.setRadiusTL(radius);
            trial.remove(2, new int[0], 3, 4);
            panel.setClipEnabled(false);
            var cut = radius == 0 ? "clipRect" : "clipPath";
            same(List.of(cut + " 2.0 3.0 196.0 95.0"), clips(trial.at(0)), "inside the borders of the empty box");
            trial.gone(300, "in the empty box");
        }

        trial = new ExitMotionTest();
        trial.remove(2, new int[0], 3, 4);
        same(List.of(), clips(trial.at(0)), "not by a box that never cut");
        trial.gone(300, "in an open box");
    }

    private static List<String> clips(Canvas canvas) {
        return canvas.ops.stream().filter(op -> op.op.startsWith("clip"))
            .map(op -> String.join(" ", op.op, "" + op.l, "" + op.t, "" + op.r, "" + op.b)).toList();
    }

    private static void drawsAScrollerAnew() {
        var trial = new ExitMotionTest();
        var list = trial.scene.getNodes().get(3);
        list.setKind(KIND_SCROLL);
        list.setFlags(FLAG_SCROLLS);
        list.setChildren(new int[]{5});
        trial.node(5, 3, 0, 0, 50, 20).setChildren(new int[]{6});
        trial.node(6, 5, 0, 0, 50, 20).setBgColor(GREEN);
        trial.at(0);
        trial.remove(2, new int[]{4}, 3, 5, 6);
        var recorded = pictures(trial.at(0)).get(0).recorded;
        same(true, find(recorded, GREEN) >= 0 && recorded.drawn.isEmpty(), "nothing that lacks a copy of its fields");
        trial.gone(300, "the scroller");
    }

    private static void isDrawnByItsDialog() {
        var trial = new ExitMotionTest();
        var sheet = trial.canvas(2);
        trial.scene.getExits$main().setSheet(node -> node.getId() == 3 ? sheet : null);
        trial.remove(2, new int[]{4}, 3);
        var place = pictures(trial.at(0)).get(0).recorded.ops.get(0);
        same(List.of("translate", 64f, 64f), List.of(place.op, place.l, place.t), "the canvas of the dialog");
        trial.gone(300, "in a dialog");
    }

    private void turn(int id, float x, float degrees) {
        var turn = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN);
        turn.putInt(0x45585446).put((byte) 3).putInt(0).putInt(1).putInt(id);
        turn.putFloat(x).putFloat(0).putFloat(0).putFloat(0).putFloat(0).putFloat(degrees).flip();
        scene.getTransforms$main().applyTail(turn, scene);
    }

    private static void startsTurnedAsItWas() {
        var trial = new ExitMotionTest();
        trial.turn(3, 8, 45);
        trial.remove(2, new int[]{4}, 3);
        var picture = pictures(trial.at(0)).get(0);
        same(List.of(8f, 45f), List.of(picture.x, picture.rotation), "where the page had turned it");
        same(false, picture.recorded.ops.stream().anyMatch(op -> op.op.equals("rotate")), "turned once");
        trial.gone(300, "a turned element");
    }

    /** A page with fields, which are views above the canvas. */
    private static final class Fields {
        final ExitMotionTest trial;
        final FieldScrollLayout page = new FieldScrollLayout(new Context());
        final ExactFieldHost host;

        Fields() { this(1); }

        Fields(float density) {
            trial = new ExitMotionTest(density);
            page.addView(trial.canvas);
            host = new ExactFieldHost(new Context(), "test", page, trial.scene, trial.canvas, () -> true, null,
                (i, r, g, v, s, done) -> {}, (i, r, g, v, s, done) -> {}, (i, r, g, focus) -> Unit.INSTANCE, () -> false);
            trial.canvas.setFieldHost$main(host);
        }

        void field(int id, int parent, float x, float y) {
            trial.node(id, parent, x, y, 100, 20).setKind(KIND_FIELD);
            trial.scene.getEditableIds().add(id);
            var edit = new GrowingEditText(new Context());
            page.addView(edit);
            host.bindings.put(id, host.new FieldBinding(id, edit, null));
        }

        /** What the page draws over its fields, or null while nothing is there. */
        Canvas over(int later) {
            trial.at(later);
            var layers = page.getOverlay().drawables;
            if (layers.isEmpty()) return null;
            same(1, layers.size(), "one layer");
            var draw = new Canvas();
            layers.get(0).draw(draw);
            return draw.drawn.keySet().iterator().next().recorded;
        }
    }

    private static List<Float> corners(Canvas canvas, String clip) {
        return canvas.ops.stream().filter(op -> op.op.equals(clip)).flatMap(op -> op.corners.stream()).toList();
    }

    private static List<Float> box(float left, float top, float right, float bottom) {
        return List.of(left, top, right, top, right, bottom, left, bottom);
    }

    /** The red box of the panel goes across field 5 beside it, and under field 6 that the page draws later. */
    private static void passesOverTheFieldsBeforeIt() {
        for (float x : new float[]{20, 120}) {
            float y = 30;
            var fields = new Fields();
            var trial = fields.trial;
            fields.field(5, 2, 40, 10);
            fields.field(6, 1, 60, 40);
            trial.scene.getNodes().get(1).setChildren(new int[]{2, 6});
            same(null, fields.over(0), "nothing leaves");
            trial.scene.getNodes().get(2).setX(x);
            trial.remove(2, new int[]{4, 5}, 3);
            for (int later : new int[]{0, 100}) {
                var over = fields.over(later);
                var page = trial.at(later);
                var picture = pictures(page).get(0);
                same(List.of(picture), pictures(over), "the departing pixels are over the field");
                same(box(x + 40, y + 10, x + 140, y + 30), corners(over, "clipPath"), "in the box of the field alone");
                same(box(40, 10, 140, 30), corners(page, "clipOutPath"), "and the canvas draws the rest");
                float left = 0, top = 0;
                for (var op : over.ops.subList(0, over.drawn.get(picture))) if (op.op.equals("translate")) {
                    left += op.l;
                    top += op.t;
                }
                same(List.of(x + 10 - 32, y + 10 - 32), List.of(left, top), "in one place on both");
            }
            same(null, fields.over(300), "the exit is over");
            trial.gone(300, "over a field");
        }

        var cancelled = new Fields();
        cancelled.field(5, 2, 40, 10);
        cancelled.trial.remove(2, new int[]{4, 5}, 3);
        same(true, cancelled.over(100) != null, "plays");
        cancelled.trial.scene.getExits$main().clear();
        same(0, cancelled.page.getOverlay().drawables.size(), "the field is free at once");

        var later = new Fields();
        later.field(6, 1, 60, 40);
        later.trial.scene.getNodes().get(1).setChildren(new int[]{2, 6});
        later.trial.remove(2, new int[]{4}, 3);
        same(null, later.over(100), "under a field that the page draws later");
        same(List.of(), corners(later.trial.at(100), "clipOutPath"), "whole on the canvas");
        later.trial.gone(300, "under a field");
    }

    /** The panel is turned by a quarter around (120, 80), so its left edge is at the top. */
    private static void turnsWithItsBoxOverAField() {
        var fields = new Fields();
        fields.field(6, 1, 60, 40);
        fields.trial.scene.getNodes().get(1).setChildren(new int[]{6, 2});
        fields.trial.turn(2, 0, 90);
        fields.trial.remove(2, new int[]{4}, 3);
        var over = fields.over(100);
        same(box(60, 40, 160, 60), corners(over, "clipPath"), "the field is upright");
        same(true, over.ops.stream().anyMatch(op -> op.op.equals("rotate") && op.l == 90), "the exit is turned");
        var inPanel = corners(fields.trial.at(100), "clipOutPath").stream().map(Math::round).toList();
        same(List.of(60, 110, 60, 10, 80, 10, 80, 110), inPanel, "the same place in the panel");
        same(null, fields.over(300), "the exit is over");
    }

    private static void clipsBeforeTurning() {
        var fields = new Fields();
        var trial = fields.trial;
        fields.field(6, 1, 60, 40);
        var root = trial.scene.getNodes().get(1);
        root.setChildren(new int[]{6, 2});
        root.setClipEnabled(true);
        root.setClipW(95);
        root.setClipH(100);
        trial.turn(2, 0, 45);
        trial.remove(2, new int[]{4}, 3);
        var over = fields.over(100);
        same(null, fields.over(300), "the exit is over");
        var clips = over.ops.stream().filter(op -> op.op.equals("clipRect") || op.op.equals("rotate")).toList();
        same(2, clips.size(), "one clip and one turn");
        same(List.of("clipRect", 95f, "rotate", 45f),
                List.of(clips.get(0).op, clips.get(0).r, clips.get(1).op, clips.get(1).l),
                "the ancestor cuts in its own axes");
    }

    private static void bothHalvesStartOnTheSamePixel() {
        var fields = new Fields(2.75f);
        var trial = fields.trial;
        fields.field(5, 2, 40, 10);
        trial.scene.getNodes().get(2).setY(30.25f);
        trial.scene.getNodes().get(3).setLayoutSample$main(new double[]{10, 10.25, 50, 20});
        trial.turn(3, 0.25f, 0);
        trial.remove(2, new int[]{4, 5}, 3);
        var page = trial.at(0);
        var over = fields.over(0);
        var picture = pictures(page).get(0);
        var below = stands(page, page.drawn.get(picture));
        var above = stands(over, over.drawn.get(picture));
        same(null, fields.over(300), "the exit is over");
        same(below, above, "the exit lines up across the field");
    }

    private static void fractionalScroll() {
        var fields = new Fields(2.625f);
        var trial = fields.trial;
        var list = trial.list();
        fields.field(5, 2, 40, 10);
        var edit = fields.host.bindings.get(5).getView();
        fields.page.assignPort(edit, 2);
        list.setY(32);
        // Give the native field an inset so its translation differs from its layout box.
        edit.setPortX(107);
        edit.setPortY(26);
        CanvasTouchMathKt.moveScroll(list, 0, 5.125f);
        list.setScrollY(5.25f);
        fields.field(6, 1, 60, 40);
        trial.scene.getNodes().get(1).setChildren(new int[]{6, 2});
        trial.remove(2, new int[]{4, 5}, 3);
        var page = trial.at(0);
        int field = 0;
        while (field < page.ops.size()) {
            var op = page.ops.get(field);
            if (op.op.equals("translate") && op.l == edit.getPortX() && op.t == edit.getPortY()) break;
            field++;
        }
        if (field == page.ops.size()) throw new AssertionError("missing field");
        same(List.of(160f, 96f), stands(page, field + 1), "field after drag and placement");

        var over = fields.over(0);
        var picture = pictures(page).get(0);
        same(stands(page, page.drawn.get(picture)), stands(over, over.drawn.get(picture)),
                "both halves after drag and placement");
        same(null, fields.over(300), "the exit is over");
    }

    private SceneNode list() {
        var list = scene.getNodes().get(2);
        list.setKind(KIND_SCROLL);
        list.setFlags(FLAG_SCROLLS);
        list.setContentHeight(400);
        list.setScrollY(5);
        return list;
    }

    /** A list cuts and scrolls what leaves it, also over a field behind the list. */
    private static void staysInItsListOverAField() {
        var fields = new Fields();
        fields.field(6, 1, 60, 40);
        fields.trial.scene.getNodes().get(1).setChildren(new int[]{6, 2});
        var list = fields.trial.list();
        list.setClipEnabled(true);
        list.setClipX(2);
        list.setClipPastX$main(8);
        list.setClipPastY$main(4);
        fields.trial.remove(2, new int[]{4}, 3);
        var over = fields.over(0);
        same(box(60, 40, 160, 60), corners(over, "clipPath"), "the field");
        same(List.of("clipRect -8.0 -4.0 208.0 104.0"), clips(over).stream().filter(clip -> clip.startsWith("clipRect")).toList(), "the list");
        same(box(40, 15, 140, 35), corners(fields.trial.at(0), "clipOutPath"), "in the content of the list");
        same(null, fields.over(300), "the exit is over");
    }

    /** Where the canvas stands after `count` operations, without scales and turns. */
    private static List<Float> stands(Canvas canvas, int count) {
        var outer = new java.util.ArrayDeque<List<Float>>();
        var at = List.of(0f, 0f);
        for (var op : canvas.ops.subList(0, count)) {
            if (op.op.startsWith("save")) outer.push(at);
            else if (op.op.equals("restore")) while (outer.size() >= op.alpha) at = outer.pop();
            else if (op.op.equals("translate")) at = List.of(at.get(0) + op.l, at.get(1) + op.t);
        }
        return at;
    }

    /** The canvas draws the fields of a list itself, so what the page draws later still covers an exit over them. */
    private static void passesOverTheFieldsOfItsList() {
        for (boolean fromRow : new boolean[]{true, false}) {
            var fields = new Fields();
            var trial = fields.trial;
            var list = trial.list();
            // The red box leaves a row of the list, or a panel that the page draws after the list.
            trial.node(7, fromRow ? 2 : 1, fromRow ? 10 : 30, fromRow ? 0 : 25, 180, 60).setChildren(new int[]{3});
            trial.scene.getNodes().get(3).setParentId(7);
            fields.field(5, 2, 40, 10);
            list.setChildren(fromRow ? new int[]{5, 7} : new int[]{5});
            trial.scene.getNodes().get(1).setChildren(fromRow ? new int[]{2} : new int[]{2, 7});
            var edit = fields.host.bindings.get(5).getView();
            fields.page.assignPort(edit, 2);
            edit.setPortX(40);
            edit.setPortY(10);
            trial.remove(7, new int[0], 3);
            same(null, fields.over(0), "nothing over the page");
            var page = trial.at(0);
            int drawn = page.drawn.get(pictures(page).get(0));
            int field = -1;
            for (int i = 0; i < page.ops.size(); i++) {
                var op = page.ops.get(i);
                if (op.op.equals("translate") && op.l == 40 && op.t == 10) field = i;
            }
            same(true, field >= 0 && field < drawn, "the exit is drawn after the field");
            same(List.of(30f + 10 - 32, 25f + 10 - 32), stands(page, drawn), "where it was");
            same(fromRow ? box(60, 35, 160, 55) : List.of(), corners(page, "clipPath"), "again in the box of the field");
            same(fromRow ? box(30, 10, 130, 30) : List.of(), corners(page, "clipOutPath"), "and not there before");
            trial.gone(300, "over a field of a list");
        }
    }

    /** An exit that ends on one canvas takes its layer with it while another canvas still plays one. */
    private static void clearsEachCanvas() {
        var main = new Fields();
        main.field(5, 2, 40, 10);
        var trial = main.trial;
        var sheet = trial.canvas(1);
        var page = new FieldScrollLayout(new Context());
        page.addView(sheet);
        sheet.setFieldHost$main(main.host);
        trial.scene.getExits$main().setSheet(node -> node.getId() == 3 ? sheet : null);
        trial.remove(2, new int[]{4, 5}, 3);
        trial.remove(2, new int[]{5}, 4);
        trial.at(0);
        sheet.draw(new Canvas());
        same(List.of(1, 1), List.of(main.page.getOverlay().drawables.size(), page.getOverlay().drawables.size()), "a layer on each");
        trial.returns(3);
        same(List.of(1, 0), List.of(main.page.getOverlay().drawables.size(), page.getOverlay().drawables.size()), "one is over");
        trial.scene.getExits$main().clear();
    }

    /** A frame that ends in its list of exits, and says that there are so many of them. */
    private void breaks(int count, int length, int live, String why) {
        var buf = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN);
        buf.putLong(2).putInt(0).put((byte) 3).putInt(count).putInt(3).putInt(3).putInt(1).put((byte) '5');
        buf.putInt(4).putInt(4).putInt(length);
        try {
            scene.applyDelta(java.util.Arrays.copyOf(buf.array(), buf.position()));
        } catch (IllegalStateException refused) {
            same(live, ExitNative.live, why);
            scene.resetOnDecodeFailure();
            same(0, ExitNative.live, why + ", and nothing is kept");
            return;
        }
        throw new AssertionError(why + " is accepted");
    }

    private static void refusesABrokenFrame() {
        new ExitMotionTest().breaks(-1, 0, 0, "a count below zero");
        new ExitMotionTest().breaks(1 << 20, 0, 0, "more exits than the frame can hold");
        new ExitMotionTest().breaks(2, 9, 1, "a second exit that ends too early");
    }

    private void returns(int id) {
        mount(id, 2, "row", false);
    }

    private void mount(int id, int parent, String key, boolean drag) {
        var box = node(id, parent, 10, 10, 50, 20);
        box.setMountedAt$main(scene.getRevision() + 1);
        box.setBgColor(RED);
        scene.getNodes().get(parent).setChildren(parent == 2 ? new int[]{id, 4} : new int[]{id});
        var buf = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN);
        buf.putLong(box.getMountedAt$main()).putInt(0).put((byte) 0).putInt(1).putInt(1);
        buf.putInt(0).putInt(0).putInt(0);
        if (key != null) {
            byte[] row = key.getBytes();
            buf.putInt(0x4e544f4d).putInt(1).putInt(id).putInt(0).putInt(0).putInt(0);
            buf.putFloat(0).putFloat(0).putFloat(1).putFloat(1);
            buf.putInt(drag ? 128 | 16 | 32 | 256 : 2048).put(new byte[24]);
            if (drag) buf.putFloat(0).putFloat(0).putFloat(0);
            buf.putInt(row.length).put(row);
        }
        for (int i = 0; i < 4; i++) buf.putInt(0);
        scene.applyDelta(java.util.Arrays.copyOf(buf.array(), buf.position()));
    }

    private static void returnsFromTheDepartingPose() {
        for (boolean drag : new boolean[]{false, true}) {
            var trial = new ExitMotionTest();
            trial.scene.getNodes().get(3).setOpacity(1);
            trial.leave("fade", 2, new int[]{4}, 3);
            trial.mount(3, 2, null, false);
            same(1, pictures(trial.at(800)).size(), "another element reused the number");
            same(null, trial.canvas.gestureTransform$main(3), "the other element stays still");
            trial.node(8, 2, 0, 0, 80, 40);
            trial.mount(9, 8, "row", false);
            same(1, pictures(trial.at(800)).size(), "the same key under another parent");
            trial.mount(6, 2, "other", false);
            same(1, pictures(trial.at(800)).size(), "a different key");
            trial.mount(7, 2, "row", drag);
            var frame = trial.at(800);
            same(0, pictures(frame).size(), "the returning key replaces the picture");
            same(true, find(frame, RED) >= 0, "the new box is drawn");
            var pose = trial.canvas.gestureTransform$main(7);
            same(List.of(40f, 0.8f, 0.8f, 12f, 0.6f),
                List.of(pose.getTx(), pose.getScale(), pose.getScaleY(), pose.getRotateDeg(), pose.getOpacityOverride()),
                "the first frame continues from the picture");
            trial.at(1200);
            same(0.8f, trial.canvas.gestureTransform$main(7).getOpacityOverride(), "halfway back");
            trial.at(1600);
            same(null, trial.canvas.gestureTransform$main(7), "at rest");
            same(0, ExitNative.live, "both players retired");
        }
    }

    private static void aListReturnsTheRowInsideItsItem() {
        var trial = new ExitMotionTest();
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(800);
        var item = trial.node(8, 2, 10, 10, 50, 20);
        item.setRole(ROLE_LISTITEM);
        item.setMountedAt$main(trial.scene.getRevision() + 1);
        trial.scene.getNodes().get(2).setChildren(new int[]{8, 4});
        trial.mount(9, 8, "row", true);
        trial.turn(9, 15, 15);
        same(0, pictures(trial.at(800)).size(), "the item replaced its picture");
        var row = trial.canvas.gestureTransform$main(9);
        same(12f, row.getRotateDeg(), "the row replaces its own angle during the return");
        same(0.6f, row.getOpacityOverride(), "the row returns");
        same(null, trial.canvas.gestureTransform$main(8), "the item does not also move");
        trial.leaveRow("fade", 2, new int[]{4}, 9, 8, 9);
        same(java.util.Arrays.toString(new double[]{50, 20, 40, 0, 0.8f, 0.8f, 12, 0.6f}),
                ExitNative.started, "the row leaves again from the displayed pose");
        trial.gone(2900, "the item finished");
    }

    private static void exploresTheReturningBox() {
        var trial = new ExitMotionTest();
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(800);
        trial.returns(7);
        var box = trial.scene.getNodes().get(7);
        box.setLabel("Tooltip");
        box.setFlags(FLAG_PRESSABLE);
        var ax = trial.canvas.getAx$main();
        trial.at(800);
        ax.shownBounds$main(7);
        trial.at(1200);
        var bounds = ax.shownBounds$main(7);
        same(List.of(52, 39, 98, 61), List.of(bounds.left, bounds.top, bounds.right, bounds.bottom),
            "bounds halfway back at scale 0.9 and 6 degrees");
        same(7, ax.getVirtualViewAt(90, 50), "touch exploration finds the moving box");
        trial.at(1600);
        same(false, ax.getVirtualViewAt(90, 50) == 7, "the box has moved away");
    }

    private static void dismissingASheetEndsItsReturn() {
        var trial = new ExitMotionTest();
        var sheet = trial.canvas(1);
        var exits = trial.scene.getExits$main();
        exits.setSheet(node -> sheet);
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(800);
        trial.returns(7);
        same(true, exits.getResuming(), "the sheet owns a return");
        sheet.destroyGestures();
        same(false, exits.getRunning(), "the dismissed sheet no longer needs frames");
        same(0, ExitNative.live, "the sheet released its player");
    }

    private static void aReturningFieldTakesATapAndPreviewsBack() {
        var fields = new Fields();
        var trial = fields.trial;
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(800);
        trial.returns(7);
        fields.field(5, 7, 0, 0);
        trial.scene.getNodes().get(7).setChildren(new int[]{5});
        trial.at(800);
        var binding = fields.host.bindings.get(5);
        var edit = binding.getView();
        var bounds = binding.getBounds();
        edit.layout(bounds.leftMargin, bounds.topMargin, bounds.leftMargin + bounds.width, bounds.topMargin + bounds.height);
        edit.getMatrix().preRotate(edit.getRotation());
        edit.getMatrix().preScale(edit.getScaleX(), edit.getScaleY());
        // The sibling covers the point a tap would reach without the rotation.
        trial.node(4, 2, 82, 4, 16, 9).setFlags(FLAG_PRESSABLE);
        var tap = MotionEvent.obtain(1, 1, MotionEvent.ACTION_DOWN, 43, 3, 0);
        same(true, binding.acceptDown(tap), "the tilted top edge takes a tap");
        var frame = ExactPredictiveBack.INSTANCE.computeStackFrame(0.5f, 0, 0, 0, 400, 700, 1, false);
        fields.host.applyPredictiveBackTransform(frame, 1, 0, 0);
        trial.at(1200);
        same(0f, edit.getRotation(), "the preview owns the pivot");
        fields.host.clearPredictiveBackTransform();
        same(6f, edit.getRotation(), "the field resumes at the current angle");
        trial.at(1600);
    }

    private static void hostedViewsFollowTheReturn() {
        var fields = new Fields();
        var trial = fields.trial;
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(800);
        trial.mount(7, 2, "row", false);
        fields.field(5, 7, 0, 0);
        trial.scene.getNodes().get(7).setChildren(new int[]{5});
        var edit = fields.host.bindings.get(5).getView();
        var video = trial.node(6, 7, 0, 0, 50, 20);
        var alpha = new java.util.ArrayList<Float>();
        trial.canvas.setVideoTransformListener$main(() -> {
            var frame = VideoGeometryKt.projectMediaGeometry(trial.scene, video, 0, 1, trial.canvas::gestureTransform$main);
            alpha.add(frame.getAlpha());
            return Unit.INSTANCE;
        });
        var active = new java.util.ArrayList<Boolean>();
        trial.canvas.setNativeViewTransformListener$main(() -> {
            active.add(trial.canvas.hasActiveGestureTransforms$main());
            return Unit.INSTANCE;
        });
        trial.at(800);
        same(0.6f, edit.getAlpha(), "the field returns with its panel");
        same(12f, edit.getRotation(), "the editor turns with its panel");
        trial.canvas.getAx$main().setStale(false);
        trial.at(1200);
        same(true, trial.canvas.getAx$main().getStale(), "accessibility reads the new geometry");
        same(0.8f, edit.getAlpha(), "the field follows the fade");
        same(0.9f, edit.getScaleX(), "the field follows the scale");
        trial.at(1600);
        same(1f, edit.getAlpha(), "the field finishes with the panel");
        same(0f, edit.getRotation(), "the editor ends upright");
        same(List.of(0.6f, 0.8f, 1f), alpha, "video follows the panel through its last frame");
        same(List.of(true, true, false), active, "hosted views follow through the last frame");
    }

    private static void aTimedMountCanReturnAgain() {
        var trial = new ExitMotionTest();
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(800);
        trial.mount(3, 2, "@1800:row", true);
        same(0, pictures(trial.at(800)).size(), "the session start leaves the address intact");
        same(1, ExitNative.live, "one player after the first turn");
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(1600);
        trial.mount(3, 2, "@2600:row", true);
        same(0, pictures(trial.at(1600)).size(), "the next mount takes the new exit");
        same(1, ExitNative.live, "one player after the second turn");
        trial.at(2400);
        same(0, ExitNative.live, "no player after the return");
    }

    private static void aNewParentCannotTakeThePicture() {
        var trial = new ExitMotionTest();
        trial.leave("fade", 2, new int[]{4}, 3);
        trial.at(800);
        trial.scene.getNodes().get(2).setMountedAt$main(trial.scene.getRevision() + 1);
        trial.mount(7, 2, "row", false);
        same(0, pictures(trial.at(800)).size(), "the old parent is gone");
        same(null, trial.canvas.gestureTransform$main(7), "a new parent starts at rest");
        same(0, ExitNative.live, "the old picture retired");
    }

    private static void goesAtOnce() {
        var trial = new ExitMotionTest();
        ValueAnimator.enabled = false;
        trial.scene.getExits$main().setSheet(node -> { throw new AssertionError("a picture for an exit that is off"); });
        trial.remove(2, new int[]{4}, 3);
        trial.gone(0, "animations are off");
        ValueAnimator.enabled = true;

        trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        same(1, pictures(trial.at(0)).size(), "plays");
        ValueAnimator.enabled = false;
        trial.gone(100, "animations are off on the way");
        ValueAnimator.enabled = true;

        trial = new ExitMotionTest();
        var list = trial.scene.getNodes().get(2);
        list.setKind(KIND_SCROLL);
        list.setFlags(FLAG_SCROLLS);
        list.setScrollY(40);
        trial.remove(2, new int[]{4}, 3);
        trial.gone(0, "a row that has scrolled away");

        trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        trial.remove(1, new int[0], 2, 4);
        same(1, pictures(trial.at(100)).size(), "its container leaves too, with an exit of its own");
        same(1, ExitNative.live, "only the container plays");
        trial.gone(300, "the container");

        trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        trial.returns(3);
        trial.gone(100, "the element is back");
    }

    static void run() {
        playsOverItsSiblings();
        startsOnThePixelsItHad();
        startsAsItWasDrawn();
        leavesAnEmptyContainer();
        isCutByABoxThatItLeavesEmpty();
        drawsAScrollerAnew();
        isDrawnByItsDialog();
        startsTurnedAsItWas();
        passesOverTheFieldsBeforeIt();
        turnsWithItsBoxOverAField();
        clipsBeforeTurning();
        bothHalvesStartOnTheSamePixel();
        fractionalScroll();
        staysInItsListOverAField();
        passesOverTheFieldsOfItsList();
        returnsFromTheDepartingPose();
        aListReturnsTheRowInsideItsItem();
        exploresTheReturningBox();
        dismissingASheetEndsItsReturn();
        aReturningFieldTakesATapAndPreviewsBack();
        hostedViewsFollowTheReturn();
        aTimedMountCanReturnAgain();
        aNewParentCannotTakeThePicture();
        clearsEachCanvas();
        refusesABrokenFrame();
        goesAtOnce();
        SystemClock.setUptimeMillisForTest(1000);
    }
}
