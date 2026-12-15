package io.github.zakuro.android;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorFilter;
import android.graphics.ColorMatrix;
import android.graphics.ColorMatrixColorFilter;
import android.graphics.LinearGradient;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.RadialGradient;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.LayerDrawable;
import android.graphics.drawable.StateListDrawable;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.animation.DecelerateInterpolator;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Switch;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.WeakHashMap;

/**
 * Pure-Android Canvas/GradientDrawable visual theme & crisp vector icon kit for Pokémon Z.
 * Zero external or AI-generated image assets required: renders glossy Kalos glass panels,
 * metallic buttons, vector icons, 8 Kalos Gym Badges, and a stylized Kalos Habitat Map.
 */
final class PokeZTheme {
    static final int BG_CANVAS = 0xff08101e;
    static final int BG_PANEL_TOP = 0xff142544;
    static final int BG_PANEL_BOT = 0xff0b1629;
    static final int BG_CARD_TOP = 0xff1b3158;
    static final int BG_CARD_BOT = 0xff11213d;
    static final int STROKE_METALLIC = 0xff3b598a;
    static final int STROKE_SUBTLE = 0xff28426e;
    static final int KALOS_NAVY = 0xff162d54;
    static final int KALOS_BLUE = 0xff2563eb;
    static final int KALOS_CYAN = 0xff38bdf8;
    static final int KALOS_GOLD = 0xffeab308;
    static final int CAUGHT_GREEN = 0xff16a34a;
    static final int SEEN_AMBER = 0xffd97706;

    // Vector icon IDs
    static final int ICON_POKEDEX = 1;
    static final int ICON_POKEBALL = 2;
    static final int ICON_UNCAUGHT_RING = 3;
    static final int ICON_BAG = 4;
    static final int ICON_TRAINER_CARD = 5;
    static final int ICON_SAVE = 6;
    static final int ICON_AMIE = 7;
    static final int ICON_SUPER_TRAINING = 8;
    static final int ICON_PSS = 9;
    static final int ICON_SETTINGS = 10;
    static final int ICON_EYE = 11;
    static final int ICON_EYE_OFF = 12;
    static final int ICON_MEGA = 13;
    static final int ICON_GRASS = 14;
    static final int ICON_FLOWERS = 15;
    static final int ICON_WATER = 16;
    static final int ICON_CAVE = 17;
    static final int ICON_BAG_LARGE = 18;
    static final int ICON_SWORDS = 19;
    static final int ICON_RUN = 20;
    static final int ICON_MAP_PIN = 21;
    static final int ICON_RIBBON = 22;
    static final int ICON_SWAP = 23;
    static final int ICON_SHINY = 24;
    static final int ICON_CRY = 25;
    static final int ICON_CAMERA = 26;
    static final int ICON_CLAPPER = 27;
    static final int ICON_RADAR = 28;
    static final int ICON_HANGER = 29;

    private static final Map<String, Bitmap> RES_BMP_CACHE = new HashMap<>();
    private static final Set<String> RES_BMP_MISSING = new HashSet<>();
    private static final Set<View> INTERACTIVE_VIEWS =
            Collections.synchronizedSet(Collections.newSetFromMap(new WeakHashMap<>()));
    private static volatile boolean FONTS_INIT = false;
    private static Typeface FONT_MEDIUM = null;
    private static Typeface FONT_BOLD = null;
    private static Typeface FONT_EXTRABOLD = null;

    interface ChoiceCallback {
        void onPick(int index);
    }

    private PokeZTheme() {}

    static boolean isLargeFoldScreen(Context ctx) {
        return ctx != null && ctx.getResources().getConfiguration().smallestScreenWidthDp >= 580;
    }

    static Typeface font(Context ctx, int weight) {
        if (!FONTS_INIT && ctx != null) {
            synchronized (PokeZTheme.class) {
                if (!FONTS_INIT) {
                    try {
                        FONT_MEDIUM = new Typeface.Builder(ctx.getAssets(), "fonts/Nunito-Variable.ttf")
                                .setFontVariationSettings("'wght' 600")
                                .build();
                        FONT_BOLD = new Typeface.Builder(ctx.getAssets(), "fonts/Nunito-Variable.ttf")
                                .setFontVariationSettings("'wght' 750")
                                .build();
                        FONT_EXTRABOLD = new Typeface.Builder(ctx.getAssets(), "fonts/Nunito-Variable.ttf")
                                .setFontVariationSettings("'wght' 850")
                                .build();
                    } catch (Throwable ignored) {
                        FONT_MEDIUM = null;
                        FONT_BOLD = null;
                        FONT_EXTRABOLD = null;
                    }
                    FONTS_INIT = true;
                }
            }
        }
        if (weight >= 800 && FONT_EXTRABOLD != null) return FONT_EXTRABOLD;
        if (weight >= 700 && FONT_BOLD != null) return FONT_BOLD;
        if (FONT_MEDIUM != null) return FONT_MEDIUM;
        return weight >= 700 ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT;
    }

    static float scaleSp(Context ctx, float baseSp) {
        if (baseSp < 8f) return baseSp;
        if (isLargeFoldScreen(ctx)) {
            if (baseSp <= 11.5f) return Math.max(11.5f, baseSp * 1.18f);
            if (baseSp <= 15.0f) return baseSp * 1.12f;
            return baseSp * 1.05f;
        }
        return Math.max(10.5f, baseSp);
    }

    static void applyFont(Context ctx, TextView tv, float sp, boolean bold) {
        if (tv == null) return;
        float scaled = scaleSp(ctx, sp);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, scaled);
        int w = bold ? (scaled >= 16f ? 850 : 750) : 600;
        tv.setTypeface(font(ctx, w));
        tv.setFontFeatureSettings("tnum");
    }

    static void applyTextShadow(Context ctx, TextView tv) {
        if (ctx == null || tv == null) return;
        float d = ctx.getResources().getDisplayMetrics().density;
        tv.setShadowLayer(Math.max(1.5f, 1.5f * d), 0f, Math.max(1f, 1.0f * d), 0xb8040914);
    }

    static void applyTreeFont(Context ctx, View root) {
        if (ctx == null || root == null) return;
        if (root instanceof TextView) {
            TextView tv = (TextView) root;
            Typeface cur = tv.getTypeface();
            boolean bold = cur != null && cur.isBold();
            boolean italic = cur != null && cur.isItalic();
            float dens = Math.max(1f, ctx.getResources().getDisplayMetrics().scaledDensity);
            float sp = tv.getTextSize() / dens;
            Typeface target = font(ctx, bold ? (sp >= 15f ? 850 : 750) : 600);
            if (italic) {
                target = Typeface.create(target, Typeface.ITALIC);
            }
            tv.setTypeface(target);
            tv.setFontFeatureSettings("tnum");
        } else if (root instanceof ViewGroup) {
            ViewGroup vg = (ViewGroup) root;
            for (int i = 0; i < vg.getChildCount(); i++) {
                applyTreeFont(ctx, vg.getChildAt(i));
            }
        }
    }

    static <T extends View> T makeInteractive(T v) {
        if (v == null || v instanceof EditText || v instanceof SeekBar || v instanceof Switch) {
            return v;
        }
        if (!INTERACTIVE_VIEWS.add(v)) {
            return v;
        }
        v.setOnTouchListener((view, ev) -> {
            if (!view.isEnabled()) return false;
            int action = ev.getActionMasked();
            if (action == MotionEvent.ACTION_DOWN) {
                view.animate().cancel();
                view.animate().scaleX(0.96f).scaleY(0.96f).alpha(0.90f).setDuration(60).start();
                try {
                    view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY);
                } catch (Throwable ignored) {
                }
            } else if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                view.animate().cancel();
                view.animate().scaleX(1f).scaleY(1f).alpha(1f).setDuration(110).start();
            }
            return false;
        });
        return v;
    }

    static void makeClickablesInteractive(View root) {
        if (root == null || root instanceof EditText || root instanceof SeekBar || root instanceof Switch) {
            return;
        }
        if (root.hasOnClickListeners()) {
            makeInteractive(root);
        }
        if (root instanceof ViewGroup) {
            ViewGroup vg = (ViewGroup) root;
            for (int i = 0; i < vg.getChildCount(); i++) {
                makeClickablesInteractive(vg.getChildAt(i));
            }
        }
    }

    static void animateDialogEnter(View v) {
        if (v == null) return;
        v.setAlpha(0f);
        v.setScaleX(0.97f);
        v.setScaleY(0.97f);
        v.animate()
                .alpha(1f)
                .scaleX(1f)
                .scaleY(1f)
                .setDuration(140)
                .setInterpolator(new DecelerateInterpolator())
                .start();
    }

    static void animateDrawerSlideIn(View v) {
        if (v == null || v.getContext() == null) return;
        v.setAlpha(0f);
        v.setTranslationX(dp(v.getContext(), 64));
        v.animate()
                .alpha(1f)
                .translationX(0f)
                .setDuration(150)
                .setInterpolator(new DecelerateInterpolator())
                .start();
    }

    static Drawable kalosBackdrop(Context ctx, int topColor, int botColor, int accentColor) {
        return new KalosBackdropDrawable(ctx.getResources().getDisplayMetrics().density, topColor, botColor, accentColor);
    }

    static void styleKalosSwitch(Context ctx, Switch sw) {
        if (ctx == null || sw == null) return;
        float d = ctx.getResources().getDisplayMetrics().density;
        int trackW = Math.round(44 * d);
        int trackH = Math.round(24 * d);
        int thumbSz = Math.round(20 * d);

        GradientDrawable trackOn = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xff0ea5e9, 0xff0284c7});
        trackOn.setCornerRadius(trackH * 0.5f);
        trackOn.setStroke(Math.max(1, Math.round(1.2f * d)), 0xff7dd3fc);
        trackOn.setSize(trackW, trackH);

        GradientDrawable trackOff = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xff1e293b, 0xff0f172a});
        trackOff.setCornerRadius(trackH * 0.5f);
        trackOff.setStroke(Math.max(1, Math.round(1.2f * d)), 0xff475569);
        trackOff.setSize(trackW, trackH);

        StateListDrawable track = new StateListDrawable();
        track.addState(new int[]{android.R.attr.state_checked}, trackOn);
        track.addState(new int[]{}, trackOff);

        GradientDrawable thumbOn = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xffffffff, 0xffe0f2fe});
        thumbOn.setShape(GradientDrawable.OVAL);
        thumbOn.setStroke(Math.max(1, Math.round(1.4f * d)), 0xff38bdf8);
        thumbOn.setSize(thumbSz, thumbSz);

        GradientDrawable thumbOff = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xffcbd5e1, 0xff94a3b8});
        thumbOff.setShape(GradientDrawable.OVAL);
        thumbOff.setStroke(Math.max(1, Math.round(1f * d)), 0xff475569);
        thumbOff.setSize(thumbSz, thumbSz);

        StateListDrawable thumb = new StateListDrawable();
        thumb.addState(new int[]{android.R.attr.state_checked}, thumbOn);
        thumb.addState(new int[]{}, thumbOff);

        sw.setTrackDrawable(track);
        sw.setThumbDrawable(thumb);
        sw.setShowText(false);
    }

    static Dialog showKalosChoiceDialog(
            Activity activity, String title, String subtitle, String[] items, int checkedIndex, ChoiceCallback onPick) {
        Dialog dlg = new Dialog(activity);
        dlg.requestWindowFeature(Window.FEATURE_NO_TITLE);

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(activity, 18), dp(activity, 16), dp(activity, 18), dp(activity, 14));
        root.setBackground(glassPanel(activity, 0xf6132544, 0xfa091426, 0x9938bdf8, 1, 14));

        TextView titleTv = new TextView(activity);
        titleTv.setText(title);
        titleTv.setTextColor(0xfff8fafc);
        applyFont(activity, titleTv, 16f, true);
        applyTextShadow(activity, titleTv);
        root.addView(titleTv);

        if (subtitle != null && !subtitle.isEmpty()) {
            TextView subTv = new TextView(activity);
            subTv.setText(subtitle);
            subTv.setTextColor(0xff93c5fd);
            applyFont(activity, subTv, 12f, false);
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, -2);
            slp.topMargin = dp(activity, 2);
            root.addView(subTv, slp);
        }

        ScrollView scroll = new ScrollView(activity);
        scroll.setVerticalFadingEdgeEnabled(true);
        LinearLayout listCol = new LinearLayout(activity);
        listCol.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(listCol);

        for (int i = 0; i < items.length; i++) {
            final int idx = i;
            boolean active = (i == checkedIndex);
            TextView row = new TextView(activity);
            row.setText(active ? "✓  " + items[i] : items[i]);
            row.setTextColor(active ? 0xffffffff : 0xffe2e8f0);
            applyFont(activity, row, 13.5f, active);
            if (active) applyTextShadow(activity, row);
            row.setPadding(dp(activity, 12), dp(activity, 10), dp(activity, 12), dp(activity, 10));
            row.setBackground(active
                    ? glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff7dd3fc, 9)
                    : glossButton(activity, 0xff182e52, 0xff11213d, 0x66475569, 9));
            makeInteractive(row);
            row.setOnClickListener(v -> {
                dlg.dismiss();
                if (onPick != null) onPick.onPick(idx);
            });
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.bottomMargin = dp(activity, 6);
            listCol.addView(row, rlp);
        }

        int maxH = Math.round(activity.getResources().getDisplayMetrics().heightPixels * 0.58f);
        LinearLayout.LayoutParams scLp = new LinearLayout.LayoutParams(-1, items.length > 8 ? maxH : -2);
        scLp.topMargin = dp(activity, 12);
        root.addView(scroll, scLp);

        TextView cancelBtn = new TextView(activity);
        cancelBtn.setText("CANCEL");
        cancelBtn.setTextColor(0xffe2e8f0);
        cancelBtn.setGravity(Gravity.CENTER);
        applyFont(activity, cancelBtn, 12.5f, true);
        applyTextShadow(activity, cancelBtn);
        cancelBtn.setPadding(dp(activity, 14), dp(activity, 9), dp(activity, 14), dp(activity, 9));
        cancelBtn.setBackground(glossButton(activity, 0xff334155, 0xff1e293b, 0xff64748b, 9));
        makeInteractive(cancelBtn);
        cancelBtn.setOnClickListener(v -> dlg.dismiss());
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(activity, 8);
        root.addView(cancelBtn, clp);

        dlg.setContentView(root);
        Window w = dlg.getWindow();
        if (w != null) {
            w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            int dlgW = Math.min(dp(activity, 460), Math.round(activity.getResources().getDisplayMetrics().widthPixels * 0.88f));
            w.setLayout(dlgW, ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        dlg.show();
        animateDialogEnter(root);
        return dlg;
    }

    static Drawable optionalResDrawable(Context ctx, String name) {
        if (ctx == null || name == null || name.isEmpty()) return null;
        int id = ctx.getResources().getIdentifier(name, "drawable", ctx.getPackageName());
        if (id == 0) return null;
        try {
            return ctx.getDrawable(id);
        } catch (RuntimeException ignored) {
            return null;
        }
    }

    static Bitmap optionalResBitmap(Context ctx, String name) {
        if (ctx == null || name == null || name.isEmpty()) return null;
        Bitmap cached = RES_BMP_CACHE.get(name);
        if (cached != null) return cached;
        if (RES_BMP_MISSING.contains(name)) return null;
        int id = ctx.getResources().getIdentifier(name, "drawable", ctx.getPackageName());
        if (id == 0) {
            RES_BMP_MISSING.add(name);
            return null;
        }
        try {
            Bitmap bmp = BitmapFactory.decodeResource(ctx.getResources(), id);
            if (bmp != null) {
                RES_BMP_CACHE.put(name, bmp);
                return bmp;
            }
        } catch (RuntimeException ignored) {
        }
        RES_BMP_MISSING.add(name);
        return null;
    }

    static int dp(Context ctx, float v) {
        return Math.round(v * ctx.getResources().getDisplayMetrics().density);
    }

    static Drawable glassPanel(Context ctx, int topColor, int botColor, int strokeColor, int strokeDp, int radiusDp) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{topColor, botColor});
        d.setCornerRadius(dp(ctx, radiusDp));
        if (strokeDp > 0) {
            d.setStroke(dp(ctx, strokeDp), strokeColor);
        }
        if (radiusDp < 6) {
            return d;
        }
        GradientDrawable sheen = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x1effffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, Math.max(1, radiusDp - 1)));
        LayerDrawable ld = new LayerDrawable(new Drawable[]{d, sheen});
        int ins = Math.max(1, dp(ctx, Math.max(1, strokeDp)));
        ld.setLayerInset(1, ins, ins, ins, dp(ctx, 18));
        return ld;
    }

    static Drawable glossButton(Context ctx, int brightTop, int darkBot, int strokeColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{brightTop, darkBot});
        d.setCornerRadius(dp(ctx, radiusDp));
        d.setStroke(Math.max(1, dp(ctx, 1.1f)), strokeColor);
        GradientDrawable sheen = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x38ffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, Math.max(1, radiusDp - 1)));
        LayerDrawable ld = new LayerDrawable(new Drawable[]{d, sheen});
        int ins = Math.max(1, dp(ctx, 1));
        ld.setLayerInset(1, ins, ins, ins, dp(ctx, 12));
        return ld;
    }

    static GradientDrawable lightBevelButton(Context ctx, int topColor, int botColor, int strokeColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{topColor, botColor});
        d.setCornerRadius(dp(ctx, radiusDp));
        d.setStroke(Math.max(2, Math.round(1.5f * ctx.getResources().getDisplayMetrics().density)), strokeColor);
        return d;
    }

    static Drawable bagPocketTab(Context ctx, boolean selected) {
        return new BagPocketTabDrawable(ctx.getResources().getDisplayMetrics().density, selected);
    }

    static GradientDrawable classicMenuCard(Context ctx, int accentColor) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xffffffff, 0xffe8eef6});
        d.setCornerRadius(dp(ctx, 10));
        d.setStroke(dp(ctx, 1.5f), 0xffcbd5e1);
        return d;
    }

    static GradientDrawable frostedLightCard(Context ctx, int radiusDp) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xf5f8fafc, 0xf5e2e8f0});
        d.setCornerRadius(dp(ctx, radiusDp));
        d.setStroke(dp(ctx, 1), 0xffcbd5e1);
        return d;
    }

    static GradientDrawable recessedSlot(Context ctx, int radiusDp) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x880b1528, 0x88070f1e});
        d.setCornerRadius(dp(ctx, radiusDp));
        d.setStroke(dp(ctx, 1), 0xff223659);
        return d;
    }

    static int minExpForLevel(int growthRate, int level) {
        long l = Math.max(1, Math.min(100, level));
        if (l <= 1) return 0;
        long n3 = l * l * l;
        long exp;
        switch (growthRate) {
            case 1: // Erratic
                if (l < 50) exp = (n3 * (100 - l)) / 50;
                else if (l < 68) exp = (n3 * (150 - l)) / 100;
                else if (l < 98) exp = (n3 * ((1911 - 10 * l) / 3)) / 500;
                else exp = (n3 * (160 - l)) / 100;
                break;
            case 2: // Fluctuating
                if (l < 15) exp = (n3 * (((l + 1) / 3) + 24)) / 50;
                else if (l < 36) exp = (n3 * (l + 14)) / 50;
                else exp = (n3 * ((l / 2) + 32)) / 50;
                break;
            case 3: // Medium Slow
                exp = (6 * n3) / 5 - 15 * l * l + 100 * l - 140;
                break;
            case 4: // Fast
                exp = (4 * n3) / 5;
                break;
            case 5: // Slow
                exp = (5 * n3) / 4;
                break;
            default: // 0: Medium Fast
                exp = n3;
                break;
        }
        return (int) Math.max(0L, exp);
    }

    static float computeExpFraction(int level, int exp, int growthRate) {
        if (level >= 100) return 1f;
        int lv = Math.max(1, level);
        int curMin = minExpForLevel(growthRate, lv);
        int nextMin = minExpForLevel(growthRate, lv + 1);
        int span = Math.max(1, nextMin - curMin);
        return Math.max(0f, Math.min(1f, (exp - curMin) / (float) span));
    }

    static int mixColor(int c1, int c2, float t) {
        float inv = 1f - t;
        int r = Math.round(Color.red(c1) * inv + Color.red(c2) * t);
        int g = Math.round(Color.green(c1) * inv + Color.green(c2) * t);
        int b = Math.round(Color.blue(c1) * inv + Color.blue(c2) * t);
        return Color.argb(Color.alpha(c1), r, g, b);
    }

    static Drawable battleMoveCard(Context ctx, int typeColor) {
        int topC = (mixColor(typeColor, 0xffffffff, 0.24f) & 0x00FFFFFF) | 0xf2000000;
        int midC = (typeColor & 0x00FFFFFF) | 0xf4000000;
        int botC = (mixColor(typeColor, 0xff08101e, 0.36f) & 0x00FFFFFF) | 0xf8000000;
        int strokeC = (mixColor(typeColor, 0xffffffff, 0.72f) & 0x00FFFFFF) | 0xee000000;

        GradientDrawable base = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{topC, midC, botC});
        base.setCornerRadius(dp(ctx, 11));
        base.setStroke(Math.max(1, dp(ctx, 1.4f)), strokeC);

        GradientDrawable sheen = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x2cffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, 10));

        LayerDrawable ld = new LayerDrawable(new Drawable[]{base, sheen});
        int ins = Math.max(1, dp(ctx, 1));
        ld.setLayerInset(1, ins, ins, ins, dp(ctx, 14));
        return ld;
    }

    static Drawable battleLowerDeckBg(Context ctx) {
        GradientDrawable hairline = new GradientDrawable();
        hairline.setColor(0x667dd3fc);
        GradientDrawable navyBody = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xf40e1c32, 0xfc08111f});
        LayerDrawable ld = new LayerDrawable(new Drawable[]{hairline, navyBody});
        ld.setLayerInset(1, 0, Math.max(1, dp(ctx, 1)), 0, 0);
        return ld;
    }

    static Drawable battleGlossCmd(Context ctx, int topColor, int midColor, int botColor, int strokeColor, int radiusDp) {
        GradientDrawable base = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{topColor, midColor, botColor});
        base.setCornerRadius(dp(ctx, radiusDp));
        base.setStroke(Math.max(1, dp(ctx, 1.2f)), strokeColor);

        GradientDrawable sheen = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x36ffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, Math.max(1, radiusDp - 1)));

        LayerDrawable ld = new LayerDrawable(new Drawable[]{base, sheen});
        int ins = Math.max(1, dp(ctx, 1));
        ld.setLayerInset(1, ins, ins, ins, dp(ctx, 12));
        return ld;
    }

    static Drawable battlePillCmd(Context ctx, int topColor, int midColor, int botColor, int strokeColor) {
        GradientDrawable base = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{topColor, midColor, botColor});
        base.setCornerRadius(dp(ctx, 20));
        base.setStroke(Math.max(1, dp(ctx, 1.5f)), strokeColor);

        GradientDrawable sheen = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x44ffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, 19));

        LayerDrawable ld = new LayerDrawable(new Drawable[]{base, sheen});
        int ins = Math.max(1, dp(ctx, 1));
        ld.setLayerInset(1, ins, ins, ins, dp(ctx, 14));
        return ld;
    }

    static Drawable kalosSideDrawerBg(Context ctx) {
        GradientDrawable hairline = new GradientDrawable();
        hairline.setColor(0x667dd3fc);
        GradientDrawable navyBody = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xf20d1a30, 0xfa07101e});
        LayerDrawable ld = new LayerDrawable(new Drawable[]{hairline, navyBody});
        ld.setLayerInset(1, Math.max(1, dp(ctx, 1)), 0, 0, 0);
        return ld;
    }

    static Drawable kalosSideMenuBtn(Context ctx) {
        GradientDrawable base = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xeb2b589c, 0xeb1c3e73});
        base.setCornerRadius(dp(ctx, 10));
        base.setStroke(Math.max(1, dp(ctx, 1.2f)), 0x997dd3fc);

        GradientDrawable sheen = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x28ffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, 9));

        LayerDrawable ld = new LayerDrawable(new Drawable[]{base, sheen});
        int ins = Math.max(1, dp(ctx, 1));
        ld.setLayerInset(1, ins, ins, ins, dp(ctx, 16));
        return ld;
    }

    static GradientDrawable battleLightStatusPlate(Context ctx, int accentColor) {
        int strokeC = (mixColor(0xff334155, accentColor, 0.22f) & 0x00FFFFFF) | 0xcc000000;
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xeef8fafc, 0xeedce6f2});
        d.setCornerRadius(dp(ctx, 9));
        d.setStroke(Math.max(1, dp(ctx, 1.5f)), strokeC);
        return d;
    }

    static GradientDrawable battleCarouselPod(Context ctx) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xc812223d, 0xd4091426});
        d.setCornerRadius(dp(ctx, 13));
        d.setStroke(Math.max(1, dp(ctx, 1.2f)), 0xaa7dd3fc);
        return d;
    }

    static GradientDrawable battleCarouselTrack(Context ctx) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xcc1a3154, 0xd810203a});
        d.setCornerRadius(dp(ctx, 26));
        d.setStroke(Math.max(1, dp(ctx, 1.2f)), 0x887dd3fc);
        return d;
    }

    static GradientDrawable ballCircleArrowBg(Context ctx) {
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setColor(0xcc172b4a);
        d.setStroke(Math.max(1, dp(ctx, 1f)), 0x997dd3fc);
        return d;
    }

    static Drawable ballSpotlightBg(Context ctx) {
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setGradientType(GradientDrawable.RADIAL_GRADIENT);
        d.setColors(new int[]{0xdd7dd3fc, 0x661d4ed8, 0x220c1a33});
        d.setGradientRadius(dp(ctx, 27));
        d.setStroke(Math.max(1, dp(ctx, 1.8f)), 0xeeccf2ff);
        return d;
    }

    static GradientDrawable ballQtyPillBg(Context ctx) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(0xf5f8fafc);
        d.setCornerRadius(dp(ctx, 8));
        d.setStroke(Math.max(1, dp(ctx, 0.8f)), 0xff94a3b8);
        return d;
    }

    static GradientDrawable battleStatusPlate(Context ctx, int accentColor) {
        int strokeC = (mixColor(0xff4b73a8, accentColor, 0.35f) & 0x00FFFFFF) | 0xbb000000;
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xde132647, 0xde081224});
        d.setCornerRadius(dp(ctx, 10));
        d.setStroke(Math.max(1, dp(ctx, 1.2f)), strokeC);
        return d;
    }

    static GradientDrawable typePedestal(Context ctx, int typeColor) {
        int glow = (typeColor & 0x00FFFFFF) | 0x66000000;
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TL_BR,
                new int[]{glow, 0xff0c172e, 0xff08101f});
        d.setCornerRadius(dp(ctx, 14));
        d.setStroke(dp(ctx, 2), (typeColor & 0x00FFFFFF) | 0xcc000000);
        return d;
    }

    static GradientDrawable summaryHeroBackdrop(Context ctx, int typeColor) {
        int topGlow = mixColor(0xff1b5688, typeColor, 0.22f);
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{topGlow, 0xff133862, 0xff0b1d38});
        d.setCornerRadius(dp(ctx, 14));
        d.setStroke(Math.max(1, dp(ctx, 1.5f)), 0x9938bdf8);
        return d;
    }

    static Dialog createFullscreenDialog(Activity activity, View content, int bgColor) {
        applyTreeFont(activity, content);
        makeClickablesInteractive(content);
        Dialog d = new Dialog(activity, android.R.style.Theme_Black_NoTitleBar_Fullscreen);
        d.requestWindowFeature(Window.FEATURE_NO_TITLE);
        d.setContentView(content, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        applyFullscreenWindow(d.getWindow(), bgColor);
        return d;
    }

    static void applyFullscreenWindow(Window w, int bgColor) {
        if (w == null) return;
        w.setBackgroundDrawable(new ColorDrawable(bgColor));
        w.getDecorView().setPadding(0, 0, 0, 0);
        w.setLayout(WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.MATCH_PARENT);
        w.setDecorFitsSystemWindows(false);
        WindowManager.LayoutParams lp = w.getAttributes();
        lp.width = WindowManager.LayoutParams.MATCH_PARENT;
        lp.height = WindowManager.LayoutParams.MATCH_PARENT;
        lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        w.setAttributes(lp);
        WindowInsetsController ctrl = w.getInsetsController();
        if (ctrl != null) {
            ctrl.hide(WindowInsets.Type.systemBars());
            ctrl.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        }
    }

    static GradientDrawable progressBarTrack(Context ctx, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(0xff0b1322);
        d.setCornerRadius(dp(ctx, radiusDp));
        d.setStroke(dp(ctx, 1), 0xff283c5f);
        return d;
    }

    static LinearLayout hpBarView(Context ctx, int hp, int hpMax, int heightDp) {
        int hPx = Math.max(2, dp(ctx, heightDp));
        LinearLayout track = new LinearLayout(ctx);
        track.setOrientation(LinearLayout.HORIZONTAL);
        track.setMinimumHeight(hPx);
        track.setBackground(progressBarTrack(ctx, heightDp));
        float frac = hpMax > 0 ? Math.max(0f, Math.min(1f, hp / (float) hpMax)) : 0f;
        int topColor = frac > 0.50f ? 0xff4ade80 : (frac > 0.20f ? 0xfffbbf24 : 0xfff87171);
        int botColor = frac > 0.50f ? 0xff16a34a : (frac > 0.20f ? 0xffd97706 : 0xffdc2626);
        View fill = new View(ctx);
        GradientDrawable fd = new GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, new int[]{topColor, botColor});
        fd.setCornerRadius(dp(ctx, heightDp));
        GradientDrawable sheen = new GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, new int[]{0x55ffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, heightDp));
        LayerDrawable fld = new LayerDrawable(new Drawable[]{fd, sheen});
        fld.setLayerInset(1, 0, 0, 0, Math.max(1, hPx / 2));
        fill.setBackground(fld);
        track.addView(fill, new LinearLayout.LayoutParams(0, hPx, frac));
        if (frac < 1f) {
            track.addView(new View(ctx), new LinearLayout.LayoutParams(0, hPx, 1f - frac));
        }
        track.setLayoutParams(new LinearLayout.LayoutParams(-1, hPx));
        return track;
    }

    static LinearLayout expBarView(Context ctx, float frac, int heightDp) {
        int hPx = Math.max(2, dp(ctx, heightDp));
        LinearLayout track = new LinearLayout(ctx);
        track.setOrientation(LinearLayout.HORIZONTAL);
        track.setMinimumHeight(hPx);
        track.setBackground(progressBarTrack(ctx, heightDp));
        float clamped = Math.max(0.03f, Math.min(1f, frac));
        View fill = new View(ctx);
        GradientDrawable fd = new GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, new int[]{0xff0284c7, 0xff38bdf8});
        fd.setCornerRadius(dp(ctx, heightDp));
        GradientDrawable sheen = new GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, new int[]{0x4cffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, heightDp));
        LayerDrawable fld = new LayerDrawable(new Drawable[]{fd, sheen});
        fld.setLayerInset(1, 0, 0, 0, Math.max(1, hPx / 2));
        fill.setBackground(fld);
        track.addView(fill, new LinearLayout.LayoutParams(0, hPx, clamped));
        if (clamped < 1f) {
            track.addView(new View(ctx), new LinearLayout.LayoutParams(0, hPx, 1f - clamped));
        }
        track.setLayoutParams(new LinearLayout.LayoutParams(-1, hPx));
        return track;
    }

    static LinearLayout friendshipBarView(Context ctx, int friendship, int heightDp) {
        int hPx = Math.max(2, dp(ctx, heightDp));
        LinearLayout track = new LinearLayout(ctx);
        track.setOrientation(LinearLayout.HORIZONTAL);
        track.setMinimumHeight(hPx);
        track.setBackground(progressBarTrack(ctx, heightDp));
        float clamped = Math.max(0.03f, Math.min(1f, Math.max(0, friendship) / 255f));
        View fill = new View(ctx);
        GradientDrawable fd = new GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, new int[]{0xffdb2777, 0xfff472b6});
        fd.setCornerRadius(dp(ctx, heightDp));
        GradientDrawable sheen = new GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, new int[]{0x4cffffff, 0x00ffffff});
        sheen.setCornerRadius(dp(ctx, heightDp));
        LayerDrawable fld = new LayerDrawable(new Drawable[]{fd, sheen});
        fld.setLayerInset(1, 0, 0, 0, Math.max(1, hPx / 2));
        fill.setBackground(fld);
        track.addView(fill, new LinearLayout.LayoutParams(0, hPx, clamped));
        if (clamped < 1f) {
            track.addView(new View(ctx), new LinearLayout.LayoutParams(0, hPx, 1f - clamped));
        }
        track.setLayoutParams(new LinearLayout.LayoutParams(-1, hPx));
        return track;
    }

    static ImageView typeIconView(Context ctx, int typeId, int sizeDp, int fallbackColor) {
        int px = dp(ctx, sizeDp);
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        iv.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        Drawable d = optionalResDrawable(ctx, "type_icon_" + typeId);
        if (d != null) {
            iv.setImageDrawable(d);
        } else {
            GradientDrawable gd = new GradientDrawable();
            gd.setShape(GradientDrawable.OVAL);
            gd.setColor(fallbackColor);
            gd.setStroke(dp(ctx, 1), 0xffffffff);
            iv.setImageDrawable(gd);
        }
        return iv;
    }

    static LinearLayout statBarView(Context ctx, int val, int maxVal, int colorTop, int colorBot, int heightDp) {
        int hPx = Math.max(2, dp(ctx, heightDp));
        LinearLayout track = new LinearLayout(ctx);
        track.setOrientation(LinearLayout.HORIZONTAL);
        track.setMinimumHeight(hPx);
        track.setBackground(progressBarTrack(ctx, heightDp));
        float frac = Math.max(0.04f, Math.min(1f, val / (float) Math.max(1, maxVal)));
        View fill = new View(ctx);
        GradientDrawable fd = new GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, new int[]{colorBot, colorTop});
        fd.setCornerRadius(dp(ctx, heightDp));
        fill.setBackground(fd);
        track.addView(fill, new LinearLayout.LayoutParams(0, hPx, frac));
        if (frac < 1f) {
            track.addView(new View(ctx), new LinearLayout.LayoutParams(0, hPx, 1f - frac));
        }
        track.setLayoutParams(new LinearLayout.LayoutParams(0, hPx, 1f));
        return track;
    }

    static String iconResName(int iconId) {
        switch (iconId) {
            case ICON_POKEDEX: return "ui_icon_pokedex";
            case ICON_POKEBALL: return "ui_icon_pokeball";
            case ICON_BAG: return "ui_icon_bag";
            case ICON_TRAINER_CARD: return "ui_icon_trainer_card";
            case ICON_SAVE: return "ui_icon_save";
            case ICON_AMIE: return "ui_icon_amie";
            case ICON_SUPER_TRAINING: return "ui_icon_super_training";
            case ICON_PSS: return "ui_icon_pss";
            case ICON_SETTINGS: return "ui_icon_settings";
            case ICON_MEGA: return "ui_icon_mega";
            case ICON_GRASS: return "ui_icon_grass";
            case ICON_FLOWERS: return "ui_icon_flowers";
            case ICON_WATER: return "ui_icon_water";
            case ICON_SWORDS: return "ui_icon_swords";
            case ICON_RUN: return "ui_icon_run";
            case ICON_MAP_PIN: return "ui_icon_map_pin";
            case ICON_RIBBON: return "ui_icon_ribbon";
            case ICON_SWAP: return "ui_icon_swap";
            case ICON_SHINY: return "ui_icon_shiny";
            case ICON_CRY: return "ui_icon_cry";
            case ICON_CAMERA: return "ui_icon_camera";
            case ICON_CLAPPER: return "ui_icon_clapper";
            case ICON_RADAR: return "ui_icon_radar";
            case ICON_HANGER: return "ui_icon_hanger";
            default: return null;
        }
    }

    static Drawable iconDrawable(Context ctx, int iconId, int tintColor) {
        String resName = iconResName(iconId);
        if (resName != null && ctx != null) {
            Drawable custom = optionalResDrawable(ctx, resName);
            if (custom != null) {
                return custom.mutate();
            }
        }
        return new VectorIconDrawable(iconId, tintColor);
    }

    static void setLeftIcon(Context ctx, TextView tv, int iconId, int sizeDp, int padDp) {
        if (ctx == null || tv == null) return;
        Drawable d = iconDrawable(ctx, iconId, 0xffffffff);
        if (d == null) return;
        int px = dp(ctx, sizeDp);
        Drawable mut = d.mutate();
        mut.setBounds(0, 0, px, px);
        tv.setCompoundDrawables(mut, null, null, null);
        tv.setCompoundDrawablePadding(dp(ctx, padDp));
    }

    static ImageView iconView(Context ctx, int iconId, int sizeDp, int tintColor) {
        return iconView(ctx, iconDrawable(ctx, iconId, tintColor), sizeDp);
    }

    static ImageView iconView(Context ctx, Drawable drawable, int sizeDp) {
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        iv.setImageDrawable(drawable);
        int px = dp(ctx, sizeDp);
        iv.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        return iv;
    }

    static Drawable gymBadgeDrawable(Context ctx, int badgeIdx, boolean earned) {
        Drawable custom = optionalResDrawable(ctx, "badge_kalos_" + Math.max(0, Math.min(7, badgeIdx)));
        if (custom != null) {
            Drawable d = custom.mutate();
            if (!earned) {
                ColorMatrix cm = new ColorMatrix();
                cm.setSaturation(0.05f);
                ColorMatrix scale = new ColorMatrix(new float[]{
                    0.28f, 0f, 0f, 0f, 0f,
                    0f, 0.28f, 0f, 0f, 0f,
                    0f, 0f, 0.28f, 0f, 0f,
                    0f, 0f, 0f, 1f, 0f
                });
                cm.postConcat(scale);
                d.setColorFilter(new ColorMatrixColorFilter(cm));
                d.setAlpha(165);
            } else {
                d.clearColorFilter();
                d.setAlpha(255);
            }
            return d;
        }
        return new KalosGymBadgeDrawable(badgeIdx, earned);
    }

    static ImageView bagSatchelView(Context ctx, int sizeDp) {
        Drawable custom = optionalResDrawable(ctx, "bag_satchel_kalos");
        if (custom != null) {
            return iconView(ctx, custom, sizeDp);
        }
        return iconView(ctx, ICON_BAG_LARGE, sizeDp, KALOS_GOLD);
    }

    static ImageView emptyPartyPokeballView(Context ctx, int sizeDp) {
        Drawable custom = optionalResDrawable(ctx, "ui_empty_party_pokeball");
        if (custom != null) {
            return iconView(ctx, custom.mutate(), sizeDp);
        }
        return iconView(ctx, new EmptyPartyPokeballDrawable(), sizeDp);
    }

    static ImageView megaOrbView(Context ctx, int sizeDp, boolean armed) {
        Drawable orb = optionalResDrawable(ctx, "ui_icon_mega");
        if (orb == null) {
            orb = optionalResDrawable(ctx, "mega_orb_icon");
        }
        if (orb == null) {
            orb = new VectorIconDrawable(ICON_MEGA, 0);
        }
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        iv.setImageDrawable(orb);
        int px = dp(ctx, sizeDp);
        iv.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        if (armed) {
            GradientDrawable ring = new GradientDrawable();
            ring.setShape(GradientDrawable.OVAL);
            ring.setColor(0x55a855f7);
            ring.setStroke(dp(ctx, 1.5f), KALOS_GOLD);
            iv.setBackground(ring);
            int pad = Math.max(1, dp(ctx, 2));
            iv.setPadding(pad, pad, pad, pad);
        }
        return iv;
    }

    static FrameLayout megaOrbFloatButton(Context ctx, int sizeDp, boolean armed, Runnable onTap) {
        int px = dp(ctx, sizeDp);
        FrameLayout frame = new FrameLayout(ctx);
        frame.setClickable(true);
        frame.setFocusable(true);
        frame.setElevation(dp(ctx, 6));

        GradientDrawable ring = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                armed ? new int[]{0xff9333ea, 0xff3b0764} : new int[]{0xf2182847, 0xf2091122});
        ring.setShape(GradientDrawable.OVAL);
        ring.setStroke(Math.max(2, dp(ctx, armed ? 2.5f : 2.0f)), armed ? KALOS_GOLD : 0xff60a5fa);
        frame.setBackground(ring);

        Drawable orb = optionalResDrawable(ctx, "ui_icon_mega");
        if (orb == null) {
            orb = optionalResDrawable(ctx, "mega_orb_icon");
        }
        if (orb == null) {
            orb = new VectorIconDrawable(ICON_MEGA, 0);
        }
        int iconPx = dp(ctx, Math.max(16, sizeDp - 8));
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        iv.setImageDrawable(orb);
        FrameLayout.LayoutParams ilp = new FrameLayout.LayoutParams(iconPx, iconPx, Gravity.CENTER);
        frame.addView(iv, ilp);
        frame.setLayoutParams(new FrameLayout.LayoutParams(px, px));
        if (onTap != null) {
            frame.setOnClickListener(v -> onTap.run());
        }
        return frame;
    }

    static ImageView typeEmblemView(Context ctx, int typeId, int sizeDp) {
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        iv.setImageDrawable(new TypeEmblemDrawable(typeId));
        int px = dp(ctx, sizeDp);
        iv.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        return iv;
    }

    static ImageView moveCategoryIconView(Context ctx, int cat, int heightDp) {
        String name = cat == 0 ? "move_cat_sta" : (cat == 2 ? "move_cat_spc" : "move_cat_phy");
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        Bitmap bmp = optionalResBitmap(ctx, name);
        if (bmp != null) {
            iv.setImageBitmap(bmp);
        }
        iv.setLayoutParams(new LinearLayout.LayoutParams(dp(ctx, Math.round(heightDp * 1.6f)), dp(ctx, heightDp)));
        return iv;
    }

    static ImageView heartScaleIconView(Context ctx, int sizeDp) {
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        Bitmap bmp = optionalResBitmap(ctx, "icon_heart_scale");
        if (bmp != null) {
            iv.setImageBitmap(bmp);
        }
        int px = dp(ctx, sizeDp);
        iv.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        return iv;
    }

    static ImageView introPortraitView(Context ctx, int gender, int skin, int sizeDp) {
        int safeSkin = Math.max(0, Math.min(2, skin));
        String name = (gender == 1 ? "intro_portrait_girl_" : "intro_portrait_boy_") + safeSkin;
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        Bitmap bmp = optionalResBitmap(ctx, name);
        if (bmp != null) {
            iv.setImageBitmap(bmp);
        }
        int px = dp(ctx, sizeDp);
        iv.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        return iv;
    }

    static boolean hasCustomTrainerPortrait(Context ctx) {
        return optionalResDrawable(ctx, "trainer_card_portrait") != null;
    }

    static Drawable trainerPortraitBackdropDrawable(Context ctx) {
        GradientDrawable base = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xff121e3d, 0xff1e315c, 0xff312c5e});
        GradientDrawable glow = new GradientDrawable();
        glow.setGradientType(GradientDrawable.RADIAL_GRADIENT);
        glow.setGradientCenter(0.50f, 0.72f);
        glow.setGradientRadius(dp(ctx, 110));
        glow.setColors(new int[]{0x5538bdf8, 0x226366f1, 0x00000000});
        return new LayerDrawable(new Drawable[]{base, glow});
    }

    static Drawable continueCardPortraitFrameDrawable(Context ctx) {
        float r = dp(ctx, 10);
        GradientDrawable base = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xd80d1b36, 0xe6172c56, 0xd80f1d3a});
        base.setCornerRadius(r);
        base.setStroke(dp(ctx, 1), 0x7060a5fa);

        GradientDrawable glow = new GradientDrawable();
        glow.setCornerRadius(r);
        glow.setGradientType(GradientDrawable.RADIAL_GRADIENT);
        glow.setGradientCenter(0.50f, 0.54f);
        glow.setGradientRadius(dp(ctx, 44));
        glow.setColors(new int[]{0x4438bdf8, 0x186366f1, 0x00000000});

        GradientDrawable vignette = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x00000000, 0x00000000, 0x55060b18});
        vignette.setCornerRadius(r);

        return new LayerDrawable(new Drawable[]{base, glow, vignette});
    }

    static void bindBottomFitPortraitBitmap(final ImageView iv, final Bitmap bmp) {
        if (iv == null || bmp == null) return;
        iv.setScaleType(ImageView.ScaleType.MATRIX);
        iv.setImageBitmap(bmp);
        final Runnable applyMatrix = () -> {
            int vw = iv.getWidth() - iv.getPaddingLeft() - iv.getPaddingRight();
            int vh = iv.getHeight() - iv.getPaddingTop() - iv.getPaddingBottom();
            int bw = bmp.getWidth();
            int bh = bmp.getHeight();
            if (vw <= 0 || vh <= 0 || bw <= 0 || bh <= 0) return;
            float scale = Math.min((float) vw / bw, (float) vh / bh);
            float dx = (vw - bw * scale) * 0.5f;
            float dy = vh - bh * scale;
            Matrix m = new Matrix();
            m.setScale(scale, scale);
            m.postTranslate(dx, dy);
            iv.setImageMatrix(m);
        };
        if (iv.getWidth() > 0 && iv.getHeight() > 0) {
            applyMatrix.run();
        }
        iv.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or_, ob) -> {
            if (iv.getScaleType() == ImageView.ScaleType.MATRIX && iv.getDrawable() != null) {
                applyMatrix.run();
            }
        });
    }

    static Drawable trainerPortraitDrawable(Context ctx) {
        Drawable custom = optionalResDrawable(ctx, "trainer_card_portrait");
        if (custom != null) {
            return custom;
        }
        return new TrainerPortraitPlaceholderDrawable();
    }

    static Drawable trainerPortraitDrawable(
            Context ctx, boolean useCustom,
            int gender, int skin, int hairColor, int contactColor, int hatId, int topId) {
        if (useCustom) {
            return trainerPortraitDrawable(ctx);
        }
        return new StandardTrainerPortraitDrawable(gender, skin, hairColor, contactColor, hatId, topId);
    }

    static Drawable badgeCaseDrawable(Context ctx) {
        Drawable custom = optionalResDrawable(ctx, "badge_case_kalos");
        if (custom != null) {
            return custom;
        }
        GradientDrawable fallback = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xff5c2b1c, 0xff3a1710});
        fallback.setCornerRadius(dp(ctx, 10));
        fallback.setStroke(dp(ctx, 2), 0xffd4af37);
        return fallback;
    }

    static Drawable trainerProfileHeaderRibbon(Context ctx) {
        return new TrainerProfileHeaderDrawable(ctx.getResources().getDisplayMetrics().density);
    }

    static Drawable kantoPokedexChassisDrawable(Context ctx) {
        return new KantoPokedexChassisDrawable(ctx.getResources().getDisplayMetrics().density);
    }

    static boolean hasKantoBezelAsset(Context ctx) {
        return optionalResBitmap(ctx, "companion_pokedex_bezel") != null;
    }

    static Drawable kantoPokedexHeaderDrawable(Context ctx) {
        Bitmap bmp = optionalResBitmap(ctx, "companion_pokedex_bezel");
        if (bmp != null) {
            return new KantoPokedexHeaderDrawable(ctx.getResources().getDisplayMetrics().density, bmp);
        }
        return null;
    }

    static View kantoPokedexSensorCluster(Context ctx) {
        return new KantoPokedexSensorView(ctx);
    }

    static Drawable kantoPokedexLcdBezelDrawable(Context ctx) {
        return new KantoPokedexLcdBezelDrawable(ctx.getResources().getDisplayMetrics().density);
    }

    static Drawable kantoPokedexTabDrawable(Context ctx, boolean selected) {
        return glossButton(ctx,
                selected ? 0xff3b82f6 : 0xff263449,
                selected ? 0xff1d4ed8 : 0xff151e2e,
                selected ? 0xff7dd3fc : 0xff475569,
                9);
    }

    /** Crisp 24x24 unit-space Canvas vector icons covering HUD, X-Menu, Battle, and Bag art. */
    static final class VectorIconDrawable extends Drawable {
        private final int iconId;
        private final int tint;
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final RectF rf = new RectF();

        VectorIconDrawable(int iconId, int tint) {
            this.iconId = iconId;
            this.tint = tint;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;
            canvas.save();
            float s = Math.min(b.width(), b.height()) / 24f;
            canvas.translate(b.left + (b.width() - 24f * s) * 0.5f, b.top + (b.height() - 24f * s) * 0.5f);
            canvas.scale(s, s);
            drawVector(canvas);
            canvas.restore();
        }

        private void drawVector(Canvas c) {
            switch (iconId) {
                case ICON_POKEDEX: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xffdc2626);
                    rf.set(4f, 2f, 20f, 22f);
                    c.drawRoundRect(rf, 3f, 3f, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(1.4f);
                    p.setColor(0xff991b1b);
                    c.drawRoundRect(rf, 3f, 3f, p);
                    // Blue camera lens
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff38bdf8);
                    c.drawCircle(9.2f, 6.2f, 2.3f, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(1.1f);
                    p.setColor(0xffffffff);
                    c.drawCircle(9.2f, 6.2f, 2.3f, p);
                    // Dark screen inset
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff0f172a);
                    rf.set(6.5f, 10.5f, 17.5f, 18.5f);
                    c.drawRoundRect(rf, 1.5f, 1.5f, p);
                    // Hinge LEDs
                    p.setColor(0xfffacc15);
                    c.drawCircle(14.5f, 5.5f, 0.9f, p);
                    p.setColor(0xff4ade80);
                    c.drawCircle(17.2f, 5.5f, 0.9f, p);
                    break;
                }
                case ICON_POKEBALL: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(tint != 0 ? tint : 0xffef4444);
                    rf.set(2.5f, 2.5f, 21.5f, 21.5f);
                    c.drawArc(rf, 180f, 180f, true, p);
                    p.setColor(0xfff8fafc);
                    c.drawArc(rf, 0f, 180f, true, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(1.8f);
                    p.setColor(0xff0f172a);
                    c.drawCircle(12f, 12f, 9.5f, p);
                    c.drawLine(2.5f, 12f, 21.5f, 12f, p);
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xffffffff);
                    c.drawCircle(12f, 12f, 3.1f, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(1.5f);
                    p.setColor(0xff0f172a);
                    c.drawCircle(12f, 12f, 3.1f, p);
                    break;
                }
                case ICON_UNCAUGHT_RING: {
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(1.8f);
                    p.setColor(tint != 0 ? tint : 0xff64748b);
                    c.drawCircle(12f, 12f, 8.5f, p);
                    c.drawLine(3.8f, 12f, 9.2f, 12f, p);
                    c.drawLine(14.8f, 12f, 20.2f, 12f, p);
                    c.drawCircle(12f, 12f, 2.6f, p);
                    break;
                }
                case ICON_BAG: {
                    // Shoulder strap
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2f);
                    p.setColor(0xffb45309);
                    rf.set(7.5f, 2.5f, 16.5f, 9f);
                    c.drawArc(rf, 180f, 180f, false, p);
                    // Body
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(tint != 0 ? tint : 0xffeab308);
                    rf.set(4f, 6.5f, 20f, 20.5f);
                    c.drawRoundRect(rf, 3.5f, 3.5f, p);
                    // Flap
                    p.setColor(0xffd97706);
                    rf.set(4f, 6.5f, 20f, 13.5f);
                    c.drawRoundRect(rf, 3.5f, 3.5f, p);
                    // Gold buckle
                    p.setColor(0xfffef08a);
                    rf.set(10f, 11.5f, 14f, 15.2f);
                    c.drawRoundRect(rf, 1f, 1f, p);
                    break;
                }
                case ICON_BAG_LARGE: {
                    // Shadow + strap
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.4f);
                    p.setColor(0xff92400e);
                    rf.set(6.5f, 1.8f, 17.5f, 10f);
                    c.drawArc(rf, 180f, 180f, false, p);
                    // Main leather satchel body
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xffca8a04);
                    rf.set(3f, 6f, 21f, 21.5f);
                    c.drawRoundRect(rf, 4f, 4f, p);
                    // Side pockets
                    p.setColor(0xffa16207);
                    rf.set(2f, 11f, 5.2f, 19.5f);
                    c.drawRoundRect(rf, 1.5f, 1.5f, p);
                    rf.set(18.8f, 11f, 22f, 19.5f);
                    c.drawRoundRect(rf, 1.5f, 1.5f, p);
                    // Glossy flap
                    p.setColor(0xfffacc15);
                    rf.set(3f, 6f, 21f, 14f);
                    c.drawRoundRect(rf, 4f, 4f, p);
                    // Trim & dual straps
                    p.setColor(0xff78350f);
                    rf.set(6.5f, 6.5f, 8.3f, 17.5f);
                    c.drawRoundRect(rf, 0.8f, 0.8f, p);
                    rf.set(15.7f, 6.5f, 17.5f, 17.5f);
                    c.drawRoundRect(rf, 0.8f, 0.8f, p);
                    // Brass buckles
                    p.setColor(0xfffef9c3);
                    rf.set(6f, 12f, 8.8f, 15f);
                    c.drawRoundRect(rf, 0.8f, 0.8f, p);
                    rf.set(15.2f, 12f, 18f, 15f);
                    c.drawRoundRect(rf, 0.8f, 0.8f, p);
                    // Poké Ball crest on flap center
                    p.setColor(0xffef4444);
                    c.drawCircle(12f, 10f, 2.1f, p);
                    p.setColor(0xffffffff);
                    c.drawCircle(12f, 10f, 0.8f, p);
                    break;
                }
                case ICON_TRAINER_CARD: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff2563eb);
                    rf.set(2.5f, 4.5f, 21.5f, 19.5f);
                    c.drawRoundRect(rf, 2.5f, 2.5f, p);
                    p.setColor(0xffeff6ff);
                    rf.set(3.8f, 7.5f, 20.2f, 18.2f);
                    c.drawRoundRect(rf, 1.5f, 1.5f, p);
                    p.setColor(0xff1e40af);
                    c.drawCircle(8f, 11.8f, 2.1f, p);
                    rf.set(5.5f, 14.3f, 10.5f, 17.2f);
                    c.drawRoundRect(rf, 1.2f, 1.2f, p);
                    p.setColor(0xff38bdf8);
                    c.drawRect(12.2f, 10.2f, 18.8f, 11.7f, p);
                    c.drawRect(12.2f, 13.2f, 17.5f, 14.7f, p);
                    c.drawRect(12.2f, 15.8f, 16f, 17.0f, p);
                    break;
                }
                case ICON_SAVE: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff0284c7);
                    rf.set(4f, 3f, 20f, 21f);
                    c.drawRoundRect(rf, 2.5f, 2.5f, p);
                    p.setColor(0xffe0f2fe);
                    rf.set(6.5f, 3.5f, 17.5f, 9.5f);
                    c.drawRoundRect(rf, 1f, 1f, p);
                    p.setColor(0xfff8fafc);
                    rf.set(6.5f, 12.5f, 17.5f, 19.5f);
                    c.drawRoundRect(rf, 1f, 1f, p);
                    // Green check
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2f);
                    p.setColor(0xff16a34a);
                    path.reset();
                    path.moveTo(8.5f, 16f);
                    path.lineTo(11f, 18.2f);
                    path.lineTo(15.8f, 13.8f);
                    c.drawPath(path, p);
                    break;
                }
                case ICON_AMIE: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xffec4899);
                    path.reset();
                    path.moveTo(12f, 20.5f);
                    path.cubicTo(4f, 15.2f, 2.5f, 10f, 5.5f, 6.2f);
                    path.cubicTo(8f, 3.2f, 11.2f, 4.8f, 12f, 7.4f);
                    path.cubicTo(12.8f, 4.8f, 16f, 3.2f, 18.5f, 6.2f);
                    path.cubicTo(21.5f, 10f, 20f, 15.2f, 12f, 20.5f);
                    path.close();
                    c.drawPath(path, p);
                    p.setColor(0xfffce7f3);
                    c.drawCircle(8.4f, 8.6f, 1.3f, p);
                    break;
                }
                case ICON_SUPER_TRAINING: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff14b8a6);
                    rf.set(7f, 6.5f, 17f, 21f);
                    c.drawRoundRect(rf, 5f, 5f, p);
                    p.setColor(0xff0f766e);
                    c.drawLine(12f, 2.5f, 12f, 6.5f, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.2f);
                    c.drawLine(12f, 2.2f, 12f, 6.5f, p);
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xfffacc15);
                    c.drawCircle(12f, 13.5f, 3f, p);
                    p.setColor(0xffffffff);
                    c.drawCircle(12f, 13.5f, 1.2f, p);
                    break;
                }
                case ICON_PSS: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xfff59e0b);
                    c.drawCircle(12f, 12f, 8.5f, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(1.6f);
                    p.setColor(0xfffef08a);
                    c.drawCircle(12f, 12f, 8.5f, p);
                    rf.set(8.2f, 3.8f, 15.8f, 20.2f);
                    c.drawOval(rf, p);
                    c.drawLine(4f, 12f, 20f, 12f, p);
                    c.drawLine(5.5f, 8f, 18.5f, 8f, p);
                    c.drawLine(5.5f, 16f, 18.5f, 16f, p);
                    break;
                }
                case ICON_SETTINGS: {
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.6f);
                    p.setColor(tint != 0 ? tint : 0xff94a3b8);
                    c.drawCircle(12f, 12f, 5.4f, p);
                    p.setStyle(Paint.Style.FILL);
                    for (int i = 0; i < 8; i++) {
                        double a = i * (Math.PI / 4.0);
                        float x = 12f + (float) Math.cos(a) * 8.2f;
                        float y = 12f + (float) Math.sin(a) * 8.2f;
                        c.drawCircle(x, y, 2.1f, p);
                    }
                    p.setColor(0xff0f172a);
                    c.drawCircle(12f, 12f, 3.0f, p);
                    break;
                }
                case ICON_EYE:
                case ICON_EYE_OFF: {
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2f);
                    p.setColor(tint != 0 ? tint : 0xffe2e8f0);
                    path.reset();
                    path.moveTo(2.5f, 12f);
                    path.quadTo(12f, 4.5f, 21.5f, 12f);
                    path.quadTo(12f, 19.5f, 2.5f, 12f);
                    path.close();
                    c.drawPath(path, p);
                    p.setStyle(Paint.Style.FILL);
                    c.drawCircle(12f, 12f, 3f, p);
                    if (iconId == ICON_EYE_OFF) {
                        p.setStyle(Paint.Style.STROKE);
                        p.setStrokeWidth(2.2f);
                        p.setColor(0xfff87171);
                        c.drawLine(4f, 19.5f, 20f, 4.5f, p);
                    }
                    break;
                }
                case ICON_MEGA: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff7c3aed);
                    c.drawCircle(12f, 12f, 9f, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2f);
                    p.setColor(0xfff472b6);
                    path.reset();
                    path.moveTo(7f, 6f);
                    path.cubicTo(17f, 9f, 7f, 15f, 17f, 18f);
                    c.drawPath(path, p);
                    p.setColor(0xff38bdf8);
                    path.reset();
                    path.moveTo(17f, 6f);
                    path.cubicTo(7f, 9f, 17f, 15f, 7f, 18f);
                    c.drawPath(path, p);
                    p.setStrokeWidth(1.3f);
                    p.setColor(0xfffacc15);
                    c.drawCircle(12f, 12f, 9f, p);
                    break;
                }
                case ICON_GRASS: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff22c55e);
                    path.reset();
                    path.moveTo(4f, 20f);
                    path.lineTo(7f, 9f);
                    path.lineTo(10f, 17f);
                    path.lineTo(12.5f, 5f);
                    path.lineTo(15f, 17f);
                    path.lineTo(18f, 9.5f);
                    path.lineTo(20.5f, 20f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case ICON_FLOWERS: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xfff472b6);
                    c.drawCircle(12f, 7f, 3.2f, p);
                    c.drawCircle(12f, 17f, 3.2f, p);
                    c.drawCircle(7f, 12f, 3.2f, p);
                    c.drawCircle(17f, 12f, 3.2f, p);
                    p.setColor(0xfffacc15);
                    c.drawCircle(12f, 12f, 2.7f, p);
                    break;
                }
                case ICON_WATER: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff38bdf8);
                    path.reset();
                    path.moveTo(12f, 3.5f);
                    path.cubicTo(17.5f, 10.5f, 19f, 15.5f, 12f, 20.5f);
                    path.cubicTo(5f, 15.5f, 6.5f, 10.5f, 12f, 3.5f);
                    path.close();
                    c.drawPath(path, p);
                    p.setColor(0xffe0f2fe);
                    c.drawCircle(10f, 14f, 1.5f, p);
                    break;
                }
                case ICON_CAVE: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(0xff94a3b8);
                    path.reset();
                    path.moveTo(3f, 20f);
                    path.lineTo(9f, 6f);
                    path.lineTo(15f, 8f);
                    path.lineTo(21f, 20f);
                    path.close();
                    c.drawPath(path, p);
                    p.setColor(0xff1e293b);
                    rf.set(8.5f, 12.5f, 15.5f, 22f);
                    c.drawArc(rf, 180f, 180f, true, p);
                    break;
                }
                case ICON_SWORDS: {
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.4f);
                    p.setStrokeCap(Paint.Cap.ROUND);
                    p.setColor(0xffffffff);
                    c.drawLine(5f, 19f, 19f, 5f, p);
                    c.drawLine(5f, 5f, 19f, 19f, p);
                    p.setColor(0xfffef08a);
                    c.drawLine(4.5f, 14.5f, 9.5f, 19.5f, p);
                    c.drawLine(14.5f, 19.5f, 19.5f, 14.5f, p);
                    break;
                }
                case ICON_RUN: {
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.4f);
                    p.setStrokeCap(Paint.Cap.ROUND);
                    p.setStrokeJoin(Paint.Join.ROUND);
                    p.setColor(0xffffffff);
                    path.reset();
                    path.moveTo(5f, 12f);
                    path.lineTo(17f, 12f);
                    path.moveTo(13f, 7f);
                    path.lineTo(18.5f, 12f);
                    path.lineTo(13f, 17f);
                    c.drawPath(path, p);
                    break;
                }
                case ICON_MAP_PIN: {
                    p.setStyle(Paint.Style.FILL);
                    p.setColor(tint != 0 ? tint : 0xff38bdf8);
                    path.reset();
                    path.moveTo(12f, 2.5f);
                    path.lineTo(19f, 11f);
                    path.lineTo(12f, 21.5f);
                    path.lineTo(5f, 11f);
                    path.close();
                    c.drawPath(path, p);
                    p.setColor(0xff0f172a);
                    c.drawCircle(12f, 10.5f, 2.5f, p);
                    break;
                }
                case ICON_RIBBON: {
                    int bowColor = tint != 0 ? tint : 0xfff472b6;
                    int bowDark = mixColor(bowColor, 0xff831843, 0.42f);
                    p.setStyle(Paint.Style.FILL);
                    // Swallowtail bottom ribbons
                    p.setColor(bowDark);
                    path.reset();
                    path.moveTo(10.5f, 12.2f);
                    path.lineTo(6.2f, 20.5f);
                    path.lineTo(9.0f, 18.8f);
                    path.lineTo(10.6f, 21.0f);
                    path.lineTo(12.2f, 13.0f);
                    path.close();
                    c.drawPath(path, p);

                    path.reset();
                    path.moveTo(13.5f, 12.2f);
                    path.lineTo(17.8f, 20.5f);
                    path.lineTo(15.0f, 18.8f);
                    path.lineTo(13.4f, 21.0f);
                    path.lineTo(11.8f, 13.0f);
                    path.close();
                    c.drawPath(path, p);

                    // Left & right glossy bow loops
                    p.setColor(bowColor);
                    path.reset();
                    path.moveTo(11.6f, 10.2f);
                    path.cubicTo(7.2f, 4.4f, 2.8f, 5.6f, 3.2f, 10.4f);
                    path.cubicTo(3.5f, 14.5f, 7.6f, 15.0f, 11.6f, 11.4f);
                    path.close();
                    c.drawPath(path, p);

                    path.reset();
                    path.moveTo(12.4f, 10.2f);
                    path.cubicTo(16.8f, 4.4f, 21.2f, 5.6f, 20.8f, 10.4f);
                    path.cubicTo(20.5f, 14.5f, 16.4f, 15.0f, 12.4f, 11.4f);
                    path.close();
                    c.drawPath(path, p);

                    // Center knot with gold pin
                    p.setColor(0xfffef08a);
                    c.drawCircle(12f, 10.8f, 2.6f, p);
                    p.setColor(bowColor);
                    c.drawCircle(12f, 10.8f, 1.8f, p);
                    break;
                }
                default:
                    break;
            }
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** Stylized Trainer Portrait placeholder matching Kalos custom boy theme when asset is absent. */
    private static final class TrainerPortraitPlaceholderDrawable extends Drawable {
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final RectF rf = new RectF();

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;
            canvas.save();
            canvas.clipRect(b);
            p.setStyle(Paint.Style.FILL);
            p.setShader(new LinearGradient(b.left, b.top, b.left, b.bottom,
                    0xff1e3a6e, 0xff0b1730, Shader.TileMode.CLAMP));
            canvas.drawRect(b, p);
            p.setShader(null);

            float sx = b.width() / 76f;
            float sy = b.height() / 96f;
            float s = Math.min(sx, sy);
            canvas.translate(b.left + (b.width() - 76f * s) * 0.5f, b.top + (b.height() - 96f * s) * 0.5f);
            canvas.scale(s, s);

            // Subtle bokeh stars in Lumiose backdrop
            p.setColor(0x4438bdf8);
            canvas.drawCircle(16f, 20f, 8f, p);
            canvas.drawCircle(62f, 26f, 6f, p);
            p.setColor(0x55eab308);
            canvas.drawCircle(56f, 16f, 3.2f, p);

            // Dark charcoal hoodie torso
            p.setColor(0xff272b36);
            path.reset();
            path.moveTo(12f, 96f);
            path.quadTo(15f, 64f, 38f, 62f);
            path.quadTo(61f, 64f, 64f, 96f);
            path.close();
            canvas.drawPath(path, p);

            // Hoodie collar + white drawstrings
            p.setColor(0xff374151);
            rf.set(25f, 58f, 51f, 70f);
            canvas.drawRoundRect(rf, 6f, 6f, p);
            p.setStyle(Paint.Style.STROKE);
            p.setStrokeWidth(2.2f);
            p.setColor(0xfff8fafc);
            canvas.drawLine(32f, 66f, 31f, 84f, p);
            canvas.drawLine(44f, 66f, 45f, 84f, p);

            // Face / neck
            p.setStyle(Paint.Style.FILL);
            p.setColor(0xfff1c9a5);
            canvas.drawRect(33f, 52f, 43f, 64f, p);
            canvas.drawCircle(38f, 41f, 15f, p);

            // Hair tufts
            p.setColor(0xff1f2937);
            canvas.drawCircle(25f, 38f, 4.5f, p);
            canvas.drawCircle(51f, 38f, 4.5f, p);

            // Forest-green knit beanie
            p.setColor(0xff166534);
            rf.set(21f, 14f, 55f, 40f);
            canvas.drawArc(rf, 180f, 180f, true, p);
            p.setColor(0xff14532d);
            rf.set(20f, 25f, 56f, 33f);
            canvas.drawRoundRect(rf, 3.5f, 3.5f, p);

            // Eyes
            p.setColor(0xff0f172a);
            canvas.drawCircle(32.5f, 41f, 1.8f, p);
            canvas.drawCircle(43.5f, 41f, 1.8f, p);

            canvas.restore();
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** Standard Trainer Card portrait rendered dynamically from the player's X/Y fashion appearance. */
    private static final class StandardTrainerPortraitDrawable extends Drawable {
        private static final int[] SKIN_TONES = {0xfffde3ce, 0xfff1c9a5, 0xffd9a072, 0xff9c6644};
        private static final int[] HAIR_TONES = {0xff1e2430, 0xff5c3b24, 0xffd4a24c, 0xffc85a28, 0xffe5dfc8};
        private static final int[] EYE_TONES = {0xff4a2e1b, 0xff7c5d2b, 0xff1e293b, 0xff15803d, 0xff2563eb};

        private final int gender;
        private final int skin;
        private final int hairColor;
        private final int contactColor;
        private final int hatId;
        private final int topId;
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final RectF rf = new RectF();

        StandardTrainerPortraitDrawable(
                int gender, int skin, int hairColor, int contactColor, int hatId, int topId) {
            this.gender = gender == 1 ? 1 : 0;
            this.skin = Math.max(0, Math.min(SKIN_TONES.length - 1, skin));
            this.hairColor = Math.max(0, Math.min(HAIR_TONES.length - 1, hairColor));
            this.contactColor = Math.max(0, Math.min(EYE_TONES.length - 1, contactColor));
            this.hatId = Math.max(0, hatId);
            this.topId = Math.max(0, topId);
        }

        private static int topTintColor(int topId, int gender) {
            if (gender == 1) {
                switch (topId % 6) {
                    case 0: return 0xffdc2626;
                    case 1: return 0xff2563eb;
                    case 2: return 0xffec4899;
                    case 3: return 0xff1e293b;
                    case 4: return 0xff0d9488;
                    default: return 0xfff1f5f9;
                }
            }
            switch (topId) {
                case 0: case 1: case 29: return 0xff2563eb;
                case 2: case 8: case 12: case 15: case 27: case 32: return 0xffdc2626;
                case 3: case 20: case 28: return 0xff16a34a;
                case 19: return 0xff272b36;
                case 21: case 30: return 0xffd97706;
                case 23: case 26: return 0xffe2e8f0;
                default: return 0xff1e3a5f;
            }
        }

        private static int hatTintColor(int hatId, int gender) {
            if (hatId == 18) return 0xff166534;
            switch (hatId % 6) {
                case 0: return gender == 1 ? 0xffe11d48 : 0xffdc2626;
                case 1: return 0xff1e293b;
                case 2: return 0xff2563eb;
                case 3: return 0xffdc2626;
                case 4: return 0xff15803d;
                default: return 0xffe2e8f0;
            }
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;
            canvas.save();
            canvas.clipRect(b);

            p.setStyle(Paint.Style.FILL);
            p.setShader(new LinearGradient(b.left, b.top, b.left, b.bottom,
                    0xff1c3668, 0xff0e1b38, Shader.TileMode.CLAMP));
            canvas.drawRect(b, p);
            p.setShader(null);

            float sx = b.width() / 76f;
            float sy = b.height() / 96f;
            float s = Math.min(sx, sy);
            canvas.translate(b.left + (b.width() - 76f * s) * 0.5f, b.top + (b.height() - 96f * s) * 0.5f);
            canvas.scale(s, s);

            // Dusk Lumiose bokeh glows
            p.setColor(0x3838bdf8);
            canvas.drawCircle(16f, 20f, 8f, p);
            canvas.drawCircle(62f, 26f, 6f, p);
            p.setColor(0x48fde047);
            canvas.drawCircle(58f, 16f, 3.2f, p);

            int skinColor = SKIN_TONES[skin];
            int hair = HAIR_TONES[hairColor];
            int eyes = EYE_TONES[contactColor];
            int coat = topTintColor(topId, gender);

            // Back hair layer for Serena (female)
            if (gender == 1) {
                p.setColor(hair);
                rf.set(17f, 28f, 59f, 70f);
                canvas.drawRoundRect(rf, 14f, 14f, p);
            }

            // Torso jacket / shirt
            p.setColor(coat);
            path.reset();
            if (gender == 1) {
                path.moveTo(15f, 96f);
                path.quadTo(18f, 65f, 38f, 63f);
                path.quadTo(58f, 65f, 61f, 96f);
            } else {
                path.moveTo(12f, 96f);
                path.quadTo(14f, 63f, 38f, 61f);
                path.quadTo(62f, 63f, 64f, 96f);
            }
            path.close();
            canvas.drawPath(path, p);

            // White inner shirt & collar accent
            p.setColor(0xfff8fafc);
            path.reset();
            path.moveTo(31f, 63f);
            path.lineTo(45f, 63f);
            path.lineTo(38f, 80f);
            path.close();
            canvas.drawPath(path, p);

            // Neck & head
            p.setColor(skinColor);
            canvas.drawRect(33f, 52f, 43f, 64f, p);
            canvas.drawCircle(38f, 41f, 14.5f, p);

            // Front hair crown / bangs
            p.setColor(hair);
            rf.set(22f, 22f, 54f, 44f);
            canvas.drawArc(rf, 180f, 180f, true, p);
            canvas.drawCircle(24.5f, 38f, 4.2f, p);
            canvas.drawCircle(51.5f, 38f, 4.2f, p);

            // Hat (if worn)
            if (hatId > 0) {
                int hatC = hatTintColor(hatId, gender);
                p.setColor(hatC);
                rf.set(20f, 14f, 56f, 36f);
                canvas.drawArc(rf, 180f, 180f, true, p);
                // Brim / band
                rf.set(18f, 25f, 58f, 31f);
                canvas.drawRoundRect(rf, 3f, 3f, p);
                // Clean white Kalos visor emblem
                p.setColor(0xbbf8fafc);
                rf.set(32f, 19f, 44f, 23f);
                canvas.drawRoundRect(rf, 2f, 2f, p);
            }

            // Expressive eyes tinted by lens/contact color + specular dot
            p.setColor(eyes);
            canvas.drawCircle(32.5f, 41.5f, 2.2f, p);
            canvas.drawCircle(43.5f, 41.5f, 2.2f, p);
            p.setColor(0xffffffff);
            canvas.drawCircle(33.1f, 40.8f, 0.75f, p);
            canvas.drawCircle(44.1f, 40.8f, 0.75f, p);

            canvas.restore();
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** 8 distinct Kalos Gym Badge Canvas emblems (vivid metallic when earned, dark etched when locked). */
    private static final class KalosGymBadgeDrawable extends Drawable {
        private static final int[] FILL_COLORS = {
            0xff84cc16, 0xfff59e0b, 0xffef4444, 0xff22c55e,
            0xfffacc15, 0xfff472b6, 0xffa855f7, 0xff38bdf8
        };
        private static final int[] RIM_COLORS = {
            0xffbef264, 0xfffef08a, 0xfffca5a5, 0xff86efac,
            0xfffef9c3, 0xfffbcfe8, 0xffe9d5ff, 0xffbae6fd
        };

        private final int idx;
        private final boolean earned;
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final RectF rf = new RectF();

        KalosGymBadgeDrawable(int idx, boolean earned) {
            this.idx = Math.max(0, Math.min(7, idx));
            this.earned = earned;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;
            canvas.save();
            float s = Math.min(b.width(), b.height()) / 24f;
            canvas.translate(b.left + (b.width() - 24f * s) * 0.5f, b.top + (b.height() - 24f * s) * 0.5f);
            canvas.scale(s, s);

            int fill = earned ? FILL_COLORS[idx] : 0xff162136;
            int rim = earned ? RIM_COLORS[idx] : 0xff3b4c6b;

            // Recessed circular socket ring behind badge
            p.setStyle(Paint.Style.FILL);
            p.setColor(0xaa091224);
            c_drawSocket(canvas);
            p.setStyle(Paint.Style.STROKE);
            p.setStrokeWidth(1.0f);
            p.setColor(earned ? 0x88facc15 : 0x55334155);
            c_drawSocket(canvas);

            path.reset();
            switch (idx) {
                case 0: // Bug Badge (hexagon wing)
                    path.moveTo(12f, 2f); path.lineTo(19f, 6.5f); path.lineTo(19f, 17.5f);
                    path.lineTo(12f, 22f); path.lineTo(5f, 17.5f); path.lineTo(5f, 6.5f); path.close();
                    break;
                case 1: // Cliff Badge (crystal diamond)
                    path.moveTo(12f, 2f); path.lineTo(18.5f, 9f); path.lineTo(15f, 21.5f);
                    path.lineTo(9f, 21.5f); path.lineTo(5.5f, 9f); path.close();
                    break;
                case 2: // Rumble Badge (fist/shield)
                    rf.set(4.5f, 4f, 19.5f, 20f);
                    path.addRoundRect(rf, 4f, 4f, Path.Direction.CW);
                    break;
                case 3: // Plant Badge (4-lobe clover crest)
                    path.moveTo(12f, 2.5f); path.quadTo(17f, 7f, 21.5f, 12f);
                    path.quadTo(17f, 17f, 12f, 21.5f); path.quadTo(7f, 17f, 2.5f, 12f);
                    path.quadTo(7f, 7f, 12f, 2.5f); path.close();
                    break;
                case 4: // Voltage Badge (bolt gear)
                    path.moveTo(14f, 2f); path.lineTo(6.5f, 13f); path.lineTo(11.5f, 13f);
                    path.lineTo(9.5f, 22f); path.lineTo(17.5f, 10.5f); path.lineTo(12.5f, 10.5f); path.close();
                    break;
                case 5: // Fairy Badge (butterfly wings)
                    path.moveTo(12f, 8.5f); path.cubicTo(6f, 2f, 2f, 8f, 6f, 13.5f);
                    path.cubicTo(3f, 18f, 9f, 21.5f, 12f, 15.5f);
                    path.cubicTo(15f, 21.5f, 21f, 18f, 18f, 13.5f);
                    path.cubicTo(22f, 8f, 18f, 2f, 12f, 8.5f); path.close();
                    break;
                case 6: // Psychic Badge (orbiting eye diamond)
                    path.moveTo(12f, 3f); path.lineTo(20.5f, 12f); path.lineTo(12f, 21f);
                    path.lineTo(3.5f, 12f); path.close();
                    break;
                default: // Iceberg Badge (8-point star crystal)
                    for (int i = 0; i < 8; i++) {
                        double a = -Math.PI * 0.5 + i * (Math.PI / 4.0);
                        float r = (i % 2 == 0) ? 10f : 5.2f;
                        float px = 12f + (float) Math.cos(a) * r;
                        float py = 12f + (float) Math.sin(a) * r;
                        if (i == 0) path.moveTo(px, py); else path.lineTo(px, py);
                    }
                    path.close();
                    break;
            }
            p.setStyle(Paint.Style.FILL);
            p.setColor(fill);
            canvas.drawPath(path, p);
            p.setStyle(Paint.Style.STROKE);
            p.setStrokeWidth(earned ? 1.8f : 1.2f);
            p.setColor(rim);
            canvas.drawPath(path, p);
            if (earned) {
                p.setStyle(Paint.Style.FILL);
                p.setColor(0x66ffffff);
                canvas.drawCircle(10f, 8.8f, 2.5f, p);
            }
            canvas.restore();
        }

        private void c_drawSocket(Canvas canvas) {
            canvas.drawCircle(12f, 12f, 11.2f, p);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** Stylized Kalos Star-Shaped Habitat Map for Screen 04 (Pokédex) & Spawn Pinpoint. */
    static final class KalosHabitatMapView extends View {
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path starPath = new Path();
        private final RectF rf = new RectF();
        private final List<String> zoneNames = new ArrayList<>();
        private String focusedZone = null;

        KalosHabitatMapView(Context ctx) {
            super(ctx);
        }

        void setZones(List<String> locs) {
            zoneNames.clear();
            if (locs != null) zoneNames.addAll(locs);
            invalidate();
        }

        void setFocusedZone(String loc) {
            this.focusedZone = loc;
            invalidate();
        }

        private static float[] kalosCoordsForZone(String loc) {
            String s = loc == null ? "" : loc.toLowerCase(Locale.ROOT);
            if (s.contains("lumiose")) return new float[]{0.50f, 0.50f};
            if (s.contains("vaniville") || s.contains("route 1")) return new float[]{0.50f, 0.86f};
            if (s.contains("aquacorde") || s.contains("route 2")) return new float[]{0.51f, 0.78f};
            if (s.contains("santalune forest") || s.contains("route 3")) return new float[]{0.55f, 0.70f};
            if (s.contains("santalune city")) return new float[]{0.59f, 0.65f};
            if (s.contains("route 4")) return new float[]{0.54f, 0.58f};
            if (s.contains("route 5") || s.contains("camphrier")) return new float[]{0.42f, 0.56f};
            if (s.contains("parfum") || s.contains("route 6")) return new float[]{0.35f, 0.52f};
            if (s.contains("route 7") || s.contains("connecting cave")) return new float[]{0.35f, 0.62f};
            if (s.contains("cyllage") || s.contains("route 8") || s.contains("ambrette")) return new float[]{0.23f, 0.64f};
            if (s.contains("route 9") || s.contains("glittering")) return new float[]{0.27f, 0.74f};
            if (s.contains("route 10") || s.contains("geosenge")) return new float[]{0.23f, 0.50f};
            if (s.contains("route 11") || s.contains("reflection") || s.contains("shalour")) return new float[]{0.22f, 0.38f};
            if (s.contains("route 12") || s.contains("azure bay") || s.contains("coumarine")) return new float[]{0.33f, 0.31f};
            if (s.contains("route 13")) return new float[]{0.45f, 0.39f};
            if (s.contains("route 14") || s.contains("laverre")) return new float[]{0.49f, 0.27f};
            if (s.contains("route 15") || s.contains("lost hotel") || s.contains("dendemille")) return new float[]{0.64f, 0.30f};
            if (s.contains("frost cavern")) return new float[]{0.65f, 0.19f};
            if (s.contains("route 16")) return new float[]{0.60f, 0.42f};
            if (s.contains("route 17") || s.contains("anistar")) return new float[]{0.77f, 0.38f};
            if (s.contains("route 18") || s.contains("terminus") || s.contains("couriway")) return new float[]{0.78f, 0.54f};
            if (s.contains("route 19") || s.contains("route 20") || s.contains("winding") || s.contains("pokemon village")) {
                return new float[]{0.69f, 0.67f};
            }
            if (s.contains("snowbelle") || s.contains("route 21")) return new float[]{0.75f, 0.72f};
            if (s.contains("route 22") || s.contains("victory") || s.contains("league") || s.contains("chamber")) {
                return new float[]{0.64f, 0.64f};
            }
            if (s.contains("kiloude") || s.contains("friend safari")) return new float[]{0.62f, 0.85f};
            int hash = Math.abs(s.hashCode());
            return new float[]{0.28f + (hash % 45) / 100f, 0.25f + ((hash / 45) % 50) / 100f};
        }

        @Override
        protected void onDraw(Canvas canvas) {
            super.onDraw(canvas);
            int w = getWidth();
            int h = getHeight();
            if (w <= 0 || h <= 0) return;

            float d = getResources().getDisplayMetrics().density;
            rf.set(0f, 0f, w, h);

            starPath.reset();
            starPath.addRoundRect(rf, 10f * d, 10f * d, Path.Direction.CW);
            canvas.save();
            canvas.clipPath(starPath);

            Bitmap customMap = optionalResBitmap(getContext(), "kalos_region_map");
            if (customMap != null) {
                paint.reset();
                paint.setAntiAlias(true);
                paint.setFilterBitmap(true);
                canvas.drawBitmap(customMap, null, rf, paint);
            } else {
                // Ocean background
                paint.setStyle(Paint.Style.FILL);
                paint.setShader(new LinearGradient(0f, 0f, 0f, h, 0xff0d3363, 0xff081d3d, Shader.TileMode.CLAMP));
                canvas.drawRoundRect(rf, 10f * d, 10f * d, paint);
                paint.setShader(null);

                // Subtle radar grid lines
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1f, 0.8f * d));
                paint.setColor(0x2238bdf8);
                for (int i = 1; i <= 4; i++) {
                    canvas.drawLine(0f, h * (i / 5f), w, h * (i / 5f), paint);
                    canvas.drawLine(w * (i / 5f), 0f, w * (i / 5f), h, paint);
                }

                // Stylized 5-point Kalos Star Region Polygon
                starPath.reset();
                float[][] starPts = {
                    {0.48f, 0.14f}, {0.62f, 0.22f}, {0.84f, 0.34f}, {0.80f, 0.56f},
                    {0.78f, 0.78f}, {0.58f, 0.88f}, {0.48f, 0.90f}, {0.34f, 0.82f},
                    {0.18f, 0.68f}, {0.16f, 0.42f}, {0.30f, 0.24f}
                };
                for (int i = 0; i < starPts.length; i++) {
                    float px = starPts[i][0] * w;
                    float py = starPts[i][1] * h;
                    if (i == 0) starPath.moveTo(px, py); else starPath.lineTo(px, py);
                }
                starPath.close();

                // Turquoise coastal glow
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(5f * d);
                paint.setColor(0x4438bdf8);
                canvas.drawPath(starPath, paint);

                // Multi-biome Kalos landmass fill
                paint.setStyle(Paint.Style.FILL);
                paint.setShader(new RadialGradient(w * 0.50f, h * 0.50f, Math.max(w, h) * 0.48f,
                        0xff2d8659, 0xff1e5c45, Shader.TileMode.CLAMP));
                canvas.drawPath(starPath, paint);
                paint.setShader(null);

                // Biome accents (forested central, warm western coast, icy NE peaks)
                paint.setColor(0x3822c55e);
                canvas.drawCircle(w * 0.52f, h * 0.65f, Math.min(w, h) * 0.18f, paint);
                paint.setColor(0x35e0f2fe);
                canvas.drawCircle(w * 0.70f, h * 0.28f, Math.min(w, h) * 0.16f, paint);
                paint.setColor(0x30f59e0b);
                canvas.drawCircle(w * 0.26f, h * 0.55f, Math.min(w, h) * 0.14f, paint);

                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(1.5f * d);
                paint.setColor(0xff4ade80);
                canvas.drawPath(starPath, paint);

                // Golden route lines radiating from Lumiose Prism Tower
                paint.setColor(0x66fde047);
                paint.setStrokeWidth(1.2f * d);
                canvas.drawLine(w * 0.50f, h * 0.50f, w * 0.24f, h * 0.38f, paint);
                canvas.drawLine(w * 0.50f, h * 0.50f, w * 0.76f, h * 0.38f, paint);
                canvas.drawLine(w * 0.50f, h * 0.50f, w * 0.50f, h * 0.84f, paint);
                canvas.drawLine(w * 0.50f, h * 0.50f, w * 0.26f, h * 0.64f, paint);
                canvas.drawLine(w * 0.50f, h * 0.50f, w * 0.73f, h * 0.67f, paint);
                paint.setStyle(Paint.Style.FILL);
                paint.setColor(0xcce2e8f0);
                canvas.drawCircle(w * 0.50f, h * 0.50f, 4.2f * d, paint);
            }

            // Habitat pins & pulsing aura halos
            if (zoneNames.isEmpty()) {
                String label = "NO WILD HABITAT";
                paint.setTextSize(9.5f * d);
                paint.setTypeface(Typeface.DEFAULT_BOLD);
                paint.setTextAlign(Paint.Align.RIGHT);
                float tw = paint.measureText(label);
                float padX = 6f * d;
                float pillH = 15f * d;
                rf.set(w - 8f * d - tw - padX * 2f, h - 6f * d - pillH, w - 6f * d, h - 5f * d);
                paint.setStyle(Paint.Style.FILL);
                paint.setColor(0xb8081326);
                canvas.drawRoundRect(rf, 5f * d, 5f * d, paint);
                paint.setColor(0xffcbd5e1);
                canvas.drawText(label, w - 12f * d, h - 9f * d, paint);
            } else {
                for (String loc : zoneNames) {
                    float[] xy = kalosCoordsForZone(loc);
                    float px = xy[0] * w;
                    float py = xy[1] * h;
                    boolean focused = focusedZone != null && focusedZone.equalsIgnoreCase(loc);
                    paint.setStyle(Paint.Style.FILL);
                    if (focused) {
                        paint.setColor(0x6600d4ff);
                        canvas.drawCircle(px, py, 14f * d, paint);
                        paint.setColor(0x9938bdf8);
                        canvas.drawCircle(px, py, 9.5f * d, paint);
                        paint.setColor(0xfffde047);
                        canvas.drawCircle(px, py, 5.2f * d, paint);
                        paint.setStyle(Paint.Style.STROKE);
                        paint.setStrokeWidth(2.0f * d);
                        paint.setColor(0xffffffff);
                        canvas.drawCircle(px, py, 8.2f * d, paint);
                    } else {
                        paint.setColor(0x554ade80);
                        canvas.drawCircle(px, py, 10f * d, paint);
                        paint.setColor(0x7738bdf8);
                        canvas.drawCircle(px, py, 6.8f * d, paint);
                        paint.setColor(0xfffacc15);
                        canvas.drawCircle(px, py, 4.2f * d, paint);
                        paint.setStyle(Paint.Style.STROKE);
                        paint.setStrokeWidth(1.3f * d);
                        paint.setColor(0xff0f172a);
                        canvas.drawCircle(px, py, 4.2f * d, paint);
                    }
                }
                if (focusedZone != null && !focusedZone.isEmpty()) {
                    paint.setTextSize(9.5f * d);
                    paint.setTypeface(Typeface.DEFAULT_BOLD);
                    paint.setTextAlign(Paint.Align.LEFT);
                    float tw = paint.measureText(focusedZone);
                    float padX = 6f * d;
                    rf.set(6f * d, h - 22f * d, 6f * d + tw + padX * 2f, h - 5f * d);
                    paint.setStyle(Paint.Style.FILL);
                    paint.setColor(0xcc061326);
                    canvas.drawRoundRect(rf, 5f * d, 5f * d, paint);
                    paint.setStyle(Paint.Style.STROKE);
                    paint.setStrokeWidth(1f * d);
                    paint.setColor(0xff00d4ff);
                    canvas.drawRoundRect(rf, 5f * d, 5f * d, paint);
                    paint.setStyle(Paint.Style.FILL);
                    paint.setColor(0xffffffff);
                    canvas.drawText(focusedZone, 6f * d + padX, h - 9.5f * d, paint);
                }
                String label = zoneNames.size() + (zoneNames.size() == 1 ? " HABITAT PIN" : " HABITAT PINS");
                paint.setTextSize(9f * d);
                paint.setTypeface(Typeface.DEFAULT_BOLD);
                paint.setTextAlign(Paint.Align.RIGHT);
                float tw = paint.measureText(label);
                float padX = 6f * d;
                rf.set(w - 6f * d - tw - padX * 2f, 5f * d, w - 5f * d, 19f * d);
                paint.setStyle(Paint.Style.FILL);
                paint.setColor(0xb8081326);
                canvas.drawRoundRect(rf, 5f * d, 5f * d, paint);
                paint.setColor(0xffe0f2fe);
                canvas.drawText(label, w - 10f * d, 15f * d, paint);
            }
            canvas.restore();

            rf.set(0.6f * d, 0.6f * d, w - 0.6f * d, h - 0.6f * d);
            paint.setShader(null);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(1.2f * d);
            paint.setColor(0x8838bdf8);
            canvas.drawRoundRect(rf, 10f * d, 10f * d, paint);
        }
    }

    /** Crisp translucent-white 18-type vector emblem icons for Battle Move Cards. */
    private static final class TypeEmblemDrawable extends Drawable {
        private final int typeId;
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final RectF rf = new RectF();

        TypeEmblemDrawable(int typeId) {
            this.typeId = typeId;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;
            canvas.save();
            float s = Math.min(b.width(), b.height()) / 24f;
            canvas.translate(b.left + (b.width() - 24f * s) * 0.5f, b.top + (b.height() - 24f * s) * 0.5f);
            canvas.scale(s, s);
            drawEmblem(canvas);
            canvas.restore();
        }

        private void drawEmblem(Canvas c) {
            int col = 0xeaffffff;
            p.setColor(col);
            p.setStrokeCap(Paint.Cap.ROUND);
            p.setStrokeJoin(Paint.Join.ROUND);
            path.reset();

            switch (typeId) {
                case 0: { // Normal: concentric ring
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.4f);
                    c.drawCircle(12f, 12f, 7.5f, p);
                    p.setStyle(Paint.Style.FILL);
                    c.drawCircle(12f, 12f, 3.2f, p);
                    break;
                }
                case 1: { // Fighting: impact burst
                    p.setStyle(Paint.Style.FILL);
                    for (int i = 0; i < 8; i++) {
                        double a = i * (Math.PI / 4.0);
                        float r = (i % 2 == 0) ? 9.5f : 5.2f;
                        float x = 12f + (float) Math.cos(a) * r;
                        float y = 12f + (float) Math.sin(a) * r;
                        if (i == 0) path.moveTo(x, y); else path.lineTo(x, y);
                    }
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 2: { // Flying: swept wing
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(4f, 17f);
                    path.quadTo(6f, 6f, 20f, 5f);
                    path.quadTo(17f, 11f, 13f, 12f);
                    path.quadTo(16f, 13.5f, 17f, 16f);
                    path.quadTo(10f, 18f, 4f, 17f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 3: { // Poison: 3 toxic bubbles
                    p.setStyle(Paint.Style.FILL);
                    c.drawCircle(10f, 14f, 5f, p);
                    c.drawCircle(16.5f, 9f, 3.5f, p);
                    c.drawCircle(16f, 16.5f, 2.3f, p);
                    break;
                }
                case 4: { // Ground: layered ridges
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(3f, 18.5f);
                    path.lineTo(8.5f, 8.5f);
                    path.lineTo(13f, 14f);
                    path.lineTo(16f, 10f);
                    path.lineTo(21f, 18.5f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 5: { // Rock: faceted boulder
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(7f, 5f);
                    path.lineTo(17f, 6f);
                    path.lineTo(20.5f, 13f);
                    path.lineTo(15f, 19.5f);
                    path.lineTo(6.5f, 18.5f);
                    path.lineTo(3.5f, 11.5f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 6: { // Bug: beetle wings
                    p.setStyle(Paint.Style.FILL);
                    rf.set(5f, 7f, 11.4f, 19.5f);
                    c.drawOval(rf, p);
                    rf.set(12.6f, 7f, 19f, 19.5f);
                    c.drawOval(rf, p);
                    c.drawCircle(12f, 6f, 2.5f, p);
                    break;
                }
                case 7: { // Ghost: floating wisp
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(12f, 3.5f);
                    path.cubicTo(18f, 4f, 19.5f, 10f, 18f, 18.5f);
                    path.lineTo(14.8f, 16.2f);
                    path.lineTo(12f, 19.2f);
                    path.lineTo(9.2f, 16.2f);
                    path.lineTo(6f, 18.5f);
                    path.cubicTo(4.5f, 10f, 6f, 4f, 12f, 3.5f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 8: { // Steel: hex bolt / nut
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.6f);
                    for (int i = 0; i < 6; i++) {
                        double a = -Math.PI * 0.5 + i * (Math.PI / 3.0);
                        float x = 12f + (float) Math.cos(a) * 8f;
                        float y = 12f + (float) Math.sin(a) * 8f;
                        if (i == 0) path.moveTo(x, y); else path.lineTo(x, y);
                    }
                    path.close();
                    c.drawPath(path, p);
                    p.setStyle(Paint.Style.FILL);
                    c.drawCircle(12f, 12f, 2.8f, p);
                    break;
                }
                case 9: { // Fire: flame silhouette
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(12.5f, 3f);
                    path.cubicTo(17.5f, 7.5f, 19.5f, 12.5f, 17f, 17.5f);
                    path.cubicTo(15f, 20.5f, 9f, 20.5f, 7f, 17.5f);
                    path.cubicTo(4.5f, 13.5f, 7f, 9f, 9.5f, 6.8f);
                    path.cubicTo(9.5f, 9.5f, 11.2f, 10.5f, 12.2f, 9f);
                    path.cubicTo(13f, 7.2f, 12.5f, 5f, 12.5f, 3f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 10: { // Water: droplet
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(12f, 3.2f);
                    path.cubicTo(17.8f, 10.4f, 19f, 15.8f, 12f, 20.5f);
                    path.cubicTo(5f, 15.8f, 6.2f, 10.4f, 12f, 3.2f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 11: { // Grass: leaf
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(18.5f, 4.5f);
                    path.cubicTo(10f, 4.5f, 5f, 9.5f, 5.5f, 17.8f);
                    path.cubicTo(13.8f, 18.2f, 18.8f, 13.2f, 18.5f, 4.5f);
                    path.close();
                    c.drawPath(path, p);
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(1.6f);
                    c.drawLine(4.5f, 19.2f, 15f, 8.5f, p);
                    break;
                }
                case 12: { // Electric: lightning bolt
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(13.8f, 2.8f);
                    path.lineTo(6.2f, 13.2f);
                    path.lineTo(11.4f, 13.2f);
                    path.lineTo(9.6f, 21.2f);
                    path.lineTo(17.8f, 10.5f);
                    path.lineTo(12.6f, 10.5f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 13: { // Psychic: mystic eye
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.1f);
                    path.moveTo(3.2f, 12f);
                    path.quadTo(12f, 4.8f, 20.8f, 12f);
                    path.quadTo(12f, 19.2f, 3.2f, 12f);
                    path.close();
                    c.drawPath(path, p);
                    p.setStyle(Paint.Style.FILL);
                    c.drawCircle(12f, 12f, 3.2f, p);
                    break;
                }
                case 14: { // Ice: 6-point snowflake
                    p.setStyle(Paint.Style.STROKE);
                    p.setStrokeWidth(2.0f);
                    for (int i = 0; i < 3; i++) {
                        double a = i * (Math.PI / 3.0);
                        float dx = (float) Math.cos(a) * 8.5f;
                        float dy = (float) Math.sin(a) * 8.5f;
                        c.drawLine(12f - dx, 12f - dy, 12f + dx, 12f + dy, p);
                    }
                    p.setStyle(Paint.Style.FILL);
                    c.drawCircle(12f, 12f, 2.4f, p);
                    break;
                }
                case 15: { // Dragon: horned crest
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(6f, 4.5f);
                    path.lineTo(9.5f, 9f);
                    path.lineTo(14.5f, 9f);
                    path.lineTo(18f, 4.5f);
                    path.lineTo(19f, 13.5f);
                    path.lineTo(12f, 20.2f);
                    path.lineTo(5f, 13.5f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                case 16: { // Dark: crescent moon
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(16f, 4.5f);
                    path.cubicTo(9.5f, 5.5f, 6.2f, 11.5f, 9.2f, 16.5f);
                    path.cubicTo(11f, 19.2f, 14.5f, 20f, 17.8f, 18.8f);
                    path.cubicTo(12.2f, 18.5f, 10.5f, 13.5f, 12.2f, 8.8f);
                    path.cubicTo(13.1f, 6.6f, 14.5f, 5.3f, 16f, 4.5f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
                default: { // Fairy: 4-point sparkle star
                    p.setStyle(Paint.Style.FILL);
                    path.moveTo(12f, 3f);
                    path.quadTo(13.2f, 10.8f, 21f, 12f);
                    path.quadTo(13.2f, 13.2f, 12f, 21f);
                    path.quadTo(10.8f, 13.2f, 3f, 12f);
                    path.quadTo(10.8f, 10.8f, 12f, 3f);
                    path.close();
                    c.drawPath(path, p);
                    break;
                }
            }
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    private static final class BagPocketTabDrawable extends Drawable {
        private final float density;
        private final boolean selected;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final RectF cornerRf = new RectF();

        BagPocketTabDrawable(float density, boolean selected) {
            this.density = density;
            this.selected = selected;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;

            float pad = 1.0f * density;
            float l = b.left + pad;
            float t = b.top + pad;
            float r = b.right - (selected ? 0.5f * density : pad);
            float bot = b.bottom - pad;
            float w = r - l;
            float h = bot - t;
            if (w <= 4f || h <= 4f) return;

            path.reset();
            if (selected) {
                float rad = Math.min(10f * density, h * 0.42f);
                float tipW = Math.min(11f * density, w * 0.16f);
                float bodyRight = r - tipW;
                float midY = (t + bot) * 0.5f;

                path.moveTo(l + rad, t);
                path.lineTo(bodyRight, t);
                path.lineTo(r, midY);
                path.lineTo(bodyRight, bot);
                path.lineTo(l + rad, bot);
                cornerRf.set(l, bot - 2f * rad, l + 2f * rad, bot);
                path.arcTo(cornerRf, 90f, 90f, false);
                path.lineTo(l, t + rad);
                cornerRf.set(l, t, l + 2f * rad, t + 2f * rad);
                path.arcTo(cornerRf, 180f, 90f, false);
                path.close();

                paint.setStyle(Paint.Style.FILL);
                paint.setShader(new LinearGradient(0f, t, 0f, bot,
                        new int[]{0xff3b9eff, 0xff2272e6, 0xff1b5fd1}, null, Shader.TileMode.CLAMP));
                canvas.drawPath(path, paint);
                paint.setShader(null);

                // Subtle glossy top highlight
                canvas.save();
                canvas.clipPath(path);
                paint.setColor(0x28ffffff);
                canvas.drawRect(l, t, r, t + h * 0.42f, paint);
                canvas.restore();

                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1.2f, 1.3f * density));
                paint.setColor(0xff7dd3fc);
                canvas.drawPath(path, paint);
            } else {
                float rad = Math.min(9f * density, h * 0.40f);
                cornerRf.set(l, t, r, bot);
                path.addRoundRect(cornerRf, rad, rad, Path.Direction.CW);

                paint.setStyle(Paint.Style.FILL);
                paint.setShader(new LinearGradient(0f, t, 0f, bot, 0xff1b355e, 0xff122544, Shader.TileMode.CLAMP));
                canvas.drawPath(path, paint);
                paint.setShader(null);

                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1f, 1.0f * density));
                paint.setColor(0x4460a5fa);
                canvas.drawPath(path, paint);
            }
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** Angled pearl-white-to-navy Kalos Trainer Profile header banner matching Sheet 2 Screen 08. */
    private static final class TrainerProfileHeaderDrawable extends Drawable {
        private final float density;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path ribbonPath = new Path();

        TrainerProfileHeaderDrawable(float density) {
            this.density = density;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;

            float l = b.left;
            float t = b.top;
            float r = b.right;
            float bot = b.bottom;
            float w = r - l;
            float h = bot - t;

            // Full-width deep royal Kalos navy background
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(l, t, r, bot,
                    new int[]{0xff264c8c, 0xff1a3668, 0xff102347}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(l, t, r, bot, paint);
            paint.setShader(null);

            // Crisp pearl-white-to-ice-silver left ribbon with diagonal right slash
            float topCutX = l + w * 0.68f;
            float botCutX = l + w * 0.58f;
            ribbonPath.reset();
            ribbonPath.moveTo(l, t);
            ribbonPath.lineTo(topCutX, t);
            ribbonPath.lineTo(botCutX, bot);
            ribbonPath.lineTo(l, bot);
            ribbonPath.close();

            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(l, t, l, bot,
                    0xffffffff, 0xffe8eff7, Shader.TileMode.CLAMP));
            canvas.drawPath(ribbonPath, paint);
            paint.setShader(null);

            // Subtle metallic blue accent along the diagonal slash & bottom hairline
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.5f, 1.5f * density));
            paint.setColor(0xff60a5fa);
            canvas.drawLine(topCutX, t, botCutX, bot, paint);

            paint.setStrokeWidth(Math.max(1f, 1.0f * density));
            paint.setColor(0x9938bdf8);
            canvas.drawLine(l, bot - 0.5f * density, r, bot - 0.5f * density, paint);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** Gen 1 Kanto crimson-red metallic Pokédex hardware frame with speaker vent strip. */
    private static final class KantoPokedexChassisDrawable extends Drawable {
        private final float density;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF rf = new RectF();
        private final Path ventPlate = new Path();

        KantoPokedexChassisDrawable(float density) {
            this.density = density;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;

            float l = b.left;
            float t = b.top;
            float r = b.right;
            float bot = b.bottom;
            float rad = 14f * density;

            // Main metallic crimson body
            rf.set(l, t, r, bot);
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(l, t, l, bot,
                    new int[]{0xffd62d2d, 0xffb31d1d, 0xff7e1414}, null, Shader.TileMode.CLAMP));
            canvas.drawRoundRect(rf, rad, rad, paint);
            paint.setShader(null);

            // Top alloy specular lip
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.5f, 1.5f * density));
            paint.setColor(0x55fca5a5);
            canvas.drawLine(l + rad, t + 1.5f * density, r - rad, t + 1.5f * density, paint);

            // Outer dark protective rim
            rf.set(l + 0.5f * density, t + 0.5f * density, r - 0.5f * density, bot - 0.5f * density);
            paint.setStrokeWidth(Math.max(1.5f, 1.5f * density));
            paint.setColor(0xff181c24);
            canvas.drawRoundRect(rf, rad, rad, paint);

            // Bottom-right machined silver plate with 6 diagonal speaker vents
            float plateW = Math.min(82f * density, (r - l) * 0.16f);
            float plateH = 12f * density;
            float pxR = r - 18f * density;
            float pxL = pxR - plateW;
            float pyB = bot - 1.5f * density;
            float pyT = pyB - plateH;

            ventPlate.reset();
            ventPlate.moveTo(pxL + 7f * density, pyT);
            ventPlate.lineTo(pxR, pyT);
            ventPlate.lineTo(pxR - 5f * density, pyB);
            ventPlate.lineTo(pxL, pyB);
            ventPlate.close();

            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(pxL, pyT, pxL, pyB, 0xffcbd5e1, 0xff64748b, Shader.TileMode.CLAMP));
            canvas.drawPath(ventPlate, paint);
            paint.setShader(null);

            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.3f, 1.6f * density));
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setColor(0xff1e293b);
            for (int i = 0; i < 6; i++) {
                float vx = pxL + 14f * density + i * 9.5f * density;
                if (vx + 4f * density < pxR - 4f * density) {
                    canvas.drawLine(vx + 3.5f * density, pyT + 2.8f * density, vx, pyB - 2.8f * density, paint);
                }
            }
            paint.setStrokeCap(Paint.Cap.BUTT);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.OPAQUE; }
    }

    /** Aspect-preserving Gemini-rendered crimson hardware header with sapphire lens + LEDs. */
    private static final class KantoPokedexHeaderDrawable extends Drawable {
        private static final int SPLIT_SRC_X = 288;
        private final float density;
        private final Bitmap bmp;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        private final Rect src = new Rect();
        private final RectF dst = new RectF();
        private final Path clipPath = new Path();
        private final float[] radii;

        KantoPokedexHeaderDrawable(float density, Bitmap bmp) {
            this.density = density;
            this.bmp = bmp;
            float r = 12f * density;
            this.radii = new float[]{r, r, r, r, 4f * density, 4f * density, 4f * density, 4f * density};
        }

        @Override
        public void draw(Canvas canvas) {
            if (bmp == null || bmp.isRecycled()) return;
            Rect b = getBounds();
            int w = b.width();
            int h = b.height();
            if (w <= 0 || h <= 0) return;

            int bw = bmp.getWidth();
            int bh = bmp.getHeight();
            int splitX = Math.min(SPLIT_SRC_X, bw - 4);
            float leftW = Math.min(w * 0.45f, h * (splitX / (float) Math.max(1, bh)));

            canvas.save();
            clipPath.reset();
            dst.set(b.left, b.top, b.right, b.bottom);
            clipPath.addRoundRect(dst, radii, Path.Direction.CW);
            canvas.clipPath(clipPath);

            src.set(0, 0, splitX, bh);
            dst.set(b.left, b.top, b.left + leftW, b.bottom);
            canvas.drawBitmap(bmp, src, dst, paint);

            src.set(splitX, 0, bw, bh);
            dst.set(b.left + leftW - 1f, b.top, b.right, b.bottom);
            canvas.drawBitmap(bmp, src, dst, paint);
            canvas.restore();
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** Gen 1 Kanto cyan optical lens + Red / Yellow / Green indicator LED cluster. */
    private static final class KantoPokedexSensorView extends View {
        private final float density;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

        KantoPokedexSensorView(Context ctx) {
            super(ctx);
            this.density = ctx.getResources().getDisplayMetrics().density;
        }

        @Override
        protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
            int w = Math.round(92f * density);
            int h = Math.round(44f * density);
            setMeasuredDimension(w, h);
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float lensCx = 22f * density;
            float lensCy = 22f * density;
            float outerR = 20f * density;

            // Outer brushed-steel bezel rings
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(lensCx - outerR, lensCy - outerR, lensCx + outerR, lensCy + outerR,
                    0xfff1f5f9, 0xff64748b, Shader.TileMode.CLAMP));
            canvas.drawCircle(lensCx, lensCy, outerR, paint);
            paint.setShader(null);

            paint.setColor(0xff0f172a);
            canvas.drawCircle(lensCx, lensCy, outerR - 2.5f * density, paint);

            float glassR = outerR - 4f * density;
            paint.setShader(new RadialGradient(
                    lensCx - glassR * 0.28f, lensCy - glassR * 0.28f, glassR * 1.15f,
                    new int[]{0xffa5f3fc, 0xff06b6d4, 0xff0369a1, 0xff082f49},
                    new float[]{0f, 0.35f, 0.72f, 1f}, Shader.TileMode.CLAMP));
            canvas.drawCircle(lensCx, lensCy, glassR, paint);
            paint.setShader(null);

            // Crisp specular gleam inside lens
            paint.setColor(0xccffffff);
            canvas.drawCircle(lensCx - glassR * 0.34f, lensCy - glassR * 0.34f, glassR * 0.22f, paint);

            // Three glowing LEDs: Red, Yellow, Green
            int[] ledTops = {0xfff87171, 0xfffef08a, 0xff86efac};
            int[] ledBots = {0xffb91c1c, 0xffca8a04, 0xff15803d};
            float ledR = 4.6f * density;
            float ledY = 10f * density;
            for (int i = 0; i < 3; i++) {
                float lx = (49f + i * 14f) * density;
                paint.setColor(0xff1e293b);
                canvas.drawCircle(lx, ledY, ledR + 1.2f * density, paint);
                paint.setShader(new RadialGradient(lx - 1.5f * density, ledY - 1.5f * density, ledR * 1.2f,
                        ledTops[i], ledBots[i], Shader.TileMode.CLAMP));
                canvas.drawCircle(lx, ledY, ledR, paint);
                paint.setShader(null);
                paint.setColor(0xbbffffff);
                canvas.drawCircle(lx - 1.4f * density, ledY - 1.4f * density, 1.3f * density, paint);
            }
        }
    }

    /** Brushed silver chamfered LCD bezel surrounding the Companion dark-glass display cavity. */
    private static final class KantoPokedexLcdBezelDrawable extends Drawable {
        private final float density;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF rf = new RectF();

        KantoPokedexLcdBezelDrawable(float density) {
            this.density = density;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;

            float l = b.left;
            float t = b.top;
            float r = b.right;
            float bot = b.bottom;
            float rad = 12f * density;

            // Brushed metallic silver outer frame
            rf.set(l, t, r, bot);
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(l, t, l, bot,
                    new int[]{0xffcbd5e1, 0xff94a3b8, 0xff64748b}, null, Shader.TileMode.CLAMP));
            canvas.drawRoundRect(rf, rad, rad, paint);
            paint.setShader(null);

            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.2f, 1.2f * density));
            paint.setColor(0xff1e293b);
            canvas.drawRoundRect(rf, rad, rad, paint);

            // Inner chamfered dark LCD cavity
            float pad = 7f * density;
            float inRad = 8f * density;
            rf.set(l + pad, t + pad, r - pad, bot - pad);
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(0xff0b172c);
            canvas.drawRoundRect(rf, inRad, inRad, paint);

            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.2f, 1.2f * density));
            paint.setColor(0xff0f172a);
            canvas.drawRoundRect(rf, inRad, inRad, paint);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.OPAQUE; }
    }

    // =========================================================================
    // FIRST-TIME SETUP, GAME SETTINGS MODAL & MAIN MENU (SCREEN 09) HELPERS
    // =========================================================================

    /** Full-bleed dark emerald-navy tech circuit & hex honeycomb backdrop for First-Time Setup. */
    static Drawable firstTimeCircuitBackdrop(Context ctx) {
        return new FirstTimeCircuitBackdropDrawable(ctx.getResources().getDisplayMetrics().density);
    }

    /** Glowing teal-rimmed dark-glass central card for First-Time Setup. */
    static Drawable firstTimeGlassCard(Context ctx) {
        GradientDrawable base = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xeb0b1a26, 0xf207111a});
        base.setCornerRadius(dp(ctx, 16));
        base.setStroke(Math.max(2, dp(ctx, 1.5f)), 0xbb3ee0bd);
        return base;
    }

    /** Glowing emerald-cyan hexagonal Z emblem for First-Time Setup. */
    static View zygardeHexEmblemView(Context ctx, int sizeDp) {
        Drawable custom = optionalResDrawable(ctx, "first_time_z_emblem");
        if (custom != null) {
            return iconView(ctx, custom, sizeDp);
        }
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        iv.setImageDrawable(new ZygardeHexEmblemDrawable(ctx.getResources().getDisplayMetrics().density));
        int px = dp(ctx, sizeDp);
        iv.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        return iv;
    }

    /** Atmospheric Pokémon Z Title Screen Splash (Xerneas sapphire aurora + Yveltal crimson energy + Zygarde Z). */
    static Drawable titleScreenSplashDrawable(Context ctx) {
        Drawable custom = optionalResDrawable(ctx, "title_screen_splash");
        if (custom != null) {
            return custom;
        }
        return new TitleScreenSplashDrawable(ctx.getResources().getDisplayMetrics().density);
    }

    /** Translucent Gen 6 dark-glass modal backdrop for Game Settings & Standalone QoL. */
    static GradientDrawable settingsModalBg(Context ctx) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xf2102238, 0xf7091423});
        d.setCornerRadius(dp(ctx, 16));
        d.setStroke(Math.max(2, dp(ctx, 1.4f)), 0xff497eb0);
        return d;
    }

    /** Dark-glass notice banner inside Game Settings modal. */
    static GradientDrawable settingsNoticeBannerBg(Context ctx) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xe0162d49, 0xe811243b});
        d.setCornerRadius(dp(ctx, 10));
        d.setStroke(Math.max(1, dp(ctx, 1f)), 0xff3b6896);
        return d;
    }

    /** Dark-glass option row card inside Game Settings modal. */
    static GradientDrawable settingsOptionCardBg(Context ctx) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xe6142842, 0xee0f1e33});
        d.setCornerRadius(dp(ctx, 10));
        d.setStroke(Math.max(1, dp(ctx, 1f)), 0xff2b4b72);
        return d;
    }

    /** Recessed track behind segmented pills (Resolution / Tabs / Preset). */
    static GradientDrawable settingsSegmentTrackBg(Context ctx) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(0xd80b1729);
        d.setCornerRadius(dp(ctx, 9));
        d.setStroke(Math.max(1, dp(ctx, 1f)), 0xff31527a);
        return d;
    }

    /** Glowing cyan active segment / tab pill. */
    static GradientDrawable settingsSegmentActiveBg(Context ctx) {
        GradientDrawable d = new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xff2876a8, 0xff164e75});
        d.setCornerRadius(dp(ctx, 8));
        d.setStroke(Math.max(2, dp(ctx, 1.3f)), 0xff38bdf8);
        return d;
    }

    /** Glowing cyan circular gear icon badge for GAME SETTINGS header. */
    static View settingsGearBadgeView(Context ctx, int sizeDp) {
        FrameLayout badge = new FrameLayout(ctx);
        GradientDrawable ring = new GradientDrawable();
        ring.setShape(GradientDrawable.OVAL);
        ring.setGradientType(GradientDrawable.RADIAL_GRADIENT);
        ring.setColors(new int[]{0xff1c527a, 0xff0d2842});
        ring.setGradientRadius(dp(ctx, sizeDp * 0.55f));
        ring.setStroke(Math.max(2, dp(ctx, 1.5f)), 0xff38bdf8);
        badge.setBackground(ring);
        ImageView gear = iconView(ctx, ICON_SETTINGS, Math.max(14, sizeDp - 14), 0xffe0f2fe);
        badge.addView(gear, new FrameLayout.LayoutParams(
                dp(ctx, Math.max(14, sizeDp - 14)), dp(ctx, Math.max(14, sizeDp - 14)), Gravity.CENTER));
        int px = dp(ctx, sizeDp);
        badge.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        return badge;
    }

    /** Compact keycap badge + label for Settings / Main Menu controller legend. */
    static LinearLayout keycapChip(Context ctx, String keyText, String labelText) {
        LinearLayout chip = new LinearLayout(ctx);
        chip.setOrientation(LinearLayout.HORIZONTAL);
        chip.setGravity(Gravity.CENTER_VERTICAL);

        TextView key = new TextView(ctx);
        key.setText(keyText);
        key.setTextColor(0xffe2e8f0);
        key.setTextSize(10.5f);
        key.setTypeface(Typeface.DEFAULT_BOLD);
        key.setGravity(Gravity.CENTER);
        boolean roundKey = keyText.length() == 1;
        GradientDrawable kb = new GradientDrawable();
        kb.setColor(0xff102238);
        kb.setCornerRadius(dp(ctx, roundKey ? 10 : 5));
        kb.setStroke(Math.max(1, dp(ctx, 1f)), 0xff5a7a9e);
        key.setBackground(kb);
        key.setPadding(dp(ctx, roundKey ? 6 : 6), dp(ctx, 2), dp(ctx, roundKey ? 6 : 6), dp(ctx, 2));
        chip.addView(key);

        if (labelText != null && !labelText.isEmpty()) {
            TextView lbl = new TextView(ctx);
            lbl.setText(labelText);
            lbl.setTextColor(0xffcbd5e1);
            lbl.setTextSize(11.5f);
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
            lp.setMarginStart(dp(ctx, 5));
            chip.addView(lbl, lp);
        }
        return chip;
    }

    private static final class FirstTimeCircuitBackdropDrawable extends Drawable {
        private final float density;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path hexPath = new Path();

        FirstTimeCircuitBackdropDrawable(float density) {
            this.density = density;
        }

        private void drawHex(Canvas c, float cx, float cy, float r, boolean fillGlow, int strokeCol, int fillCol) {
            hexPath.reset();
            for (int i = 0; i < 6; i++) {
                double a = Math.toRadians(60 * i + 30);
                float x = cx + (float) (r * Math.cos(a));
                float y = cy + (float) (r * Math.sin(a));
                if (i == 0) hexPath.moveTo(x, y);
                else hexPath.lineTo(x, y);
            }
            hexPath.close();
            if (fillGlow) {
                paint.setStyle(Paint.Style.FILL);
                paint.setColor(fillCol);
                c.drawPath(hexPath, paint);
            }
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1f, 1.3f * density));
            paint.setColor(strokeCol);
            c.drawPath(hexPath, paint);
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            int w = b.width();
            int h = b.height();
            if (w <= 0 || h <= 0) return;

            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(0, 0, w, h,
                    new int[]{0xff05101a, 0xff091a26, 0xff06131c}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Subtle ambient emerald/cyan corner glows
            paint.setShader(new RadialGradient(w * 0.14f, h * 0.88f, Math.max(w, h) * 0.42f,
                    new int[]{0x4410b981, 0x00000000}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(new RadialGradient(w * 0.88f, h * 0.18f, Math.max(w, h) * 0.45f,
                    new int[]{0x3d2dd4bf, 0x00000000}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Fine dark tech grid
            float step = Math.max(18f, 24f * density);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(0.8f, 0.7f * density));
            paint.setColor(0x162dd4bf);
            for (float x = 0; x < w; x += step) canvas.drawLine(x, 0, x, h, paint);
            for (float y = 0; y < h; y += step) canvas.drawLine(0, y, w, y, paint);

            // Hex clusters (bottom-left & top-right)
            float hexR = Math.max(18f, 26f * density);
            float dx = hexR * 1.732f;
            float dy = hexR * 1.5f;
            for (int row = 0; row < 4; row++) {
                for (int col = 0; col < 4; col++) {
                    if (row + col > 4) continue;
                    float cx = w * 0.03f + col * dx + (row % 2) * (dx * 0.5f);
                    float cy = h * 0.96f - row * dy;
                    boolean lit = (row == 1 && col == 1) || (row == 0 && col == 2);
                    drawHex(canvas, cx, cy, hexR * 0.92f, lit, lit ? 0xaa34d399 : 0x332dd4bf, 0x2610b981);

                    float rx = w * 0.97f - col * dx - (row % 2) * (dx * 0.5f);
                    float ry = h * 0.12f + row * dy;
                    boolean litR = (row == 1 && col == 1) || (row == 2 && col == 0);
                    drawHex(canvas, rx, ry, hexR * 0.92f, litR, litR ? 0x8834d399 : 0x2c2dd4bf, 0x2210b981);
                }
            }

            // Crisp circuit traces
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1f, 1.2f * density));
            paint.setColor(0x4434d399);
            float[][] traces = {
                {0.02f, 0.25f, 0.12f, 0.25f, 0.16f, 0.30f},
                {0.05f, 0.42f, 0.14f, 0.42f, 0.19f, 0.37f},
                {0.82f, 0.68f, 0.91f, 0.68f, 0.95f, 0.63f},
                {0.78f, 0.85f, 0.89f, 0.85f, 0.93f, 0.90f},
            };
            for (float[] tr : traces) {
                Path p = new Path();
                p.moveTo(w * tr[0], h * tr[1]);
                p.lineTo(w * tr[2], h * tr[3]);
                p.lineTo(w * tr[4], h * tr[5]);
                canvas.drawPath(p, paint);
                paint.setStyle(Paint.Style.FILL);
                canvas.drawCircle(w * tr[4], h * tr[5], 2.5f * density, paint);
                paint.setStyle(Paint.Style.STROKE);
            }
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.OPAQUE; }
    }

    private static final class ZygardeHexEmblemDrawable extends Drawable {
        private final float density;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();

        ZygardeHexEmblemDrawable(float density) {
            this.density = density;
        }

        private void buildHex(float cx, float cy, float r) {
            path.reset();
            for (int i = 0; i < 6; i++) {
                double a = Math.toRadians(60 * i - 90);
                float x = cx + (float) (r * Math.cos(a));
                float y = cy + (float) (r * Math.sin(a));
                if (i == 0) path.moveTo(x, y);
                else path.lineTo(x, y);
            }
            path.close();
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            float w = b.width();
            float h = b.height();
            if (w <= 0 || h <= 0) return;
            float cx = w * 0.5f;
            float cy = h * 0.5f;
            float r = Math.min(w, h) * 0.44f;

            // Emerald aura halo
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new RadialGradient(cx, cy, r * 1.25f,
                    new int[]{0x8834d399, 0x3310b981, 0x00000000}, null, Shader.TileMode.CLAMP));
            canvas.drawCircle(cx, cy, r * 1.2f, paint);
            paint.setShader(null);

            // Outer glowing hex shield
            buildHex(cx, cy, r);
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(cx, cy - r, cx, cy + r,
                    new int[]{0xff0e2b36, 0xff071821}, null, Shader.TileMode.CLAMP));
            canvas.drawPath(path, paint);
            paint.setShader(null);

            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(2f, 2.2f * density));
            paint.setColor(0xff4ade80);
            canvas.drawPath(path, paint);

            // Inner honeycomb facet ring
            buildHex(cx, cy, r * 0.78f);
            paint.setStrokeWidth(Math.max(1f, 1.1f * density));
            paint.setColor(0x665eead4);
            canvas.drawPath(path, paint);

            // Metallic beveled Z glyph
            float zw = r * 0.52f;
            float zh = r * 0.58f;
            float bar = r * 0.18f;
            path.reset();
            path.moveTo(cx - zw, cy - zh);
            path.lineTo(cx + zw, cy - zh);
            path.lineTo(cx + zw, cy - zh + bar);
            path.lineTo(cx - zw * 0.35f, cy + zh - bar);
            path.lineTo(cx + zw, cy + zh - bar);
            path.lineTo(cx + zw, cy + zh);
            path.lineTo(cx - zw, cy + zh);
            path.lineTo(cx - zw, cy + zh - bar);
            path.lineTo(cx + zw * 0.35f, cy - zh + bar);
            path.lineTo(cx - zw, cy - zh + bar);
            path.close();

            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(cx - zw, cy - zh, cx + zw, cy + zh,
                    new int[]{0xff86efac, 0xff22c55e, 0xff14b8a6, 0xff0d9488}, null, Shader.TileMode.CLAMP));
            canvas.drawPath(path, paint);
            paint.setShader(null);

            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.5f, 1.8f * density));
            paint.setColor(0xffecfdf5);
            canvas.drawPath(path, paint);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    private static final class TitleScreenSplashDrawable extends Drawable {
        private final float density;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();

        TitleScreenSplashDrawable(float density) {
            this.density = density;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            float w = b.width();
            float h = b.height();
            if (w <= 0 || h <= 0) return;

            // Deep cosmic night canvas
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(0, 0, w, h,
                    new int[]{0xff050b18, 0xff0a1529, 0xff070d1b}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Xerneas Sapphire-Cyan Aura Rays (Left)
            paint.setShader(new RadialGradient(w * 0.18f, h * 0.42f, Math.max(w, h) * 0.55f,
                    new int[]{0x990284c7, 0x4438bdf8, 0x00000000}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Yveltal Crimson-Scarlet Aura Plumes (Right)
            paint.setShader(new RadialGradient(w * 0.84f, h * 0.44f, Math.max(w, h) * 0.55f,
                    new int[]{0x99dc2626, 0x44f43f5e, 0x00000000}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Zygarde Emerald Core Bloom (Center)
            paint.setShader(new RadialGradient(w * 0.50f, h * 0.56f, Math.max(w, h) * 0.42f,
                    new int[]{0x7710b981, 0x2a22c55e, 0x00000000}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Dynamic geometric aurora ribbons (Xerneas cyan antlers / Yveltal crimson wings feel)
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.5f, 2f * density));
            for (int i = 0; i < 6; i++) {
                float yOff = h * (0.20f + i * 0.08f);
                paint.setColor(0x3838bdf8);
                path.reset();
                path.moveTo(-w * 0.05f, yOff - h * 0.12f);
                path.quadTo(w * 0.25f, yOff + h * 0.05f, w * 0.46f, h * 0.45f);
                canvas.drawPath(path, paint);

                paint.setColor(0x38f87171);
                path.reset();
                path.moveTo(w * 1.05f, yOff - h * 0.10f);
                path.quadTo(w * 0.75f, yOff + h * 0.06f, w * 0.54f, h * 0.45f);
                canvas.drawPath(path, paint);
            }

            // Rising Zygarde Hex Cells around center-bottom
            float cellR = Math.max(12f, 16f * density);
            float[][] cells = {
                {0.44f, 0.74f}, {0.50f, 0.78f}, {0.56f, 0.74f},
                {0.47f, 0.67f}, {0.53f, 0.67f}, {0.50f, 0.60f}
            };
            for (float[] pt : cells) {
                float cx = w * pt[0];
                float cy = h * pt[1];
                path.reset();
                for (int k = 0; k < 6; k++) {
                    double a = Math.toRadians(60 * k + 30);
                    float x = cx + (float) (cellR * Math.cos(a));
                    float y = cy + (float) (cellR * Math.sin(a));
                    if (k == 0) path.moveTo(x, y); else path.lineTo(x, y);
                }
                path.close();
                paint.setStyle(Paint.Style.FILL);
                paint.setColor(0x2e22c55e);
                canvas.drawPath(path, paint);
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1f, 1.2f * density));
                paint.setColor(0x884ade80);
                canvas.drawPath(path, paint);
            }

            // Hero Upper-Center Pokémon Z Logo Cluster
            float logoCx = w * 0.50f;
            float logoCy = h * 0.27f;
            float zScale = Math.min(w, h) * 0.145f;

            // Glowing emerald hex behind Z
            path.reset();
            for (int i = 0; i < 6; i++) {
                double a = Math.toRadians(60 * i - 90);
                float x = logoCx + (float) (zScale * 1.15f * Math.cos(a));
                float y = logoCy + zScale * 0.42f + (float) (zScale * 1.15f * Math.sin(a));
                if (i == 0) path.moveTo(x, y); else path.lineTo(x, y);
            }
            path.close();
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(0x8806201a);
            canvas.drawPath(path, paint);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(2f, 2.2f * density));
            paint.setColor(0xcc34d399);
            canvas.drawPath(path, paint);

            // Stylized bold crystalline Z emblem
            float zTop = logoCy - zScale * 0.16f;
            float zBot = logoCy + zScale * 1.02f;
            float zLeft = logoCx - zScale * 0.64f;
            float zRight = logoCx + zScale * 0.64f;
            float bar = zScale * 0.23f;
            path.reset();
            path.moveTo(zLeft, zTop);
            path.lineTo(zRight, zTop);
            path.lineTo(zRight, zTop + bar);
            path.lineTo(logoCx - zScale * 0.18f, zBot - bar);
            path.lineTo(zRight, zBot - bar);
            path.lineTo(zRight, zBot);
            path.lineTo(zLeft, zBot);
            path.lineTo(zLeft, zBot - bar);
            path.lineTo(logoCx + zScale * 0.18f, zTop + bar);
            path.lineTo(zLeft, zTop + bar);
            path.close();

            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(zLeft, zTop, zRight, zBot,
                    new int[]{0xffbbf7d0, 0xff22c55e, 0xff06b6d4, 0xff16a34a}, null, Shader.TileMode.CLAMP));
            canvas.drawPath(path, paint);
            paint.setShader(null);

            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(2f, 2.5f * density));
            paint.setColor(0xff0f172a);
            canvas.drawPath(path, paint);
            paint.setStrokeWidth(Math.max(1f, 1.2f * density));
            paint.setColor(0xeeecfdf5);
            canvas.drawPath(path, paint);

            // Wordmark "POKÉMON" above the Z
            paint.setStyle(Paint.Style.FILL_AND_STROKE);
            paint.setTextAlign(Paint.Align.CENTER);
            paint.setTypeface(Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD_ITALIC));
            float textSize = Math.max(26f * density, Math.min(w, h) * 0.095f);
            paint.setTextSize(textSize);
            float titleY = logoCy - zScale * 0.34f;
            // Royal navy outline + bright gold fill
            paint.setColor(0xff1d4ed8);
            paint.setStrokeWidth(textSize * 0.17f);
            paint.setStyle(Paint.Style.STROKE);
            canvas.drawText("Pokémon", logoCx, titleY, paint);
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(logoCx, titleY - textSize, logoCx, titleY,
                    new int[]{0xfffef08a, 0xfffacc15, 0xffeab308}, null, Shader.TileMode.CLAMP));
            canvas.drawText("Pokémon", logoCx, titleY, paint);
            paint.setShader(null);

            // Subtle bottom vignette for crisp foreground cards
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(0, h * 0.55f, 0, h,
                    new int[]{0x00040914, 0xc8040914}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(0, h * 0.55f, w, h, paint);
            paint.setShader(null);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.OPAQUE; }
    }

    private static final class KalosBackdropDrawable extends Drawable {
        private final float density;
        private final int topColor;
        private final int botColor;
        private final int accentColor;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

        KalosBackdropDrawable(float density, int topColor, int botColor, int accentColor) {
            this.density = density;
            this.topColor = topColor;
            this.botColor = botColor;
            this.accentColor = accentColor;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            float w = b.width();
            float h = b.height();
            if (w <= 0f || h <= 0f) return;

            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(0, 0, 0, h,
                    new int[]{topColor, botColor}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Soft top-right radial halo
            int glowCol = (accentColor & 0x00FFFFFF) | 0x22000000;
            paint.setShader(new RadialGradient(w * 0.85f, h * 0.12f, Math.max(w, h) * 0.55f,
                    new int[]{glowCol, 0x00000000}, null, Shader.TileMode.CLAMP));
            canvas.drawRect(b, paint);
            paint.setShader(null);

            // Subtle Kalos diagonal tech lattice
            float step = Math.max(22f, 26f * density);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(0.8f, 0.8f * density));
            paint.setColor(0x0a7dd3fc);
            for (float x = -h; x < w + h; x += step) {
                canvas.drawLine(x, 0, x + h * 0.55f, h, paint);
            }

            // Faint stylized Poké Ball watermark in lower-right
            float pr = Math.min(w, h) * 0.28f;
            float cx = w * 0.88f;
            float cy = h * 0.86f;
            paint.setColor(0x0bffffff);
            paint.setStrokeWidth(Math.max(3f, 5f * density));
            canvas.drawCircle(cx, cy, pr, paint);
            canvas.drawCircle(cx, cy, pr * 0.30f, paint);
            canvas.drawLine(cx - pr, cy, cx - pr * 0.30f, cy, paint);
            canvas.drawLine(cx + pr * 0.30f, cy, cx + pr, cy, paint);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.OPAQUE; }
    }

    /** Shaded matte open Poké Ball vector emblem for empty party slots (fallback until custom PNG). */
    private static final class EmptyPartyPokeballDrawable extends Drawable {
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF rf = new RectF();

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.width() <= 0 || b.height() <= 0) return;
            float size = Math.min(b.width(), b.height());
            float cx = b.exactCenterX();
            float cy = b.exactCenterY() + size * 0.08f;
            float r = size * 0.34f;

            // Lower recessed half-sphere cradle
            rf.set(cx - r, cy - r, cx + r, cy + r);
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(cx, cy - r * 0.2f, cx, cy + r,
                    0xff253957, 0xff111c2e, Shader.TileMode.CLAMP));
            canvas.drawArc(rf, 0f, 180f, true, paint);
            paint.setShader(null);

            // Inner dark cradle opening ellipse
            rf.set(cx - r, cy - r * 0.28f, cx + r, cy + r * 0.28f);
            paint.setColor(0xff09111f);
            canvas.drawOval(rf, paint);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.5f, size * 0.032f));
            paint.setColor(0xff3b5275);
            canvas.drawOval(rf, paint);

            // Tilted hinged open upper lid (soft muted red-slate)
            canvas.save();
            canvas.rotate(-28f, cx - r * 0.72f, cy - r * 0.04f);
            rf.set(cx - r, cy - r * 1.12f, cx + r, cy + r * 0.88f);
            paint.setStyle(Paint.Style.FILL);
            paint.setShader(new LinearGradient(cx - r, cy - r, cx + r, cy,
                    0xff5e2c3e, 0xff2c1a28, Shader.TileMode.CLAMP));
            canvas.drawArc(rf, 180f, 180f, true, paint);
            paint.setShader(null);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(Math.max(1.4f, size * 0.03f));
            paint.setColor(0xff783c52);
            canvas.drawArc(rf, 180f, 180f, true, paint);
            canvas.restore();

            // Center silver latch button on front cradle rim
            float btnR = r * 0.24f;
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(0xff142238);
            canvas.drawCircle(cx, cy + r * 0.10f, btnR * 1.28f, paint);
            paint.setColor(0xff475f82);
            canvas.drawCircle(cx, cy + r * 0.10f, btnR, paint);
            paint.setColor(0xff2a3d5a);
            canvas.drawCircle(cx, cy + r * 0.10f, btnR * 0.52f, paint);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter colorFilter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }
}
