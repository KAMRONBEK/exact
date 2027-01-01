package android.view;

public final class MotionEvent {
    public static final int ACTION_DOWN = 0;
    public float x;
    public int getActionMasked() { return ACTION_DOWN; }
    public float getX() { return x; }
    public float getY() { return 1; }
}
