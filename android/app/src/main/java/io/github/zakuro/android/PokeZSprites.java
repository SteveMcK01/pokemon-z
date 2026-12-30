package io.github.zakuro.android;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RadialGradient;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.graphics.drawable.BitmapDrawable;
import android.graphics.drawable.GradientDrawable;
import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.os.Handler;
import android.os.Looper;
import android.util.LruCache;
import android.view.View;
import android.widget.ImageView;
import android.widget.Toast;
import java.io.File;
import java.util.Collections;
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * BYOD in-game sprite cache (a/0/9/3 Pokemon mini-sprites + a/0/9/4 Item icons)
 * and 6-Stat Radar Hexagon widget for Screen 06 (Pokemon Summary).
 */
final class PokeZSprites {
    private static final int MAX_CACHE_ENTRIES = 256;
    private static final int MAX_MODEL_CACHE_ENTRIES = 64;
    private static final LruCache<Integer, Bitmap> POKEMON_CACHE = new LruCache<>(MAX_CACHE_ENTRIES);
    private static final LruCache<String, Bitmap> MODEL_CACHE = new LruCache<>(MAX_MODEL_CACHE_ENTRIES);
    private static final LruCache<String, Bitmap> TRAINER_PORTRAIT_CACHE = new LruCache<>(8);
    private static final LruCache<String, byte[]> CRY_CACHE = new LruCache<>(16);
    private static final LruCache<Integer, Bitmap> ITEM_CACHE = new LruCache<>(MAX_CACHE_ENTRIES);
    private static final Set<Integer> MISSING_MONS = Collections.synchronizedSet(new HashSet<>());
    private static final Set<String> MISSING_MODELS = Collections.synchronizedSet(new HashSet<>());
    private static final Set<Integer> MISSING_ITEMS = Collections.synchronizedSet(new HashSet<>());
    private static final java.util.WeakHashMap<ImageView, String> PENDING_MODEL_KEYS = new java.util.WeakHashMap<>();
    private static final ExecutorService LOADER = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "pokez-sprite-decode");
        t.setDaemon(true);
        return t;
    });
    private static final ExecutorService MODEL_LOADER = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "pokez-model-render");
        t.setDaemon(true);
        return t;
    });
    private static final ExecutorService CRY_LOADER = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "pokez-cry-player");
        t.setDaemon(true);
        return t;
    });
    private static final Object CRY_LOCK = new Object();
    private static AudioTrack activeCryTrack;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private PokeZSprites() {}

    static void clearCache() {
        POKEMON_CACHE.evictAll();
        MODEL_CACHE.evictAll();
        TRAINER_PORTRAIT_CACHE.evictAll();
        CRY_CACHE.evictAll();
        ITEM_CACHE.evictAll();
        MISSING_MONS.clear();
        MISSING_MODELS.clear();
        MISSING_ITEMS.clear();
        synchronized (PENDING_MODEL_KEYS) {
            PENDING_MODEL_KEYS.clear();
        }
        synchronized (CRY_LOCK) {
            releaseActiveCryTrack();
        }
    }

    private static void releaseActiveCryTrack() {
        if (activeCryTrack != null) {
            try {
                if (activeCryTrack.getPlayState() == AudioTrack.PLAYSTATE_PLAYING) {
                    activeCryTrack.stop();
                }
            } catch (Exception ignored) {
            }
            try {
                activeCryTrack.release();
            } catch (Exception ignored) {
            }
            activeCryTrack = null;
        }
    }

    static void playPokemonCry(Context ctx, int speciesId, int form) {
        playPokemonCry(ctx, speciesId, form, true);
    }

    static void playPokemonCry(Context ctx, int speciesId, int form, boolean showMissingToast) {
        if (speciesId <= 0) return;
        final Context appCtx = ctx != null ? ctx.getApplicationContext() : null;
        final String key = speciesId + ":" + form;
        CRY_LOADER.execute(() -> {
            byte[] wav = CRY_CACHE.get(key);
            if (wav == null) {
                try {
                    wav = PokeZCompanion.nativePokemonCryWav(speciesId, form);
                } catch (UnsatisfiedLinkError e) {
                    wav = null;
                }
                if (wav != null && wav.length > 44) {
                    CRY_CACHE.put(key, wav);
                }
            }
            if (wav == null || wav.length <= 44) {
                if (showMissingToast && appCtx != null) {
                    MAIN.post(() -> Toast.makeText(appCtx, "Boot game to play Pokémon cries", Toast.LENGTH_SHORT).show());
                }
                return;
            }
            float gain = 1.0f;
            try {
                gain = Game.nativeAudioGain();
            } catch (UnsatisfiedLinkError ignored) {
                gain = 1.0f;
            }
            if (Float.isNaN(gain) || gain <= 0.001f) {
                return;
            }
            float vol = Math.min(1.0f, Math.max(0.0f, gain));
            int channels = (wav[22] & 0xFF) | ((wav[23] & 0xFF) << 8);
            int sampleRate = (wav[24] & 0xFF)
                    | ((wav[25] & 0xFF) << 8)
                    | ((wav[26] & 0xFF) << 16)
                    | ((wav[27] & 0xFF) << 24);
            if (channels < 1 || channels > 2 || sampleRate < 4000 || sampleRate > 96000) {
                return;
            }
            int pcmBytes = wav.length - 44;
            int chanMask = channels == 2 ? AudioFormat.CHANNEL_OUT_STEREO : AudioFormat.CHANNEL_OUT_MONO;
            int minBuf = AudioTrack.getMinBufferSize(sampleRate, chanMask, AudioFormat.ENCODING_PCM_16BIT);
            int bufSize = Math.max(pcmBytes, minBuf > 0 ? minBuf : pcmBytes);
            synchronized (CRY_LOCK) {
                releaseActiveCryTrack();
                try {
                    AudioTrack track = new AudioTrack.Builder()
                            .setAudioAttributes(new AudioAttributes.Builder()
                                    .setUsage(AudioAttributes.USAGE_GAME)
                                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                                    .build())
                            .setAudioFormat(new AudioFormat.Builder()
                                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                                    .setSampleRate(sampleRate)
                                    .setChannelMask(chanMask)
                                    .build())
                            .setTransferMode(AudioTrack.MODE_STATIC)
                            .setBufferSizeInBytes(bufSize)
                            .build();
                    if (bufSize > pcmBytes) {
                        byte[] padded = new byte[bufSize];
                        System.arraycopy(wav, 44, padded, 0, pcmBytes);
                        track.write(padded, 0, bufSize);
                    } else {
                        track.write(wav, 44, pcmBytes);
                    }
                    track.setVolume(vol);
                    track.play();
                    activeCryTrack = track;
                } catch (Exception e) {
                    android.util.Log.w("PokeZSprites", "Cry playback failed", e);
                }
            }
        });
    }

    static Bitmap pokemonModelBitmap(int speciesId, int form, boolean shiny, int sizePx, int yawDeg, int animTick) {
        return pokemonModelBitmap(speciesId, form, false, shiny, sizePx, yawDeg, animTick);
    }

    static Bitmap pokemonModelBitmap(
            int speciesId, int form, boolean female, boolean shiny, int sizePx, int yawDeg, int animTick) {
        if (speciesId <= 0) return null;
        String key = speciesId + ":" + form + ":" + (female ? 1 : 0) + ":" + (shiny ? 1 : 0) + ":" + sizePx + ":" + yawDeg;
        if (animTick == 0) {
            Bitmap cached = MODEL_CACHE.get(key);
            if (cached != null) return cached;
            if (MISSING_MODELS.contains(key)) return null;
        }
        int[] packed;
        try {
            packed = PokeZCompanion.nativePokemonModelArgb(speciesId, form, female, shiny, sizePx, yawDeg, animTick);
        } catch (UnsatisfiedLinkError e) {
            return null;
        }
        Bitmap bmp = decodePacked(packed);
        if (animTick == 0) {
            if (bmp != null) {
                MODEL_CACHE.put(key, bmp);
            } else {
                MISSING_MODELS.add(key);
            }
        }
        return bmp;
    }

    private static String trainerPortraitKey(String fashionJson, int widthPx, int heightPx, int yawDeg) {
        return (fashionJson != null ? fashionJson : "") + "|" + widthPx + "x" + heightPx + "|" + yawDeg;
    }

    static Bitmap cachedTrainerPortraitBitmap(String fashionJson, int widthPx, int heightPx, int yawDeg) {
        return TRAINER_PORTRAIT_CACHE.get(trainerPortraitKey(fashionJson, widthPx, heightPx, yawDeg));
    }

    static Bitmap trainerPortraitBitmap(
            Context ctx, String fashionJson, int widthPx, int heightPx, int yawDeg) {
        String safeJson = fashionJson != null ? fashionJson : "";
        String key = trainerPortraitKey(safeJson, widthPx, heightPx, yawDeg);
        Bitmap cached = TRAINER_PORTRAIT_CACHE.get(key);
        if (cached != null) return cached;
        int[] packed;
        try {
            packed = PokeZCompanion.nativeTrainerPortraitArgb(safeJson, widthPx, heightPx, yawDeg);
        } catch (UnsatisfiedLinkError e) {
            return null;
        }
        Bitmap bmp = decodePacked(packed);
        if (bmp != null) {
            TRAINER_PORTRAIT_CACHE.put(key, bmp);
            if (ctx != null) {
                File out = new File(ctx.getFilesDir(), "trainer_portrait_3d_full_v2.png");
                try (java.io.FileOutputStream fos = new java.io.FileOutputStream(out)) {
                    bmp.compress(Bitmap.CompressFormat.PNG, 100, fos);
                } catch (Exception ignored) {
                }
            }
        }
        return bmp;
    }

    static Bitmap cachedDiskTrainerPortraitBitmap(Context ctx) {
        if (ctx == null) return null;
        try {
            File f = new File(ctx.getFilesDir(), "trainer_portrait_3d_full_v2.png");
            if (!f.isFile()) return null;
            return BitmapFactory.decodeFile(f.getAbsolutePath());
        } catch (Exception ignored) {
            return null;
        }
    }

    static void postModelTask(Runnable task) {
        MODEL_LOADER.execute(task);
    }

    static void applyModelFrame(ImageView iv, Bitmap bmp) {
        if (bmp == null) return;
        synchronized (PENDING_MODEL_KEYS) {
            PENDING_MODEL_KEYS.remove(iv);
        }
        iv.setTag(null);
        applySmoothBitmap(iv, bmp);
    }

    static Bitmap pokemonBitmap(int speciesId) {
        if (speciesId <= 0) return null;
        Bitmap cached = POKEMON_CACHE.get(speciesId);
        if (cached != null) return cached;
        if (MISSING_MONS.contains(speciesId)) return null;
        int[] packed;
        try {
            packed = PokeZCompanion.nativePokemonSpriteArgb(speciesId);
        } catch (UnsatisfiedLinkError e) {
            return null;
        }
        Bitmap bmp = decodePacked(packed);
        if (bmp != null) {
            POKEMON_CACHE.put(speciesId, bmp);
        } else {
            MISSING_MONS.add(speciesId);
        }
        return bmp;
    }

    static Bitmap itemBitmap(int itemId) {
        if (itemId <= 0) return null;
        Bitmap cached = ITEM_CACHE.get(itemId);
        if (cached != null) return cached;
        if (MISSING_ITEMS.contains(itemId)) return null;
        int[] packed;
        try {
            packed = PokeZCompanion.nativeItemSpriteArgb(itemId);
        } catch (UnsatisfiedLinkError e) {
            return null;
        }
        Bitmap bmp = decodePacked(packed);
        if (bmp != null) {
            ITEM_CACHE.put(itemId, bmp);
        } else {
            MISSING_ITEMS.add(itemId);
        }
        return bmp;
    }

    private static Bitmap decodePacked(int[] packed) {
        if (packed == null || packed.length < 3) return null;
        int w = packed[0];
        int h = packed[1];
        if (w <= 0 || h <= 0 || packed.length < 2 + w * h) return null;
        return Bitmap.createBitmap(packed, 2, w, w, h, Bitmap.Config.ARGB_8888);
    }

    private static void applySpriteBitmap(ImageView iv, Bitmap bmp) {
        BitmapDrawable bd = new BitmapDrawable(iv.getResources(), bmp);
        bd.setFilterBitmap(false);
        bd.setAntiAlias(false);
        iv.setImageDrawable(bd);
        iv.setBackground(null);
    }

    private static void applySmoothBitmap(ImageView iv, Bitmap bmp) {
        BitmapDrawable bd = new BitmapDrawable(iv.getResources(), bmp);
        bd.setFilterBitmap(true);
        bd.setAntiAlias(true);
        iv.setImageDrawable(bd);
        iv.setBackground(null);
    }

    static ImageView pokemonModelView(
            Context ctx, int speciesId, int form, boolean shiny, int sizeDp, int yawDeg, int fallbackTint) {
        return pokemonModelView(ctx, speciesId, form, false, shiny, sizeDp, yawDeg, fallbackTint);
    }

    static ImageView pokemonModelView(
            Context ctx, int speciesId, int form, boolean female, boolean shiny, int sizeDp, int yawDeg, int fallbackTint) {
        float d = ctx.getResources().getDisplayMetrics().density;
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        int px = Math.round(sizeDp * d);
        iv.setLayoutParams(new android.widget.LinearLayout.LayoutParams(px, px));
        bindPokemonModel(iv, speciesId, form, female, shiny, px, yawDeg, fallbackTint);
        return iv;
    }

    static void bindPokemonModel(
            ImageView iv, int speciesId, int form, boolean shiny, int sizePx, int yawDeg, int fallbackTint) {
        bindPokemonModel(iv, speciesId, form, false, shiny, sizePx, yawDeg, fallbackTint);
    }

    static void bindPokemonModel(
            ImageView iv, int speciesId, int form, boolean female, boolean shiny, int sizePx, int yawDeg, int fallbackTint) {
        int renderPx = Math.max(96, Math.min(224, sizePx));
        if (speciesId <= 0) {
            synchronized (PENDING_MODEL_KEYS) {
                PENDING_MODEL_KEYS.remove(iv);
            }
            bindPokemonIcon(iv, 0, fallbackTint);
            return;
        }
        String key = speciesId + ":" + form + ":" + (female ? 1 : 0) + ":" + (shiny ? 1 : 0) + ":" + renderPx + ":" + yawDeg;
        synchronized (PENDING_MODEL_KEYS) {
            PENDING_MODEL_KEYS.put(iv, key);
        }
        Bitmap cached = MODEL_CACHE.get(key);
        if (cached != null) {
            iv.setTag(null);
            applySmoothBitmap(iv, cached);
            return;
        }
        // Instant 2D sprite or circular placeholder while 3D idle pose renders off-thread
        bindPokemonIcon(iv, speciesId, fallbackTint);
        if (MISSING_MODELS.contains(key)) return;
        MODEL_LOADER.execute(() -> {
            Bitmap bmp = pokemonModelBitmap(speciesId, form, female, shiny, renderPx, yawDeg, 0);
            if (bmp == null) return;
            MAIN.post(() -> {
                String activeKey;
                synchronized (PENDING_MODEL_KEYS) {
                    activeKey = PENDING_MODEL_KEYS.get(iv);
                }
                if (key.equals(activeKey)) {
                    iv.setTag(null);
                    applySmoothBitmap(iv, bmp);
                }
            });
        });
    }

    static ImageView pokemonIconView(Context ctx, int speciesId, int sizeDp, int fallbackTint) {
        float d = ctx.getResources().getDisplayMetrics().density;
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        int px = Math.round(sizeDp * d);
        iv.setLayoutParams(new android.widget.LinearLayout.LayoutParams(px, px));
        bindPokemonIcon(iv, speciesId, fallbackTint);
        return iv;
    }

    static void bindPokemonIcon(ImageView iv, int speciesId, int fallbackTint) {
        iv.setTag(speciesId);
        Bitmap cached = speciesId > 0 ? POKEMON_CACHE.get(speciesId) : null;
        if (cached != null) {
            applySpriteBitmap(iv, cached);
            return;
        }
        GradientDrawable placeholder = new GradientDrawable();
        placeholder.setShape(GradientDrawable.OVAL);
        placeholder.setColor((fallbackTint & 0x00FFFFFF) | 0x33000000);
        placeholder.setStroke(2, (fallbackTint & 0x00FFFFFF) | 0x88000000);
        iv.setImageDrawable(null);
        iv.setBackground(placeholder);

        if (speciesId <= 0 || MISSING_MONS.contains(speciesId)) return;
        LOADER.execute(() -> {
            Bitmap bmp = pokemonBitmap(speciesId);
            if (bmp == null) return;
            MAIN.post(() -> {
                Object tag = iv.getTag();
                if (tag instanceof Integer && (Integer) tag == speciesId) {
                    applySpriteBitmap(iv, bmp);
                }
            });
        });
    }

    static ImageView itemIconView(Context ctx, int itemId, int sizeDp) {
        float d = ctx.getResources().getDisplayMetrics().density;
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        int px = Math.round(sizeDp * d);
        iv.setLayoutParams(new android.widget.LinearLayout.LayoutParams(px, px));
        bindItemIcon(iv, itemId);
        return iv;
    }

    static ImageView pokeballIconView(Context ctx, int itemId, int sizeDp) {
        android.graphics.drawable.Drawable hd = PokeZTheme.optionalResDrawable(ctx, "pokeball_hd_" + itemId);
        if (hd != null) {
            float d = ctx.getResources().getDisplayMetrics().density;
            ImageView iv = new ImageView(ctx);
            iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
            int px = Math.round(sizeDp * d);
            iv.setLayoutParams(new android.widget.LinearLayout.LayoutParams(px, px));
            iv.setImageDrawable(hd);
            return iv;
        }
        return itemIconView(ctx, itemId, sizeDp);
    }

    static void bindItemIcon(ImageView iv, int itemId) {
        iv.setTag(itemId);
        Bitmap cached = itemId > 0 ? ITEM_CACHE.get(itemId) : null;
        if (cached != null) {
            applySpriteBitmap(iv, cached);
            return;
        }
        GradientDrawable placeholder = new GradientDrawable();
        placeholder.setCornerRadius(10f);
        placeholder.setColor(0x3338bdf8);
        placeholder.setStroke(2, 0x6638bdf8);
        iv.setImageDrawable(null);
        iv.setBackground(placeholder);

        if (itemId <= 0 || MISSING_ITEMS.contains(itemId)) return;
        LOADER.execute(() -> {
            Bitmap bmp = itemBitmap(itemId);
            if (bmp == null) return;
            MAIN.post(() -> {
                Object tag = iv.getTag();
                if (tag instanceof Integer && (Integer) tag == itemId) {
                    applySpriteBitmap(iv, bmp);
                }
            });
        });
    }

    /**
     * 6-Axis Kalos Hexagon Radar Chart for [HP, Atk, Def, Sp.Atk, Sp.Def, Speed].
     */
    static final class StatRadarView extends View {
        private static final String[] AXES = {"HP", "Atk", "Def", "SpA", "SpD", "Spe"};
        private final Paint outerRingPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint ringBgPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint ringPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint spokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint dotGlowPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint dotPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint labelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint valuePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();

        private int[] values = {60, 60, 60, 60, 60, 60};
        private int maxScale = 160;
        private int accentColor = 0xff38bdf8;
        private int naturePlusIdx = -1;
        private int natureMinusIdx = -1;

        StatRadarView(Context ctx) {
            super(ctx);
            float d = ctx.getResources().getDisplayMetrics().density;
            ringBgPaint.setStyle(Paint.Style.FILL);
            ringBgPaint.setColor(0x280f172a);

            outerRingPaint.setStyle(Paint.Style.STROKE);
            outerRingPaint.setColor(0x6660a5fa);
            outerRingPaint.setStrokeWidth(Math.max(1.2f, 1.4f * d));

            ringPaint.setStyle(Paint.Style.STROKE);
            ringPaint.setColor(0x2e94a3b8);
            ringPaint.setStrokeWidth(Math.max(1f, d));

            spokePaint.setStyle(Paint.Style.STROKE);
            spokePaint.setColor(0x28cbd5e1);
            spokePaint.setStrokeWidth(Math.max(1f, d * 0.8f));

            fillPaint.setStyle(Paint.Style.FILL);
            strokePaint.setStyle(Paint.Style.STROKE);
            strokePaint.setStrokeWidth(Math.max(2f, d * 2.0f));

            dotGlowPaint.setStyle(Paint.Style.FILL);
            dotGlowPaint.setColor(0x5538bdf8);

            dotPaint.setStyle(Paint.Style.FILL);

            Typeface tf = PokeZTheme.font(ctx, 800);
            labelPaint.setColor(0xff7dd3fc);
            labelPaint.setTextSize(12.5f * d);
            labelPaint.setTypeface(tf != null ? tf : Typeface.DEFAULT_BOLD);
            labelPaint.setTextAlign(Paint.Align.CENTER);

            valuePaint.setColor(0xfff8fafc);
            valuePaint.setTextSize(14.5f * d);
            valuePaint.setTypeface(tf != null ? tf : Typeface.DEFAULT_BOLD);
            valuePaint.setFontFeatureSettings("tnum");
            valuePaint.setTextAlign(Paint.Align.CENTER);
        }

        void setStats(int[] stats6, int maxScaleValue, int accentArgb) {
            setStats(stats6, maxScaleValue, accentArgb, -1);
        }

        void setStats(int[] stats6, int maxScaleValue, int accentArgb, int natureId) {
            if (stats6 != null && stats6.length >= 6) {
                // Input order is Pokédex/PK6 [HP(0),Atk(1),Def(2),Spe(3),SpA(4),SpD(5)] -> display clockwise:
                // 0=HP, 1=Attack, 2=Defense, 3=Speed, 4=Sp. Def, 5=Sp. Atk
                this.values = new int[]{
                    stats6[0], stats6[1], stats6[2], stats6[3], stats6[5], stats6[4]
                };
            }
            this.naturePlusIdx = -1;
            this.natureMinusIdx = -1;
            if (natureId >= 0 && natureId < 25) {
                int up = natureId / 5;
                int down = natureId % 5;
                if (up != down) {
                    // Nature indices: 0=Atk, 1=Def, 2=Spe, 3=SpA, 4=SpD -> axis indices [1, 2, 3, 5, 4]
                    int[] axisMap = {1, 2, 3, 5, 4};
                    this.naturePlusIdx = axisMap[up];
                    this.natureMinusIdx = axisMap[down];
                }
            }
            this.maxScale = Math.max(31, maxScaleValue);
            this.accentColor = accentArgb;
            fillPaint.setColor((accentArgb & 0x00FFFFFF) | 0x55000000);
            strokePaint.setColor(accentArgb | 0xFF000000);
            dotPaint.setColor(0xffffffff);
            dotGlowPaint.setColor((accentArgb & 0x00FFFFFF) | 0x66000000);
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            super.onDraw(canvas);
            int w = getWidth();
            int h = getHeight();
            if (w <= 0 || h <= 0) return;

            float d = getResources().getDisplayMetrics().density;
            float cx = w * 0.5f;
            float cy = h * 0.5f;
            float maxRx = Math.max(24f * d, w * 0.5f - 54f * d);
            float maxRy = Math.max(24f * d, h * 0.5f - 36f * d);
            float radius = Math.min(maxRx, maxRy);

            // Translucent dark backdrop hex inside outer ring + 4 concentric hexagonal rings
            for (int ring = 4; ring >= 1; ring--) {
                float r = radius * (ring / 4f);
                path.reset();
                for (int i = 0; i < 6; i++) {
                    double ang = -Math.PI * 0.5 + i * (Math.PI / 3.0);
                    float x = cx + (float) Math.cos(ang) * r;
                    float y = cy + (float) Math.sin(ang) * r;
                    if (i == 0) path.moveTo(x, y);
                    else path.lineTo(x, y);
                }
                path.close();
                if (ring == 4) {
                    canvas.drawPath(path, ringBgPaint);
                    canvas.drawPath(path, outerRingPaint);
                } else {
                    canvas.drawPath(path, ringPaint);
                }
            }

            // Spokes + Full Stat Names & Tabular Values (with Nature ↑ / ↓ highlight)
            String[] labels = {"HP", "Attack", "Defense", "Speed", "Sp. Def", "Sp. Atk"};
            for (int i = 0; i < 6; i++) {
                double ang = -Math.PI * 0.5 + i * (Math.PI / 3.0);
                float cos = (float) Math.cos(ang);
                float sin = (float) Math.sin(ang);
                canvas.drawLine(cx, cy, cx + cos * radius, cy + sin * radius, spokePaint);

                float dist = radius + (i == 0 || i == 3 ? 22f : 30f) * d;
                float lx = cx + cos * dist;
                float ly = cy + sin * dist;
                String lbl = labels[i];
                if (i == naturePlusIdx) {
                    labelPaint.setColor(0xff4ade80);
                    lbl = lbl + " ↑";
                } else if (i == natureMinusIdx) {
                    labelPaint.setColor(0xfff87171);
                    lbl = lbl + " ↓";
                } else {
                    labelPaint.setColor(0xff7dd3fc);
                }
                canvas.drawText(lbl, lx, ly - 2f * d, labelPaint);
                canvas.drawText(String.format(Locale.ROOT, "%d", values[i]), lx, ly + 12f * d, valuePaint);
            }

            // Stat polygon
            path.reset();
            float[] px = new float[6];
            float[] py = new float[6];
            for (int i = 0; i < 6; i++) {
                double ang = -Math.PI * 0.5 + i * (Math.PI / 3.0);
                float frac = Math.max(0.10f, Math.min(1.0f, values[i] / (float) maxScale));
                px[i] = cx + (float) Math.cos(ang) * radius * frac;
                py[i] = cy + (float) Math.sin(ang) * radius * frac;
                if (i == 0) path.moveTo(px[i], py[i]);
                else path.lineTo(px[i], py[i]);
            }
            path.close();
            fillPaint.setShader(new RadialGradient(cx, cy, Math.max(1f, radius),
                    0x8838bdf8, 0x440284c7, Shader.TileMode.CLAMP));
            canvas.drawPath(path, fillPaint);
            fillPaint.setShader(null);
            canvas.drawPath(path, strokePaint);

            for (int i = 0; i < 6; i++) {
                canvas.drawCircle(px[i], py[i], 5.6f * d, dotGlowPaint);
                canvas.drawCircle(px[i], py[i], 3.2f * d, dotPaint);
            }
        }
    }
}
