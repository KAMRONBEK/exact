package android.webkit;

public class WebSettings {
    private boolean scripts = true;
    public void setJavaScriptEnabled(boolean value) { scripts = value; }
    public boolean getJavaScriptEnabled() { return scripts; }
    public void setAllowFileAccess(boolean value) { if (value) throw new AssertionError(); }
    public void setAllowContentAccess(boolean value) { if (value) throw new AssertionError(); }
    public void setGeolocationEnabled(boolean value) { if (value) throw new AssertionError(); }
    public void setSupportMultipleWindows(boolean value) {}
}
