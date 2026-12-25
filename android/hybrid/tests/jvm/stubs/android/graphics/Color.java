package android.graphics;

public class Color {
    private static double linear(int channel) {
        double v = channel / 255.0;
        return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    }

    public static float luminance(int color) {
        return (float) (0.2126 * linear((color >> 16) & 255) + 0.7152 * linear((color >> 8) & 255)
            + 0.0722 * linear(color & 255));
    }
}
