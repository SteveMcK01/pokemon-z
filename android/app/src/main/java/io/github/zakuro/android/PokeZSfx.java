package io.github.zakuro.android;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.SoundPool;
import android.util.Log;
import java.io.File;

/**
 * Low-latency SoundPool player for authentic Pokémon X/Y UI sound effects extracted from
 * `/sound/xy_sound.bcsar` into `<filesDir>/pokez_sfx/`.
 */
public final class PokeZSfx {
    private static final String TAG = "PokeZSfx";
    private static final int IDX_DECIDE = 0;
    private static final int IDX_DECIDE2 = 1;
    private static final int IDX_CANCEL = 2;
    private static final int IDX_SELECT = 3;
    private static final int IDX_OPEN = 4;
    private static final int IDX_CLOSE = 5;
    private static final int IDX_BEEP = 6;

    private static final String[] FILENAMES = {
        "decide.wav",
        "decide2.wav",
        "cancel.wav",
        "select.wav",
        "open.wav",
        "close.wav",
        "beep.wav",
    };

    private static SoundPool pool;
    private static File sfxDir;
    private static final int[] soundIds = new int[FILENAMES.length];
    private static final boolean[] loaded = new boolean[FILENAMES.length];
    private static final int[] pendingPlay = new int[FILENAMES.length];

    private PokeZSfx() {}

    public static synchronized void init(Context context) {
        if (context == null) return;
        sfxDir = new File(context.getFilesDir(), "pokez_sfx");
        if (pool != null) {
            preloadAvailable();
            return;
        }
        AudioAttributes attrs = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_GAME)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build();
        pool = new SoundPool.Builder()
                .setMaxStreams(4)
                .setAudioAttributes(attrs)
                .build();
        pool.setOnLoadCompleteListener((sp, sampleId, status) -> {
            synchronized (PokeZSfx.class) {
                for (int i = 0; i < soundIds.length; i++) {
                    if (soundIds[i] == sampleId) {
                        if (status == 0) {
                            loaded[i] = true;
                            if (pendingPlay[i] > 0) {
                                pendingPlay[i] = 0;
                                playNow(i);
                            }
                        } else {
                            soundIds[i] = 0;
                            loaded[i] = false;
                            pendingPlay[i] = 0;
                        }
                        break;
                    }
                }
            }
        });
        preloadAvailable();
    }

    public static synchronized void release() {
        if (pool != null) {
            try {
                pool.release();
            } catch (Exception e) {
                Log.w(TAG, "SoundPool release failed", e);
            }
            pool = null;
        }
        for (int i = 0; i < soundIds.length; i++) {
            soundIds[i] = 0;
            loaded[i] = false;
            pendingPlay[i] = 0;
        }
    }

    private static void preloadAvailable() {
        if (pool == null || sfxDir == null) return;
        for (int i = 0; i < FILENAMES.length; i++) {
            if (soundIds[i] != 0) continue;
            File f = new File(sfxDir, FILENAMES[i]);
            if (f.isFile() && f.length() > 44) {
                try {
                    soundIds[i] = pool.load(f.getAbsolutePath(), 1);
                } catch (Exception e) {
                    Log.w(TAG, "Failed to load " + f.getName(), e);
                }
            }
        }
    }

    private static float effectiveVolume() {
        float gain = 1.0f;
        try {
            gain = Game.nativeAudioGain();
        } catch (UnsatisfiedLinkError ignored) {
            gain = 1.0f;
        }
        if (Float.isNaN(gain) || gain <= 0.001f) return 0.0f;
        return Math.min(1.0f, Math.max(0.0f, gain)) * 0.85f;
    }

    private static void playNow(int idx) {
        if (pool == null || !loaded[idx] || soundIds[idx] == 0) return;
        float vol = effectiveVolume();
        if (vol <= 0.001f) return;
        try {
            pool.play(soundIds[idx], vol, vol, 1, 0, 1.0f);
        } catch (Exception e) {
            Log.w(TAG, "SoundPool play failed", e);
        }
    }

    private static synchronized void play(int idx) {
        if (pool == null) return;
        float vol = effectiveVolume();
        if (vol <= 0.001f) return;
        if (soundIds[idx] == 0) {
            preloadAvailable();
            if (soundIds[idx] != 0 && !loaded[idx]) {
                pendingPlay[idx] = 1;
            }
            return;
        }
        if (!loaded[idx]) {
            pendingPlay[idx] = 1;
            return;
        }
        playNow(idx);
    }

    public static void playDecide() { play(IDX_DECIDE); }
    public static void playDecide2() { play(IDX_DECIDE2); }
    public static void playCancel() { play(IDX_CANCEL); }
    public static void playSelect() { play(IDX_SELECT); }
    public static void playOpen() { play(IDX_OPEN); }
    public static void playClose() { play(IDX_CLOSE); }
    public static void playBeep() { play(IDX_BEEP); }

    public static void playForLabel(String label) {
        if (label == null) {
            playDecide();
            return;
        }
        String s = label.toLowerCase(java.util.Locale.ROOT);
        if (s.contains("cancel") || s.contains("back") || s.contains("close")
                || s.contains("quit") || s.contains("exit") || s.equals("no")
                || s.contains("✕") || s.contains("←")) {
            playCancel();
        } else if (s.contains("prev") || s.contains("next") || s.contains("sort")
                || s.contains("filter") || s.contains("tab")) {
            playSelect();
        } else {
            playDecide();
        }
    }
}
