package android.media;

import android.content.Context;
import android.net.Uri;
import java.io.FileDescriptor;
import java.util.ArrayList;
import java.util.List;

/** Records its calls, and refuses the ones that the real player refuses while it prepares. */
public class MediaPlayer {
    public interface OnPreparedListener { void onPrepared(MediaPlayer mp); }
    public interface OnCompletionListener { void onCompletion(MediaPlayer mp); }
    public interface OnErrorListener { boolean onError(MediaPlayer mp, int what, int extra); }

    public static final List<MediaPlayer> made = new ArrayList<>();
    public final List<String> calls = new ArrayList<>();
    public boolean playing;
    private boolean preparing;
    private OnPreparedListener prepared;
    private OnCompletionListener completed;
    private OnErrorListener failed;

    public MediaPlayer() { made.add(this); }

    public void prepared() { preparing = false; prepared.onPrepared(this); }
    public void complete() { playing = false; completed.onCompletion(this); }
    public void fail() { failed.onError(this, 1, -1004); }

    private void call(String name) {
        if (preparing && !name.equals("release")) throw new IllegalStateException(name + " while preparing");
        calls.add(name);
    }

    public void setOnPreparedListener(OnPreparedListener value) { prepared = value; }
    public void setOnCompletionListener(OnCompletionListener value) { completed = value; }
    public void setOnErrorListener(OnErrorListener value) { failed = value; }
    public void setAudioAttributes(AudioAttributes value) {}
    public void setDataSource(FileDescriptor file) { call("file"); }
    public void setDataSource(FileDescriptor file, long start, long length) { call("asset"); }
    public void setDataSource(Context context, Uri uri) { call("web " + uri); }
    public void prepareAsync() { preparing = true; }
    public void start() { call("start"); playing = true; }
    public void pause() { call("pause"); playing = false; }
    public void release() { call("release"); playing = false; }
    public void setLooping(boolean value) { call("loop " + value); }
    public void setVolume(float left, float right) { call("volume " + left); }
    public PlaybackParams getPlaybackParams() { return new PlaybackParams(); }

    /** A speed starts a player that is not playing. */
    public void setPlaybackParams(PlaybackParams value) { call("speed " + value.speed); playing = true; }
}
