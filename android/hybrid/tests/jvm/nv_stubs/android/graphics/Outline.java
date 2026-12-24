package android.graphics;

public final class Outline {
    public int left, top, right, bottom;
    public float radius;
    public Outline() {}
    public void setRect(int l, int t, int r, int b) { setRoundRect(l, t, r, b, 0f); }
    public void setRoundRect(int l, int t, int r, int b, float radius) {
        this.left = l;
        this.top = t;
        this.right = r;
        this.bottom = b;
        this.radius = radius;
    }
}
