package android.graphics;

public class Paint {
    public static final int ANTI_ALIAS_FLAG = 1;
    public static final int LINEAR_TEXT_FLAG = 0x40;
    public static final int SUBPIXEL_TEXT_FLAG = 0x80;
    public static final int FILTER_BITMAP_FLAG = 2;

    public static class FontMetricsInt {
        public int ascent;
        public int descent;
        public int leading;
    }

    public static class FontMetrics {
        public float ascent;
        public float descent;
        public float leading;
    }

    public enum Cap { BUTT, ROUND, SQUARE }

    public void setStrokeCap(Cap cap) {}

    public enum Join { MITER, ROUND, BEVEL }

    public void setStrokeJoin(Join join) {}

    public void setStrokeMiter(float miter) {}

    private PathEffect pathEffect;
    public PathEffect setPathEffect(PathEffect effect) { return pathEffect = effect; }
    public PathEffect getPathEffect() { return pathEffect; }

    private float strokeWidth;
    public void setStrokeWidth(float width) { strokeWidth = width; }
    public float getStrokeWidth() { return strokeWidth; }

    public enum Style {
        FILL,
        STROKE
    }

    private boolean antiAlias;
    private boolean subpixelText;
    private boolean linearText;
    private boolean underline;
    private boolean strike;
    private int color;
    private Style style = Style.FILL;
    private Xfermode xfermode;
    private Shader shader;

    // Android 16 enables antialiasing on the default paint.
    public Paint() { this(ANTI_ALIAS_FLAG); }

    /** Every letter is 10 pixels wide. */
    public float measureText(String text) {
        return text.length() * 10f;
    }

    public float ascent() {
        return -12f;
    }

    public float descent() {
        return 4f;
    }

    /** A capital letter is 8 pixels tall. */
    public void getTextBounds(String text, int start, int end, Rect bounds) {
        bounds.set(0, -8, 10 * (end - start), 0);
    }

    /** The font has no line gap. */
    public FontMetrics getFontMetrics() {
        return new FontMetrics();
    }

    public Paint(int flags) {
        antiAlias = (flags & ANTI_ALIAS_FLAG) != 0;
        subpixelText = (flags & SUBPIXEL_TEXT_FLAG) != 0;
        linearText = (flags & LINEAR_TEXT_FLAG) != 0;
    }

    public boolean isSubpixelText() {
        return subpixelText;
    }

    public boolean isLinearText() {
        return linearText;
    }

    public boolean isAntiAlias() {
        return antiAlias;
    }

    public void setAntiAlias(boolean value) {
        antiAlias = value;
    }

    public float getUnderlinePosition() {
        return 2;
    }

    public float getUnderlineThickness() {
        return 1;
    }

    public float getStrikeThruThickness() { return 1; }
    public float getStrikeThruPosition() {
        return -5;
    }

    public boolean isUnderlineText() {
        return underline;
    }

    public void setUnderlineText(boolean value) {
        underline = value;
    }

    public boolean isStrikeThruText() {
        return strike;
    }

    public void setStrikeThruText(boolean value) {
        strike = value;
    }

    public void setTextSize(float size) {}

    public Typeface setTypeface(Typeface face) {
        return face;
    }

    public void setColor(int color) {
        this.color = color;
    }

    public int getColor() {
        return color;
    }

    public void setStyle(Style style) {
        this.style = style;
    }

    public Style getStyle() {
        return style;
    }

    public Xfermode setXfermode(Xfermode xfermode) {
        this.xfermode = xfermode;
        return xfermode;
    }

    private ColorFilter colorFilter;

    public ColorFilter setColorFilter(ColorFilter filter) {
        return colorFilter = filter;
    }

    public ColorFilter getColorFilter() {
        return colorFilter;
    }

    public Xfermode getXfermode() {
        return xfermode;
    }

    public Shader setShader(Shader shader) {
        this.shader = shader;
        return shader;
    }

    public Shader getShader() {
        return shader;
    }
}
