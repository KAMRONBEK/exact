package android.widget;

public class CompoundButton {
    private final CharSequence on;
    private final CharSequence off;
    private boolean checked;

    CompoundButton(CharSequence on, CharSequence off) {
        this.on = on;
        this.off = off;
    }

    public void setChecked(boolean value) {
        checked = value;
    }

    public CharSequence getStateDescription() {
        return checked ? on : off;
    }
}
