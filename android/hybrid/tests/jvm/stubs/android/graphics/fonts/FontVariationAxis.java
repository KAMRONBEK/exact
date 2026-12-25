package android.graphics.fonts;

public final class FontVariationAxis {
    private final String tag;
    private final float value;

    public FontVariationAxis(String tag, float value) {
        this.tag = tag;
        this.value = value;
    }

    public String getTag() { return tag; }
    public float getStyleValue() { return value; }
}
