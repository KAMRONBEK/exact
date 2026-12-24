package android.text;

public class Layout {
    public enum Alignment {
        ALIGN_NORMAL,
        ALIGN_OPPOSITE,
        ALIGN_CENTER
    }

    public static float getDesiredWidth(CharSequence source, TextPaint paint) {
        return paint.measureText(source.toString());
    }
}
