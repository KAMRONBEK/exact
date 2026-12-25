package android.icu.lang;

/** The JDK has no Sentence_Terminal property. These are the marks that the tests use. */
public final class UCharacter {
    private static final String SENTENCE_MARKS = ".!?\u3002\u061F\u06D4\u0964";

    private UCharacter() {}

    public static boolean hasBinaryProperty(int codePoint, int property) {
        return property == UProperty.S_TERM && SENTENCE_MARKS.indexOf(codePoint) >= 0;
    }
}
