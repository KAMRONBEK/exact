package android.widget;

import android.content.Context;
import android.graphics.Canvas;

public final class EdgeEffect {
    private final Context context;

    public EdgeEffect(Context context) { this.context = context; }
    public void onPull(float distance) { context.edgePulls++; }
    public void onRelease() { context.edgeReleases++; }
    public boolean isFinished() { return !context.edgeStretched; }
    public void finish() { context.edgeStretched = false; }
    public void setSize(int width, int height) {}
    public boolean draw(Canvas canvas) {
        if (context.edgeSettles) finish();
        return !context.edgeSettles;
    }
}
