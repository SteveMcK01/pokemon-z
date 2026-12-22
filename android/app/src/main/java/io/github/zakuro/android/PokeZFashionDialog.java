package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.lang.ref.WeakReference;
import org.json.JSONObject;

/**
 * Gen 6-styled Kalos Wardrobe Studio for Pokémon X & Y:
 * Live & offline Trainer outfit customization (Calem / Serena), 5 curated Style Presets,
 * PKForge-safe All-Boutique Unlocker, and HD No Outlines + Turbo Movement / Texture Pack controls.
 */
final class PokeZFashionDialog {
    static {
        System.loadLibrary("zakuro_android");
    }

    static native String nativeLiveFashionJson();
    static native void nativeRequestLiveFashion();
    static native void nativeApplyLiveFashion(String fieldsJson);
    static native String nativeInspectSaveFashion(String mainPath);
    static native String nativeApplySaveFashion(String mainPath, String fieldsJson);
    static native String nativeUnlockBoutiqueClothes(String mainPath);
    static native String nativeCustomAssetsStatusJson();
    static native void nativeGrantSkateboardLive();
    static native String nativeImportSmWalkPackFd(int fd, String filesDir);
    static native String nativeSmWalkPackStatusJson(String filesDir);

    static final int REQ_SM_WALK_PACK = 0x5A4D;
    private static volatile WeakReference<TextView> sSmStatusTv;
    private static volatile Palette sSmPalette;
    private static volatile WeakReference<Runnable> sOnSmImportDone;

    static void setOnSmImportCompleted(Runnable callback) {
        sOnSmImportDone = callback == null ? null : new WeakReference<>(callback);
    }

    static boolean handleActivityResult(Activity act, int requestCode, int resultCode, Intent data) {
        if (requestCode != REQ_SM_WALK_PACK) return false;
        if (resultCode != Activity.RESULT_OK || data == null || data.getData() == null) return true;
        final Uri uri = data.getData();
        final Handler h = new Handler(Looper.getMainLooper());
        Toast.makeText(act, "Scanning Sun/Moon / USUM Walk/Run animations...", Toast.LENGTH_LONG).show();
        new Thread(() -> {
            String msg;
            boolean ok = false;
            try (ParcelFileDescriptor pfd = act.getContentResolver().openFileDescriptor(uri, "r")) {
                if (pfd == null) throw new IllegalStateException("Cannot open selected file");
                String filesDir = act.getFilesDir().getAbsolutePath();
                String raw = nativeImportSmWalkPackFd(pfd.detachFd(), filesDir);
                JSONObject res = new JSONObject(raw == null ? "{}" : raw);
                ok = res.optBoolean("ok", false);
                msg = res.optString(ok ? "message" : "error",
                        ok ? "Imported Walk/Run pack!" : "Import failed");
            } catch (Exception e) {
                msg = "Walk/Run import failed: " + e.getMessage();
            }
            final String toastMsg = msg;
            final boolean finalOk = ok;
            final String statusRaw = nativeSmWalkPackStatusJson(act.getFilesDir().getAbsolutePath());
            h.post(() -> {
                Toast.makeText(act, toastMsg, Toast.LENGTH_LONG).show();
                TextView tv = sSmStatusTv != null ? sSmStatusTv.get() : null;
                if (tv != null) {
                    try {
                        JSONObject st = new JSONObject(statusRaw == null ? "{}" : statusRaw);
                        tv.setText(st.optString("status", toastMsg));
                        boolean imp = st.optBoolean("imported", finalOk);
                        Palette pal = sSmPalette;
                        tv.setTextColor(imp ? KALOS_GOLD : (pal != null ? pal.muted : 0xffaaaaaa));
                    } catch (Exception ignored) {
                    }
                }
                Runnable cb = sOnSmImportDone != null ? sOnSmImportDone.get() : null;
                if (cb != null) cb.run();
            });
        }, "zakuro-sm-import").start();
        return true;
    }

    private static final int KALOS_NAVY = 0xff18325a;
    private static final int KALOS_BLUE = 0xff2563eb;
    private static final int KALOS_GOLD = 0xffeab308;

    private static final int[] SKIN_IDS = {0, 1, 2, 3};
    private static final String[] SKIN_NAMES = {"Fair / Pale", "Light", "Medium Tan", "Deep Tan"};

    private static final int[] HAIR_COLOR_IDS = {0, 1, 2, 3, 4};
    private static final String[] HAIR_COLOR_NAMES = {"Black", "Brown", "Honey Blonde", "Orange", "Platinum Blond"};

    private static final int[] CONTACT_COLOR_IDS = {0, 1, 2, 3, 4};
    private static final String[] CONTACT_COLOR_NAMES = {"Brown", "Hazel", "Standard", "Green", "Blue"};

    // Male (Calem) curated non-glitched IDs from PKHeX TrainerFashion6.cs (ID 0 is Bald under hats)
    private static final int[] M_HAIR_STYLE_IDS = {1, 2, 3, 4};
    private static final String[] M_HAIR_STYLE_NAMES = {"Medium", "Medium Perm", "Short", "Very Short"};
    private static final int[] M_HAIR_FRONT_IDS = {1};
    private static final String[] M_HAIR_FRONT_NAMES = {"Default Hair"};

    private static final int[] M_HAT_IDS = {
        0, 2, 3, 4, 5, 7, 8, 9, 10, 12, 13, 14, 15, 17, 18, 19, 20, 21, 22, 23
    };
    private static final String[] M_HAT_NAMES = {
        "No Hat", "Logo Cap (Black)", "Logo Cap (Blue)", "Logo Cap (Red)", "Logo Cap (Green)",
        "Fedora (Red)", "Fedora (Gray)", "Fedora (Black)", "Checkered Fedora (Black)",
        "Outdoors Cap (Red)", "Outdoors Cap (Black)", "Outdoors Cap (Olive)", "Outdoors Cap (Beige)",
        "Knit Cap (White)", "Knit Cap (Black)", "Knit Cap (Orange)", "Knit Cap (Purple)",
        "Camo Cap (Olive)", "Camo Cap (Aqua)", "Bamboo Sprig Hat"
    };

    private static final int[] M_HAT_ACC_IDS = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12};
    private static final String[] M_HAT_ACC_NAMES = {
        "None", "Button Pin (Gray)", "Button Pin (Pink)", "Button Pin (Purple)",
        "Button Pin (Yellow)", "Button Pin (Lime)", "Wide Shades (Black)",
        "Wide Shades (Yellow)", "Wide Shades (Red)", "Wide Shades (White)",
        "Feather Pin (Black)", "Feather Pin (Red)", "Feather Pin (Green)"
    };

    private static final int[] M_TOP_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
        24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35
    };
    private static final String[] M_TOP_NAMES = {
        "Default", "Zipped Jacket (Blue)", "Zipped Jacket (Red)", "Zipped Jacket (Green)",
        "Zipped Jacket (Black)", "Zipped Jacket (Navy)", "Zipped Jacket (Orange)",
        "Down Jacket (Black)", "Down Jacket (Red)", "Down Jacket (Aqua)", "Pajama Top",
        "Striped Shirt Combo (Purple)", "Striped Shirt Combo (Red)", "Striped Shirt Combo (Aqua)",
        "Striped Shirt Combo (Pale Pink)", "Plaid Shirt Combo (Red)", "Plaid Shirt Combo (Gray)",
        "Zipped Shirt Combo (Black)", "Zipped Shirt Combo (White)", "Hoodie (Olive)",
        "Hoodie (Aqua)", "Hoodie (Yellow)", "V-Neck Tee (Black)", "V-Neck Tee (White)",
        "V-Neck Tee (Pink)", "V-Neck Tee (Aqua)", "Logo Tee (White)", "Logo Tee (Orange)",
        "Logo Tee (Green)", "Logo Tee (Blue)", "Logo Tee (Yellow)",
        "Splatter Paint Tee (Black)", "Splatter Paint Tee (Red)", "Splatter Paint Tee (Purple)",
        "King T-Shirt", "Twin T-Shirt"
    };

    private static final int[] M_BOTTOM_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17
    };
    private static final String[] M_BOTTOM_NAMES = {
        "Default", "Chinos (Black)", "Chinos (Beige)", "Checked Pants (Red)", "Checked Pants (Gray)",
        "Cuffed Jeans", "Damaged Jeans", "Vinyl Pants", "Pajama Pants",
        "Short Cargo Pants (Black)", "Short Cargo Pants (Olive)", "Short Cargo Pants (Purple)",
        "Skinny Jeans (Blue)", "Skinny Jeans (Brown)", "Skinny Jeans (Beige)",
        "Skinny Jeans (Red)", "Camo Pants (Green)", "Camo Pants (Gray)"
    };

    private static final int[] M_SOCK_IDS = {0, 1, 2, 3, 4};
    private static final String[] M_SOCK_NAMES = {
        "No Socks", "Ankle Socks (Black)", "Ankle Socks (Red)", "Ankle Socks (Green)", "Ankle Socks (Purple)"
    };

    private static final int[] M_SHOE_IDS = {1, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13};
    private static final String[] M_SHOE_NAMES = {
        "Barefoot", "Short Boots (Black)", "Short Boots (Red)", "Short Boots (Brown)",
        "Loafers (Brown)", "Loafers (Black)", "Sneakers (Black)", "Sneakers (White)",
        "Sneakers (Red)", "Sneakers (Blue)", "Sneakers (Yellow)"
    };

    private static final int[] M_BAG_IDS = {0, 1, 2, 3, 4, 5, 6, 7};
    private static final String[] M_BAG_NAMES = {
        "No Bag", "Two-Tone Bag (Black)", "Two-Tone Bag (Red)", "Two-Tone Bag (Olive)",
        "Two-Tone Bag (Aqua)", "Two-Tone Bag (Orange)", "Messenger Bag (Black)", "Messenger Bag (Brown)"
    };

    // Female (Serena) curated non-glitched IDs from PKHeX TrainerFashion6.cs
    private static final int[] F_HAIR_STYLE_IDS = {0, 1, 2, 3, 4, 5, 6};
    private static final String[] F_HAIR_STYLE_NAMES = {"Default", "Bob", "Long", "Medium", "Ponytail", "Short", "Pigtails"};
    private static final int[] F_HAIR_FRONT_IDS = {0, 1, 2};
    private static final String[] F_HAIR_FRONT_NAMES = {"Default", "Bangs", "Sideswept"};

    private static final int[] F_HAT_IDS = {
        0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15, 16, 17, 18, 20, 21, 22, 23, 24,
        26, 27, 28, 29, 30, 31
    };
    private static final String[] F_HAT_NAMES = {
        "No Hat", "Felt Hat (Black)", "Felt Hat (White)", "Felt Hat (Gray)", "Felt Hat (Navy Blue)",
        "Felt Hat (Brown)", "Felt Hat (Pink)", "Felt Hat (Pale Pink)", "Felt Hat (Beige)",
        "Felt Hat (Aqua)", "Boater (Red)", "Boater (Blue)", "Sports Cap (Aqua)",
        "Sports Cap (Yellow)", "Sports Cap (Green)", "Logo Cap (Pink)", "Logo Cap (Black)",
        "Cycling Cap (Blue)", "Cycling Cap (White)", "Cycling Cap (Beige)",
        "Exotic Cap (Brown)", "Exotic Cap (Purple)", "Fedora (White)", "Fedora (Brown)",
        "Fedora (Red)", "Fedora (Yellow)", "Fedora (Green)", "Fedora (Purple)"
    };

    private static final int[] F_HAT_ACC_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24
    };
    private static final String[] F_HAT_ACC_NAMES = {
        "None", "Button Pin (Gray)", "Button Pin (Pink)", "Button Pin (Purple)",
        "Button Pin (Yellow)", "Button Pin (Lime)", "Flower Pin (Pink)", "Flower Pin (Pale Pink)",
        "Flower Pin (Yellow)", "Flower Pin (Aqua)", "Wide Shades (White)", "Wide Shades (Red)",
        "Wide Shades (Blue)", "Wide Shades (Yellow)", "Metal Pin (Gold)", "Metal Pin (Silver)",
        "Metal Pin (Black)", "Hat Ribbon (Black)", "Hat Ribbon (Red)", "Hat Ribbon (White)",
        "Hat Ribbon (Blue)", "Hat Ribbon (Pale Pink)", "Feather Pin (Black)",
        "Feather Pin (Red)", "Feather Pin (Green)"
    };

    private static final int[] F_TOP_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
        24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35
    };
    private static final String[] F_TOP_NAMES = {
        "None", "Ruffled Camisole (Pale Pink)", "Ruffled Camisole (Aqua)", "Ruffled Camisole (Yellow)",
        "Ruffled Tank Top (Black)", "Striped Tank Top (Black)", "Striped Tank Top (Blue)",
        "Striped Tank Top (Pink)", "Midriff Halter Top (Aqua)", "Midriff Halter Top (Orange)",
        "Sleeveless Turtleneck (Black)", "Sleeveless Turtleneck (White)", "Pajama Top",
        "Short Parka (Red)", "Short Parka (Pink)", "Short Parka (Lime)", "Short Parka (Blue)",
        "Tie-Neck Blouse (Red)", "Tie-Neck Blouse (Gray)", "Ribbon Smock (Brown)",
        "Ribbon Smock (Pale Pink)", "Ribbon Smock (Yellow)", "Ribbon Smock (Purple)",
        "Exotic Top (Lime)", "Exotic Top (Orange)", "Scarf Top (Yellow)", "Scarf Top (Pale Pink)",
        "Scarf Top (Purple)", "Glitzy Scarf Top", "Shirt & Tie (Gray)", "Shirt & Tie (Green)",
        "Shirt & Tie (Blue)", "Poké Ball Tee (Aqua)", "Poké Ball Tee (Purple)",
        "Poké Ball Tee (Yellow)", "Poké Ball Tee (Green)"
    };

    private static final int[] F_DRESS_IDS = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10};
    private static final String[] F_DRESS_NAMES = {
        "No One-Piece / Use Top+Bottom", "Single-Front Coat Dress", "Double-Front Coat Dress",
        "Trench Coat (Beige)", "Trench Coat (Black)", "Sundae Dress", "Frilly Dress",
        "Sparkly Bolero Dress", "Little Black Dress", "High-Waisted Outfit (Black)",
        "High-Waisted Outfit (White)"
    };

    private static final int[] F_BOTTOM_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
        24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45
    };
    private static final String[] F_BOTTOM_NAMES = {
        "None", "Denim Miniskirt (Blue)", "Denim Miniskirt (Olive)", "Denim Miniskirt (Black)",
        "Scalloped Skirt (Orange)", "Scalloped Skirt (Red)", "Skinny Jeans (Aqua)",
        "Skinny Jeans (White)", "Skinny Jeans (Olive)", "Skinny Jeans (Blue)",
        "Skinny Jeans (Beige)", "Skinny Jeans (Black)", "Skinny Jeans (Red)", "Damaged Skinny Jeans",
        "Accented Jeans (Blue)", "Accented Jeans (Yellow)", "Accented Jeans (Red)",
        "Accented Jeans (Lime)", "Bold Striped Pants (Gray)", "Bold Striped Pants (Green)",
        "Bold Striped Pants (Blue)", "Pajama Pants", "Pleated Skirt (Black)",
        "Pleated Skirt (White)", "Pleated Skirt (Red)", "Pleated Skirt (Blue)",
        "Striped Pleated Skirt (Pink)", "Striped Pleated Skirt (Aqua)",
        "Striped Pleated Skirt (Yellow)", "Pleated Kilt Skirt (Gray)",
        "Pleated Kilt Skirt (Red)", "Scalloped Tiered Skirt (Pink)",
        "Scalloped Tiered Skirt (Yellow)", "Scalloped Tiered Skirt (White)",
        "Tiered Satin Skirt (Purple)", "Tiered Satin Skirt (White)", "Jean Shorts (Gray)",
        "Jean Shorts (Aqua)", "Jean Shorts (White)", "Jean Shorts (Brown)", "Jean Shorts (Black)",
        "Jean Shorts (Pink)", "Jean Shorts (Orange)", "Damaged Jean Shorts",
        "Cross-Laced Shorts (Olive)", "Cross-Laced Shorts (Brown)"
    };

    private static final int[] F_SOCK_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26
    };
    private static final String[] F_SOCK_NAMES = {
        "Default", "Knee Socks (Black)", "Knee Socks (White)", "Knee Socks (Red)",
        "Knee Socks (Blue)", "Knee Socks (Green)", "Knee Socks (Pink)", "Knee Socks (Yellow)",
        "No Socks", "OTK Socks (Black)", "OTK Socks (White)", "OTK Socks (Green)",
        "OTK Socks (Gray)", "OTK Socks (Pink)", "OTK Socks (Red)", "OTK Socks (Brown)",
        "Single-Stripe OTK Socks", "Wide-Stripe OTK (Black)", "Wide-Stripe OTK (Pale Pink)",
        "Punk OTK Socks", "Camo OTK Socks", "Leggings", "Tights (Black)", "Tights (Orange)",
        "Tights (Pale Pink)", "Tights (Navy Blue)", "Tights (Pink)"
    };

    private static final int[] F_SHOE_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26
    };
    private static final String[] F_SHOE_NAMES = {
        "Default", "Riding Boots (Pink)", "Riding Boots (Black)", "Riding Boots (White)",
        "Riding Boots (Gray)", "Riding Boots (Brown)", "Riding Boots (Beige)",
        "Laced Boots (Brown)", "Laced Boots (Black)", "Zipped Boots", "Barefoot",
        "High Tops (Black)", "High Tops (Pink)", "High Tops (Yellow)", "High Tops (Purple)",
        "Bow Shoes (Black)", "Bow Shoes (Brown)", "Saddle Shoes (White)", "Saddle Shoes (Brown)",
        "Saddle Shoes (Navy)", "Mary Janes (Black)", "Mary Janes (Red)", "Mary Janes (Purple)",
        "Mary Janes (White)", "Mary Janes (Pale Pink)", "Mary Janes (Aqua)"
    };

    private static final int[] F_BAG_IDS = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16
    };
    private static final String[] F_BAG_NAMES = {
        "No Bag", "Tote Bag (Pink)", "Tote Bag (Red)", "Tote Bag (Orange)", "Tote Bag (Yellow)",
        "Tote Bag (White)", "Enamel Purse (Red)", "Enamel Purse (Blue)", "Ribbon Purse (Pale Pink)",
        "Ribbon Purse (Aqua)", "Strappy Purse (Black)", "Strappy Purse (Brown)",
        "Strappy Purse (Beige)", "Strappy Purse (Purple)", "Strappy Purse (White)",
        "Tassel Purse (Purple)", "Tassel Purse (Green)"
    };

    private final Activity activity;
    private final Palette p;
    private final String titleId;
    private final boolean gameRunning;
    private final Runnable onConfigReload;
    private final Handler ui = new Handler(Looper.getMainLooper());

    private android.app.Dialog dialog;
    private LinearLayout bodyHost;
    private TextView headerSub;
    private JSONObject snap;
    private PokeZConfig cfg;

    // Spinners bound to current gender
    private int curGender = 0;
    private Spinner spSkin, spHairColor, spHairStyle, spHairFront, spContactColor;
    private Spinner spHat, spHatAcc, spTop, spDress, spBottom, spSocks, spShoes, spBag;
    private CheckBox cbContacts;

    static void show(
            Activity activity,
            Palette p,
            String titleId,
            boolean gameRunning,
            Runnable onConfigReload,
            Runnable onDismiss) {
        new PokeZFashionDialog(activity, p, titleId, gameRunning, onConfigReload).open(onDismiss);
    }

    private PokeZFashionDialog(
            Activity activity,
            Palette p,
            String titleId,
            boolean gameRunning,
            Runnable onConfigReload) {
        this.activity = activity;
        this.p = p;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(java.util.Locale.ROOT);
        this.gameRunning = gameRunning;
        this.onConfigReload = onConfigReload;
        this.cfg = PokeZConfig.load(activity);
    }

    private int dp(int n) {
        return p.dp(n);
    }

    private TextView label(String text, float sp, int color, boolean bold) {
        TextView tv = new TextView(activity);
        tv.setText(text);
        tv.setTextSize(sp);
        tv.setTextColor(color);
        if (bold) tv.setTypeface(Typeface.DEFAULT_BOLD);
        return tv;
    }

    private LinearLayout card() {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(dp(12), dp(10), dp(12), dp(10));
        box.setBackground(p.shape(Palette.SECONDARY, KALOS_BLUE, 1, 10));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.bottomMargin = dp(8);
        box.setLayoutParams(lp);
        return box;
    }

    private Spinner makeSpinner(String[] labels) {
        Spinner sp = new Spinner(activity);
        ArrayAdapter<String> ad = new ArrayAdapter<String>(
                activity, android.R.layout.simple_spinner_dropdown_item, labels) {
            @Override
            public View getView(int pos, View conv, ViewGroup parent) {
                TextView tv = (TextView) super.getView(pos, conv, parent);
                tv.setTextColor(p.ink);
                return tv;
            }
        };
        sp.setAdapter(ad);
        return sp;
    }

    private void addPickerRow(LinearLayout parent, String caption, Spinner sp) {
        LinearLayout row = new LinearLayout(activity);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, dp(2), 0, dp(2));
        row.addView(label(caption, 12, p.muted, true), new LinearLayout.LayoutParams(dp(106), -2));
        row.addView(sp, new LinearLayout.LayoutParams(0, -2, 1f));
        parent.addView(row);
    }

    private void selectById(Spinner sp, int[] ids, int targetId) {
        if (sp == null) return;
        for (int i = 0; i < ids.length; i++) {
            if (ids[i] == targetId) {
                sp.setSelection(i);
                return;
            }
        }
        sp.setSelection(0);
    }

    private int selectedId(Spinner sp, int[] ids) {
        if (sp == null) return 0;
        int pos = sp.getSelectedItemPosition();
        return (pos >= 0 && pos < ids.length) ? ids[pos] : ids[0];
    }

    private void open(Runnable onDismiss) {
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(PokeZTheme.BG_CANVAS);
        root.setPadding(dp(14), dp(12), dp(14), dp(10));

        LinearLayout header = new LinearLayout(activity);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(dp(14), dp(10), dp(14), dp(10));
        GradientDrawable hbg = new GradientDrawable();
        hbg.setColor(KALOS_NAVY);
        hbg.setCornerRadius(dp(12));
        hbg.setStroke(dp(1), KALOS_BLUE);
        header.setBackground(hbg);
        LinearLayout hdrCol = new LinearLayout(activity);
        hdrCol.setOrientation(LinearLayout.VERTICAL);
        hdrCol.addView(label("Kalos Wardrobe Studio · X / Y", 17, 0xffffffff, true));
        headerSub = label(gameRunning ? "Reading live trainer wardrobe…" : "Reading saved main file…",
                12, 0xffbfdbfe, false);
        hdrCol.addView(headerSub);
        header.addView(hdrCol, new LinearLayout.LayoutParams(0, -2, 1f));
        TextView closeBtn = new TextView(activity);
        closeBtn.setText("✕ Close");
        closeBtn.setTextColor(0xffffffff);
        closeBtn.setTextSize(12);
        closeBtn.setTypeface(Typeface.DEFAULT_BOLD);
        closeBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
        closeBtn.setBackground(PokeZTheme.glossButton(activity, 0xffdc2626, 0xff991b1b, 0xfff87171, 9));
        closeBtn.setOnClickListener(v -> {
            PokeZSfx.playCancel();
            if (dialog != null) dialog.dismiss();
        });
        header.addView(closeBtn);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, -2);
        hlp.bottomMargin = dp(8);
        root.addView(header, hlp);

        bodyHost = new LinearLayout(activity);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        ScrollView scroll = new ScrollView(activity);
        scroll.addView(bodyHost);
        root.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1f));

        dialog = PokeZTheme.createFullscreenDialog(activity, root, PokeZTheme.BG_CANVAS);
        dialog.setOnDismissListener(d -> {
            if (onDismiss != null) onDismiss.run();
        });
        dialog.show();
        PokeZTheme.applyFullscreenWindow(dialog.getWindow(), PokeZTheme.BG_CANVAS);
        PokeZTheme.applyTreeFont(activity, root);
        PokeZTheme.makeClickablesInteractive(root);
        PokeZTheme.animateDialogEnter(root);

        renderVisualsCardOnly();
        refreshSnapshot();
    }

    private void refreshSnapshot() {
        if (gameRunning) {
            nativeRequestLiveFashion();
            pollLiveFashionAsync(8);
        } else {
            new Thread(() -> {
                File main = SaveManager.findMainSaveFile(activity, titleId);
                JSONObject res = null;
                if (main.isFile()) {
                    try {
                        String raw = nativeInspectSaveFashion(main.getAbsolutePath());
                        if (raw != null && !raw.isEmpty()) res = new JSONObject(raw);
                    } catch (Exception ignored) {
                    }
                }
                final JSONObject finalRes = res;
                ui.post(() -> {
                    snap = finalRes;
                    renderAll();
                });
            }, "pokez-wardrobe-load").start();
        }
    }

    private void pollLiveFashionAsync(int triesLeft) {
        try {
            String raw = nativeLiveFashionJson();
            if (raw != null && !raw.isEmpty()) {
                JSONObject obj = new JSONObject(raw);
                if (obj.optBoolean("ok", false)) {
                    snap = obj;
                    renderAll();
                    return;
                }
            }
        } catch (Exception ignored) {
        }
        if (triesLeft > 0 && dialog != null && dialog.isShowing()) {
            ui.postDelayed(() -> pollLiveFashionAsync(triesLeft - 1), 150);
        } else {
            renderAll();
        }
    }

    private void renderVisualsCardOnly() {
        bodyHost.removeAllViews();
        addVisualsAndTextureCard();
        PokeZTheme.applyTreeFont(activity, bodyHost);
        PokeZTheme.makeClickablesInteractive(bodyHost);
    }

    private void renderAll() {
        if (bodyHost == null) return;
        bodyHost.removeAllViews();

        boolean hasTrainer = snap != null && snap.optBoolean("ok", false);
        if (!hasTrainer) {
            headerSub.setText(gameRunning
                    ? "Enter the Kalos overworld to edit Trainer appearance live."
                    : "Save in-game once to unlock Trainer Wardrobe & Boutique customization.");
        } else {
            curGender = snap.optInt("gender", 0);
            String ot = snap.optString("trainer_name", curGender == 0 ? "Calem" : "Serena");
            String gLabel = curGender == 0 ? "Calem (Boy)" : "Serena (Girl)";
            String bq = snap.optBoolean("boutique_unlocked", false) ? " · All Boutiques Unlocked" : "";
            headerSub.setText(ot + " · " + gLabel + bq);

            JSONObject f = snap.optJSONObject("fields");
            if (f == null) f = new JSONObject();

            addPresetsCard();
            addOutfitPickersCard(f);
            addBoutiqueCard();
        }

        addVisualsAndTextureCard();
        PokeZTheme.applyTreeFont(activity, bodyHost);
        PokeZTheme.makeClickablesInteractive(bodyHost);
    }

    private void addPresetsCard() {
        LinearLayout c = card();
        c.addView(label("Quick Style Presets", 14, KALOS_BLUE, true));
        c.addView(label("Instant Kalos ensembles tailored for " + (curGender == 0 ? "Calem" : "Serena"),
                11, p.muted, false));

        if (curGender == 0) {
            Button boyBtn = new Button(activity);
            boyBtn.setText("Grayscale Custom Boy (3D) — Forest Beanie & Charcoal Hoodie");
            boyBtn.setAllCaps(false);
            boyBtn.setTextSize(12);
            boyBtn.setTypeface(Typeface.DEFAULT_BOLD);
            boyBtn.setBackground(p.shape(0xff14532d, 0xff22c55e, 2, 8));
            boyBtn.setTextColor(0xffffffff);
            boyBtn.setOnClickListener(v -> {
                PokeZSfx.playDecide2();
                applyGrayscaleCustomBoyPreset();
            });
            LinearLayout.LayoutParams gblp = new LinearLayout.LayoutParams(-1, dp(40));
            gblp.topMargin = dp(6);
            c.addView(boyBtn, gblp);
        }

        String[] names = {"Classic Kalos", "Street Skater", "Lumiose Ace", "Champion Chic", "Pajama Chill"};
        LinearLayout row1 = new LinearLayout(activity);
        row1.setPadding(0, dp(6), 0, dp(4));
        LinearLayout row2 = new LinearLayout(activity);

        for (int i = 0; i < names.length; i++) {
            final int pIdx = i;
            Button btn = new Button(activity);
            btn.setText(names[i]);
            btn.setAllCaps(false);
            btn.setTextSize(11);
            btn.setBackground(p.shape(KALOS_NAVY, KALOS_BLUE, 1, 8));
            btn.setTextColor(0xffffffff);
            btn.setOnClickListener(v -> applyPresetSelection(pIdx));
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, dp(34), 1f);
            blp.setMarginEnd(dp(4));
            if (i < 3) row1.addView(btn, blp);
            else row2.addView(btn, blp);
        }
        c.addView(row1);
        c.addView(row2);
        bodyHost.addView(c);
    }

    private void applyGrayscaleCustomBoyPreset() {
        if (curGender != 0) return;
        selectById(spSkin, SKIN_IDS, 1);           // Light-tan skin
        selectById(spHairColor, HAIR_COLOR_IDS, 1);// Brown hair
        selectById(spHairStyle, M_HAIR_STYLE_IDS, 1); // Medium shaggy
        selectById(spHairFront, M_HAIR_FRONT_IDS, 1); // Default hair under beanie (0 = bald)
        selectById(spHat, M_HAT_IDS, 18);          // Knit Cap -> Forest Green Beanie
        selectById(spHatAcc, M_HAT_ACC_IDS, 0);    // None
        selectById(spTop, M_TOP_IDS, 19);          // Hoodie -> Charcoal + White Drawstrings
        selectById(spBottom, M_BOTTOM_IDS, 5);     // Cuffed Blue Jeans
        selectById(spSocks, M_SOCK_IDS, 1);        // Ankle Socks (Black)
        selectById(spShoes, M_SHOE_IDS, 9);        // Skate Sneakers (Black + White Sole)
        selectById(spBag, M_BAG_IDS, 0);           // No Bag
        if (cbContacts != null) cbContacts.setChecked(true);
        selectById(spContactColor, CONTACT_COLOR_IDS, 3); // Green/Teal eyes
        Toast.makeText(activity,
                "Loaded Grayscale Custom Boy — tap Apply Outfit to save",
                Toast.LENGTH_SHORT).show();
    }

    private void applyPresetSelection(int presetIdx) {
        if (curGender == 0) {
            // {hat, hatAcc, top, bottom, socks, shoes, bag}
            int[][] mPresets = {
                {4, 7, 2, 5, 1, 9, 2},    // Classic Kalos (Red Logo Cap + Red Jacket + Cuffed Jeans)
                {18, 9, 19, 12, 3, 10, 6}, // Street Skater (Black Knit + Hoodie + Skinny Jeans + Sneakers)
                {9, 6, 17, 1, 1, 8, 7},    // Lumiose Ace (Black Fedora + Zipped Shirt + Black Chinos + Loafers)
                {8, 11, 5, 15, 2, 3, 1},   // Champion Chic (Gray Fedora + Navy Jacket + Red Skinnies + Short Boots)
                {0, 0, 10, 8, 0, 1, 0},    // Pajama Chill (Pajama Top/Pants + Barefoot)
            };
            int[] pr = mPresets[Math.max(0, Math.min(4, presetIdx))];
            selectById(spHat, M_HAT_IDS, pr[0]);
            selectById(spHatAcc, M_HAT_ACC_IDS, pr[1]);
            selectById(spTop, M_TOP_IDS, pr[2]);
            selectById(spBottom, M_BOTTOM_IDS, pr[3]);
            selectById(spSocks, M_SOCK_IDS, pr[4]);
            selectById(spShoes, M_SHOE_IDS, pr[5]);
            selectById(spBag, M_BAG_IDS, pr[6]);
        } else {
            // {hat, hatAcc, top, dress, bottom, socks, shoes, bag}
            int[][] fPresets = {
                {28, 12, 13, 0, 22, 9, 12, 2}, // Classic Kalos (Red Fedora + Red Parka + Pleated Skirt)
                {16, 10, 32, 0, 40, 16, 13, 8}, // Street Skater (Sports Cap + Poké Ball Tee + Shorts)
                {11, 20, 17, 0, 11, 22, 2, 6},  // Lumiose Ace (Red Boater + Blouse + Skinny Jeans + Boots)
                {2, 15, 0, 2, 0, 10, 3, 14},    // Champion Chic (White Felt + Double Coat Dress + Boots)
                {0, 0, 12, 0, 21, 8, 10, 0},    // Pajama Chill (Pajama Top/Pants + Barefoot)
            };
            int[] pr = fPresets[Math.max(0, Math.min(4, presetIdx))];
            selectById(spHat, F_HAT_IDS, pr[0]);
            selectById(spHatAcc, F_HAT_ACC_IDS, pr[1]);
            selectById(spTop, F_TOP_IDS, pr[2]);
            selectById(spDress, F_DRESS_IDS, pr[3]);
            selectById(spBottom, F_BOTTOM_IDS, pr[4]);
            selectById(spSocks, F_SOCK_IDS, pr[5]);
            selectById(spShoes, F_SHOE_IDS, pr[6]);
            selectById(spBag, F_BAG_IDS, pr[7]);
        }
        Toast.makeText(activity, "Loaded preset — tap Apply Outfit to save", Toast.LENGTH_SHORT).show();
    }

    private void addOutfitPickersCard(JSONObject f) {
        LinearLayout c = card();
        c.addView(label("Customize Appearance & Outfit", 14, p.ink, true));

        spSkin = makeSpinner(SKIN_NAMES);
        selectById(spSkin, SKIN_IDS, f.optInt("skin"));
        addPickerRow(c, "Skin Tone", spSkin);

        spHairColor = makeSpinner(HAIR_COLOR_NAMES);
        selectById(spHairColor, HAIR_COLOR_IDS, f.optInt("hair_color"));
        addPickerRow(c, "Hair Color", spHairColor);

        if (curGender == 0) {
            spHairStyle = makeSpinner(M_HAIR_STYLE_NAMES);
            selectById(spHairStyle, M_HAIR_STYLE_IDS, f.optInt("hair_style"));
            addPickerRow(c, "Hair Style", spHairStyle);

            spHairFront = makeSpinner(M_HAIR_FRONT_NAMES);
            selectById(spHairFront, M_HAIR_FRONT_IDS, f.optInt("hair_front"));
            addPickerRow(c, "Fringe", spHairFront);

            spHat = makeSpinner(M_HAT_NAMES);
            selectById(spHat, M_HAT_IDS, f.optInt("hat"));
            addPickerRow(c, "Hat", spHat);

            spHatAcc = makeSpinner(M_HAT_ACC_NAMES);
            selectById(spHatAcc, M_HAT_ACC_IDS, f.optInt("hat_accessory"));
            addPickerRow(c, "Hat Acc.", spHatAcc);

            spTop = makeSpinner(M_TOP_NAMES);
            selectById(spTop, M_TOP_IDS, f.optInt("top"));
            addPickerRow(c, "Top / Jacket", spTop);

            spDress = null;
            spBottom = makeSpinner(M_BOTTOM_NAMES);
            selectById(spBottom, M_BOTTOM_IDS, f.optInt("bottom"));
            addPickerRow(c, "Bottoms", spBottom);

            spSocks = makeSpinner(M_SOCK_NAMES);
            selectById(spSocks, M_SOCK_IDS, f.optInt("socks"));
            addPickerRow(c, "Socks", spSocks);

            spShoes = makeSpinner(M_SHOE_NAMES);
            selectById(spShoes, M_SHOE_IDS, f.optInt("shoes"));
            addPickerRow(c, "Shoes", spShoes);

            spBag = makeSpinner(M_BAG_NAMES);
            selectById(spBag, M_BAG_IDS, f.optInt("bag"));
            addPickerRow(c, "Bag", spBag);
        } else {
            spHairStyle = makeSpinner(F_HAIR_STYLE_NAMES);
            selectById(spHairStyle, F_HAIR_STYLE_IDS, f.optInt("hair_style"));
            addPickerRow(c, "Hair Style", spHairStyle);

            spHairFront = makeSpinner(F_HAIR_FRONT_NAMES);
            selectById(spHairFront, F_HAIR_FRONT_IDS, f.optInt("hair_front"));
            addPickerRow(c, "Bangs", spHairFront);

            spHat = makeSpinner(F_HAT_NAMES);
            selectById(spHat, F_HAT_IDS, f.optInt("hat"));
            addPickerRow(c, "Hat", spHat);

            spHatAcc = makeSpinner(F_HAT_ACC_NAMES);
            selectById(spHatAcc, F_HAT_ACC_IDS, f.optInt("hat_accessory"));
            addPickerRow(c, "Hat Acc.", spHatAcc);

            spTop = makeSpinner(F_TOP_NAMES);
            selectById(spTop, F_TOP_IDS, f.optInt("top"));
            addPickerRow(c, "Top", spTop);

            spDress = makeSpinner(F_DRESS_NAMES);
            selectById(spDress, F_DRESS_IDS, f.optInt("dress"));
            addPickerRow(c, "Dress / Coat", spDress);

            spBottom = makeSpinner(F_BOTTOM_NAMES);
            selectById(spBottom, F_BOTTOM_IDS, f.optInt("bottom"));
            addPickerRow(c, "Bottoms", spBottom);

            spSocks = makeSpinner(F_SOCK_NAMES);
            selectById(spSocks, F_SOCK_IDS, f.optInt("socks"));
            addPickerRow(c, "Socks/Tights", spSocks);

            spShoes = makeSpinner(F_SHOE_NAMES);
            selectById(spShoes, F_SHOE_IDS, f.optInt("shoes"));
            addPickerRow(c, "Shoes", spShoes);

            spBag = makeSpinner(F_BAG_NAMES);
            selectById(spBag, F_BAG_IDS, f.optInt("bag"));
            addPickerRow(c, "Bag", spBag);
        }

        cbContacts = new CheckBox(activity);
        cbContacts.setText("Wear colored contact lenses");
        cbContacts.setTextColor(p.ink);
        cbContacts.setChecked(f.optBoolean("contacts", false));
        c.addView(cbContacts);

        spContactColor = makeSpinner(CONTACT_COLOR_NAMES);
        selectById(spContactColor, CONTACT_COLOR_IDS, f.optInt("contact_color"));
        addPickerRow(c, "Eye / Lens", spContactColor);

        Button applyBtn = new Button(activity);
        applyBtn.setText(gameRunning ? "Apply Outfit Live in Game" : "Save Custom Outfit to main");
        applyBtn.setAllCaps(false);
        applyBtn.setBackground(p.shape(KALOS_BLUE, 0xff93c5fd, 1, 8));
        applyBtn.setTextColor(0xffffffff);
        applyBtn.setOnClickListener(v -> {
            PokeZSfx.playDecide2();
            submitOutfit();
        });
        LinearLayout.LayoutParams alp = new LinearLayout.LayoutParams(-1, -2);
        alp.topMargin = dp(8);
        c.addView(applyBtn, alp);

        bodyHost.addView(c);
    }

    private String collectFieldsJson() throws Exception {
        JSONObject out = new JSONObject();
        out.put("gender", curGender);
        out.put("skin", selectedId(spSkin, SKIN_IDS));
        out.put("hair_color", selectedId(spHairColor, HAIR_COLOR_IDS));
        out.put("contacts", cbContacts != null && cbContacts.isChecked());
        out.put("contact_color", selectedId(spContactColor, CONTACT_COLOR_IDS));
        if (curGender == 0) {
            out.put("hair_style", Math.max(1, selectedId(spHairStyle, M_HAIR_STYLE_IDS)));
            out.put("hair_front", Math.max(1, selectedId(spHairFront, M_HAIR_FRONT_IDS)));
            out.put("hat", selectedId(spHat, M_HAT_IDS));
            out.put("hat_accessory", selectedId(spHatAcc, M_HAT_ACC_IDS));
            out.put("top", selectedId(spTop, M_TOP_IDS));
            out.put("dress", 0);
            out.put("bottom", selectedId(spBottom, M_BOTTOM_IDS));
            out.put("socks", selectedId(spSocks, M_SOCK_IDS));
            out.put("shoes", selectedId(spShoes, M_SHOE_IDS));
            out.put("bag", selectedId(spBag, M_BAG_IDS));
        } else {
            out.put("hair_style", selectedId(spHairStyle, F_HAIR_STYLE_IDS));
            out.put("hair_front", selectedId(spHairFront, F_HAIR_FRONT_IDS));
            out.put("hat", selectedId(spHat, F_HAT_IDS));
            out.put("hat_accessory", selectedId(spHatAcc, F_HAT_ACC_IDS));
            out.put("top", selectedId(spTop, F_TOP_IDS));
            out.put("dress", selectedId(spDress, F_DRESS_IDS));
            out.put("bottom", selectedId(spBottom, F_BOTTOM_IDS));
            out.put("socks", selectedId(spSocks, F_SOCK_IDS));
            out.put("shoes", selectedId(spShoes, F_SHOE_IDS));
            out.put("bag", selectedId(spBag, F_BAG_IDS));
        }
        return out.toString();
    }

    private void submitOutfit() {
        final String payload;
        try {
            payload = collectFieldsJson();
        } catch (Exception e) {
            Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
            return;
        }
        if (gameRunning) {
            nativeApplyLiveFashion(payload);
            ui.postDelayed(() -> refreshSnapshot(), 150);
            return;
        }
        new Thread(() -> {
            String msg;
            try (SaveArchive.Guard ignored = SaveArchive.lock(activity.getFilesDir(), titleId)) {
                SaveArchive.recover(activity.getFilesDir(), titleId);
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (!main.isFile()) throw new IllegalStateException("No main save found.");
                byte[] backup = SaveManager.readFileBytes(main);
                File safety = new File(activity.getFilesDir(), "savedata/" + titleId + "/backups/pre_wardrobe_main");
                SaveManager.writeFileAtomic(safety, backup, System.currentTimeMillis());

                String resRaw = nativeApplySaveFashion(main.getAbsolutePath(), payload);
                JSONObject res = new JSONObject(resRaw == null ? "{}" : resRaw);
                if (!res.optBoolean("ok", false)) {
                    throw new IllegalStateException(res.optString("error", "Outfit update failed"));
                }
                msg = res.optString("message", "Saved custom outfit!");
            } catch (Exception e) {
                msg = "Wardrobe aborted: " + e.getMessage();
            }
            String synced = msg.startsWith("Wardrobe aborted:") ? null : SaveManager.syncToExternal(activity, titleId);
            if (synced != null) msg = msg + " · " + synced;
            final String finalMsg = msg;
            ui.post(() -> {
                Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show();
                refreshSnapshot();
            });
        }, "pokez-wardrobe-save").start();
    }

    private void addBoutiqueCard() {
        LinearLayout c = card();
        c.addView(label("Kalos Boutiques & Accessories", 14, p.ink, true));
        boolean unlocked = snap != null && snap.optBoolean("boutique_unlocked", false);
        if (gameRunning) {
            c.addView(label("Save in-game and open Wardrobe Studio from Library -> Saves… to permanently unlock every Lumiose, Cyllage, Laverre & Snowbelle boutique item in your Wardrobe.",
                    12, p.muted, false));
        } else {
            c.addView(label(unlocked
                    ? "Status: All boutique clothes & accessories unlocked!"
                    : "Backs up pre_wardrobe_main before unlocking all hats, tops, dresses, shoes & bags across every Kalos boutique.",
                    12, unlocked ? KALOS_GOLD : p.muted, unlocked));
            Button btn = new Button(activity);
            btn.setText("Unlock All Boutique Clothes (SAV6XY)");
            btn.setAllCaps(false);
            btn.setBackground(p.button(Palette.SECONDARY));
            btn.setTextColor(p.label(p.ink));
            btn.setOnClickListener(v -> unlockBoutiqueOffline());
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-1, -2);
            blp.topMargin = dp(6);
            c.addView(btn, blp);
        }
        bodyHost.addView(c);
    }

    private void unlockBoutiqueOffline() {
        new Thread(() -> {
            String msg;
            try (SaveArchive.Guard ignored = SaveArchive.lock(activity.getFilesDir(), titleId)) {
                SaveArchive.recover(activity.getFilesDir(), titleId);
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (!main.isFile()) throw new IllegalStateException("No main save found.");
                byte[] backup = SaveManager.readFileBytes(main);
                File safety = new File(activity.getFilesDir(), "savedata/" + titleId + "/backups/pre_wardrobe_main");
                SaveManager.writeFileAtomic(safety, backup, System.currentTimeMillis());

                String resRaw = nativeUnlockBoutiqueClothes(main.getAbsolutePath());
                JSONObject res = new JSONObject(resRaw == null ? "{}" : resRaw);
                if (!res.optBoolean("ok", false)) {
                    throw new IllegalStateException(res.optString("error", "Unlock failed"));
                }
                msg = res.optString("message", "All Boutique clothes unlocked!");
            } catch (Exception e) {
                msg = "Unlock aborted: " + e.getMessage();
            }
            String synced = msg.startsWith("Unlock aborted:") ? null : SaveManager.syncToExternal(activity, titleId);
            if (synced != null) msg = msg + " · " + synced;
            final String finalMsg = msg;
            ui.post(() -> {
                Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show();
                refreshSnapshot();
            });
        }, "pokez-wardrobe-unlock").start();
    }

    private void addVisualsAndTextureCard() {
        LinearLayout c = card();
        c.addView(label("HD Visuals, Movement & Custom Texture Packs", 14, p.ink, true));

        CheckBox noOutlinesCb = new CheckBox(activity);
        noOutlinesCb.setText("HD No Outlines (remove black 3D cel outlines, live)");
        noOutlinesCb.setTextColor(p.ink);
        noOutlinesCb.setChecked(cfg.noOutlines);
        c.addView(noOutlinesCb);

        CheckBox fastMoveCb = new CheckBox(activity);
        fastMoveCb.setText("Turbo Movement / Fast Skates (2× walk, run & skate speed, live)");
        fastMoveCb.setTextColor(p.ink);
        fastMoveCb.setChecked(cfg.fastMovement);
        c.addView(fastMoveCb);

        CheckBox grayscaleBoyCb = new CheckBox(activity);
        grayscaleBoyCb.setText("Grayscale Custom Boy (3D Beanie & Hoodie, reload ROM)");
        grayscaleBoyCb.setTextColor(p.ink);
        grayscaleBoyCb.setChecked(cfg.grayscaleCustomBoy);
        c.addView(grayscaleBoyCb);

        CheckBox skateboardCb = new CheckBox(activity);
        skateboardCb.setText("3D Skateboard (Replaces Bicycle + Text, reload ROM)");
        skateboardCb.setTextColor(p.ink);
        skateboardCb.setChecked(cfg.skateboardMode);
        c.addView(skateboardCb);

        Spinner[] sk8Spinners = new Spinner[2];
        String[] sk8Labels = {"Board Color", "Wheel Color"};
        String[][] sk8Names = {
            PokeZConfig.SKATEBOARD_BOARD_COLOR_NAMES,
            PokeZConfig.SKATEBOARD_WHEEL_COLOR_NAMES
        };
        int[] sk8Selected = {cfg.skateboardBoardColor, cfg.skateboardWheelColor};
        for (int si = 0; si < 2; si++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            TextView lbl = label(sk8Labels[si], 12, p.muted, false);
            row.addView(lbl, new LinearLayout.LayoutParams(dp(96), -2));
            Spinner sp = new Spinner(activity);
            ArrayAdapter<String> ad = new ArrayAdapter<String>(
                    activity, android.R.layout.simple_spinner_dropdown_item, sk8Names[si]) {
                @Override
                public View getView(int pos, View conv, ViewGroup parentView) {
                    TextView tv = (TextView) super.getView(pos, conv, parentView);
                    tv.setTextColor(p.ink);
                    tv.setTextSize(12.5f);
                    return tv;
                }
            };
            sp.setAdapter(ad);
            sp.setSelection(Math.max(0, Math.min(sk8Names[si].length - 1, sk8Selected[si])));
            row.addView(sp, new LinearLayout.LayoutParams(0, -2, 1f));
            c.addView(row);
            sk8Spinners[si] = sp;
        }

        Runnable saveLiveFlags = () -> {
            cfg.noOutlines = noOutlinesCb.isChecked();
            cfg.fastMovement = fastMoveCb.isChecked();
            cfg.grayscaleCustomBoy = grayscaleBoyCb.isChecked();
            cfg.skateboardMode = skateboardCb.isChecked();
            cfg.skateboardBoardColor = Math.max(0, Math.min(9, sk8Spinners[0].getSelectedItemPosition()));
            cfg.skateboardWheelColor = Math.max(0, Math.min(9, sk8Spinners[1].getSelectedItemPosition()));
            try {
                cfg.save(activity);
                if (onConfigReload != null) onConfigReload.run();
            } catch (Exception e) {
                Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
            }
        };
        noOutlinesCb.setOnClickListener(v -> saveLiveFlags.run());
        fastMoveCb.setOnClickListener(v -> saveLiveFlags.run());
        grayscaleBoyCb.setOnClickListener(v -> saveLiveFlags.run());
        skateboardCb.setOnClickListener(v -> saveLiveFlags.run());
        android.widget.AdapterView.OnItemSelectedListener sk8SelectListener =
                new android.widget.AdapterView.OnItemSelectedListener() {
            @Override
            public void onItemSelected(android.widget.AdapterView<?> parentView, View view, int pos, long id) {
                int bPos = Math.max(0, Math.min(9, sk8Spinners[0].getSelectedItemPosition()));
                int wPos = Math.max(0, Math.min(9, sk8Spinners[1].getSelectedItemPosition()));
                if (bPos != cfg.skateboardBoardColor || wPos != cfg.skateboardWheelColor) {
                    saveLiveFlags.run();
                }
            }
            @Override
            public void onNothingSelected(android.widget.AdapterView<?> parentView) {}
        };
        sk8Spinners[0].setOnItemSelectedListener(sk8SelectListener);
        sk8Spinners[1].setOnItemSelectedListener(sk8SelectListener);

        String customSummary = "Grayscale 3D Assets: Ready (loaded at ROM boot)";
        String followerSummary = "";
        String wildSummary = "";
        String spriteSummary = "";
        if (gameRunning) {
            try {
                JSONObject st = new JSONObject(nativeCustomAssetsStatusJson());
                customSummary = "Grayscale 3D Active: "
                        + st.optInt("custom_boy_textures_patched") + " boy tex ("
                        + st.optInt("custom_boy_garcs_patched") + " GARCs) · "
                        + st.optInt("skateboard_models_patched") + " Skateboard 3D · "
                        + st.optInt("skateboard_texts_patched") + " text files";
                String fs = st.optString("follower_status", "");
                if (!fs.isEmpty()) followerSummary = "3D Follower: " + fs;
                String ws = st.optString("wild_status", "");
                if (!ws.isEmpty()) wildSummary = "3D Wilds: " + ws;
                String ss = st.optString("sprite_status", "");
                if (!ss.isEmpty()) spriteSummary = "2D Sprites: " + ss;
            } catch (Exception ignored) {
            }
        }
        TextView customStatusTv = label(customSummary, 11, KALOS_GOLD, false);
        customStatusTv.setPadding(0, dp(4), 0, 0);
        c.addView(customStatusTv);
        if (!followerSummary.isEmpty()) {
            TextView followerStatusTv = label(followerSummary, 11, KALOS_BLUE, false);
            followerStatusTv.setPadding(0, dp(2), 0, 0);
            c.addView(followerStatusTv);
        }
        if (!wildSummary.isEmpty()) {
            TextView wildStatusTv = label(wildSummary, 11, KALOS_BLUE, false);
            wildStatusTv.setPadding(0, dp(2), 0, 0);
            c.addView(wildStatusTv);
        }
        if (!spriteSummary.isEmpty()) {
            TextView spriteStatusTv = label(spriteSummary, 11, KALOS_BLUE, false);
            spriteStatusTv.setPadding(0, dp(2), 0, 0);
            c.addView(spriteStatusTv);
        }

        if (gameRunning) {
            Button cheatBtn = new Button(activity);
            cheatBtn.setText("Give Skateboard Now (Test Cheat)");
            cheatBtn.setAllCaps(false);
            cheatBtn.setTextSize(12);
            cheatBtn.setBackground(p.shape(0xff713f12, KALOS_GOLD, 1, 8));
            cheatBtn.setTextColor(0xffffffff);
            cheatBtn.setOnClickListener(v -> {
                nativeGrantSkateboardLive();
                Toast.makeText(activity,
                        "Skateboard granted & registered to Y! Press Y outdoors or use it from Bag → Key Items.",
                        Toast.LENGTH_LONG).show();
            });
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, dp(38));
            clp.topMargin = dp(8);
            c.addView(cheatBtn, clp);
        }

        boolean hasTex = false;
        try {
            File version = GameImport.active(activity, titleId);
            hasTex = GameSettings.hasTextures(version, titleId);
        } catch (Exception ignored) {
        }
        GameSettings gs = GameSettings.load(activity, titleId);
        String texStatus = hasTex
                ? (gs.textures ? "Custom Texture Pack: INSTALLED & ACTIVE" : "Custom Texture Pack: INSTALLED (enable in Game Settings)")
                : "Custom Texture Pack: None installed (supports Citra/Azahar PNG packs for HD Skateboards, Outfits & UI)";
        TextView tv = label(texStatus, 11, hasTex && gs.textures ? KALOS_GOLD : p.muted, false);
        tv.setPadding(0, dp(4), 0, 0);
        c.addView(tv);

        boolean smImported = false;
        String smStatus = "Sun/Moon Walk/Run Pack: Not imported (optional decrypted SM/USUM ROM or a/0/9/4)";
        try {
            JSONObject smObj = new JSONObject(nativeSmWalkPackStatusJson(activity.getFilesDir().getAbsolutePath()));
            smImported = smObj.optBoolean("imported", false);
            smStatus = smObj.optString("status", smStatus);
        } catch (Exception ignored) {
        }
        TextView smTv = label(smStatus, 11, smImported ? KALOS_GOLD : p.muted, smImported);
        smTv.setPadding(0, dp(4), 0, 0);
        c.addView(smTv);
        sSmStatusTv = new WeakReference<>(smTv);
        sSmPalette = p;

        Button smBtn = new Button(activity);
        smBtn.setText("Import Sun/Moon / USUM Walk/Run Pack…");
        smBtn.setAllCaps(false);
        smBtn.setTextSize(12);
        smBtn.setBackground(p.button(Palette.SECONDARY));
        smBtn.setTextColor(p.label(p.ink));
        smBtn.setOnClickListener(v -> {
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .setType("*/*")
                    .addCategory(Intent.CATEGORY_OPENABLE);
            activity.startActivityForResult(pick, REQ_SM_WALK_PACK);
        });
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, dp(38));
        slp.topMargin = dp(6);
        c.addView(smBtn, slp);

        bodyHost.addView(c);
    }
}
