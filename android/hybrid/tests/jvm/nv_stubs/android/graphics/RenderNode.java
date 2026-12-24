package android.graphics;

/** Keeps the canvas that records its content. */
public final class RenderNode {
    public final RecordingCanvas recorded = new RecordingCanvas();

    public RenderNode(String label) {}
    public boolean setPosition(int left, int top, int right, int bottom) { return true; }
    public RecordingCanvas beginRecording() { return recorded; }
    public void endRecording() {}
}
