package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.graphics.Typeface;
import android.net.Uri;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Persistent in-game Hook Test Tracker viewer + Markdown export dialog.
 * Shows live verification status, repeat hit counts, timestamps, and recent verification events
 * persisted in `<filesDir>/hook_verify_tracker.json`.
 */
final class PokeZHookTrackerDialog {
    static final int REQ_EXPORT_HOOK_TRACKER = 0x5A54;

    private PokeZHookTrackerDialog() {}

    static void show(Activity activity, Palette p) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) return;
        final String filesDir = activity.getFilesDir().getAbsolutePath();
        final float d = activity.getResources().getDisplayMetrics().density;

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(px(d, 14), px(d, 10), px(d, 14), px(d, 10));

        TextView summaryTv = new TextView(activity);
        summaryTv.setTextSize(13.5f);
        summaryTv.setTypeface(Typeface.DEFAULT_BOLD);
        summaryTv.setTextColor(0xfff8fafc);
        summaryTv.setPadding(px(d, 12), px(d, 10), px(d, 12), px(d, 10));
        summaryTv.setBackground(PokeZTheme.glassPanel(activity, 0xff16294a, 0xff0c182c, 0x8838bdf8, 1, 10));
        root.addView(summaryTv);

        // Filter row: All / Remaining / Verified
        final int[] filterMode = {0};
        final TextView[] filterBtns = new TextView[3];
        LinearLayout filterRow = new LinearLayout(activity);
        filterRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams frlp = new LinearLayout.LayoutParams(-1, -2);
        frlp.topMargin = px(d, 8);
        root.addView(filterRow, frlp);

        ScrollView scroll = new ScrollView(activity);
        LinearLayout listHost = new LinearLayout(activity);
        listHost.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(listHost);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, 0, 1f);
        slp.topMargin = px(d, 8);
        root.addView(scroll, slp);

        LinearLayout actionRow = new LinearLayout(activity);
        actionRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams arlp = new LinearLayout.LayoutParams(-1, -2);
        arlp.topMargin = px(d, 8);
        root.addView(actionRow, arlp);

        Runnable[] rebuild = new Runnable[1];
        rebuild[0] = () -> renderBody(activity, filesDir, d, filterMode[0], filterBtns, summaryTv, listHost);

        String[] filterLabels = {"All", "Remaining", "Verified"};
        for (int i = 0; i < 3; i++) {
            final int idx = i;
            TextView tv = new TextView(activity);
            tv.setText(filterLabels[i]);
            tv.setTextSize(12f);
            tv.setTypeface(Typeface.DEFAULT_BOLD);
            tv.setGravity(Gravity.CENTER);
            tv.setPadding(px(d, 8), px(d, 7), px(d, 8), px(d, 7));
            tv.setOnClickListener(v -> {
                PokeZSfx.playSelect();
                filterMode[0] = idx;
                rebuild[0].run();
            });
            filterBtns[i] = tv;
            LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) flp.setMarginStart(px(d, 6));
            filterRow.addView(tv, flp);
        }

        TextView exportBtn = actionButton(activity, d, "Export Tracker (.md)…",
                0xff2563eb, 0xff1d4ed8, 0xff93c5fd,
                () -> launchMarkdownExport(activity));
        actionRow.addView(exportBtn, new LinearLayout.LayoutParams(0, -2, 1.3f));

        TextView copyBtn = actionButton(activity, d, "Copy Report",
                0xff1e3a5f, 0xff11233b, 0xff60a5fa,
                () -> copyReportToClipboard(activity, filesDir));
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
        clp.setMarginStart(px(d, 6));
        actionRow.addView(copyBtn, clp);

        TextView resetBtn = actionButton(activity, d, "Reset",
                0xff7f1d1d, 0xff450a0a, 0xfffca5a5,
                () -> confirmReset(activity, p, filesDir, rebuild[0]));
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-2, -2);
        rlp.setMarginStart(px(d, 6));
        actionRow.addView(resetBtn, rlp);

        rebuild[0].run();

        AlertDialog dialog = new AlertDialog.Builder(activity, p.dialogTheme())
                .setTitle("Hook Input Test Tracker")
                .setView(root)
                .setNegativeButton("Close", null)
                .create();
        dialog.show();
        p.dialog(dialog, false);
    }

    private static void renderBody(
            Activity activity,
            String filesDir,
            float d,
            int filterMode,
            TextView[] filterBtns,
            TextView summaryTv,
            LinearLayout listHost) {
        listHost.removeAllViews();
        JSONObject root;
        try {
            String raw = PokeZCompanion.nativeHookTrackerJson(filesDir);
            root = new JSONObject(raw == null ? "{}" : raw);
        } catch (Exception e) {
            summaryTv.setText("Unable to load hook tracker: " + e.getMessage());
            return;
        }

        int total = root.optInt("total_hooks", 46);
        int totalVerified = root.optInt("total_verified_count", 21);
        int newVerified = root.optInt("newly_verified_count", 0);
        int totalUntested = root.optInt("total_untested", 25);
        int remaining = root.optInt("remaining_count", 25);
        long hits = root.optLong("total_success_hits", 0);

        summaryTv.setText(String.format(
                Locale.US,
                "%d / %d Verified  ·  New Hooks: %d / %d  ·  Logged Successes: %d",
                totalVerified, total, newVerified, totalUntested, hits));

        String[] counts = {
            "All (" + total + ")",
            "Remaining (" + remaining + ")",
            "Verified (" + totalVerified + ")"
        };
        for (int i = 0; i < 3; i++) {
            boolean sel = (filterMode == i);
            filterBtns[i].setText(counts[i]);
            filterBtns[i].setTextColor(sel ? 0xffffffff : 0xffcbd5e1);
            filterBtns[i].setBackground(PokeZTheme.glossButton(
                    activity,
                    sel ? 0xff2563eb : 0xff162744,
                    sel ? 0xff1d4ed8 : 0xff0d182d,
                    sel ? 0xff93c5fd : 0xff3b5b92,
                    8));
        }

        JSONArray hooks = root.optJSONArray("hooks");
        String lastCat = "";
        int shown = 0;
        if (hooks != null) {
            for (int i = 0; i < hooks.length(); i++) {
                JSONObject h = hooks.optJSONObject(i);
                if (h == null) continue;
                boolean verified = h.optBoolean("verified", false);
                if (filterMode == 1 && verified) continue;
                if (filterMode == 2 && !verified) continue;
                shown++;

                String cat = h.optString("category", "");
                if (!cat.equals(lastCat)) {
                    lastCat = cat;
                    TextView catTv = new TextView(activity);
                    catTv.setText(cat);
                    catTv.setTextSize(12f);
                    catTv.setTypeface(Typeface.DEFAULT_BOLD);
                    catTv.setTextColor(0xff93c5fd);
                    catTv.setPadding(px(d, 2), px(d, 10), px(d, 2), px(d, 4));
                    listHost.addView(catTv);
                }

                boolean preTested = h.optBoolean("pre_tested", false);
                int succ = h.optInt("success_count", 0);
                int to = h.optInt("timeout_count", 0);
                int fb = h.optInt("fallback_count", 0);
                String lastUtc = h.optString("last_verified_utc", "—");

                LinearLayout row = new LinearLayout(activity);
                row.setOrientation(LinearLayout.VERTICAL);
                row.setPadding(px(d, 10), px(d, 8), px(d, 10), px(d, 8));
                int stroke = verified ? 0xff22c55e : 0xff475569;
                row.setBackground(PokeZTheme.glassPanel(activity, 0xff142540, 0xff0c182c, stroke, 1, 9));
                LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
                rlp.bottomMargin = px(d, 5);

                LinearLayout top = new LinearLayout(activity);
                top.setOrientation(LinearLayout.HORIZONTAL);
                top.setGravity(Gravity.CENTER_VERTICAL);

                TextView markTv = new TextView(activity);
                markTv.setText(verified ? "✓ " : "○ ");
                markTv.setTextSize(13f);
                markTv.setTypeface(Typeface.DEFAULT_BOLD);
                markTv.setTextColor(verified ? 0xff4ade80 : 0xfffbbf24);
                top.addView(markTv);

                TextView nameTv = new TextView(activity);
                nameTv.setText(h.optString("name", ""));
                nameTv.setTextSize(12.5f);
                nameTv.setTypeface(Typeface.DEFAULT_BOLD);
                nameTv.setTextColor(0xfff8fafc);
                top.addView(nameTv, new LinearLayout.LayoutParams(0, -2, 1f));

                if (succ > 0) {
                    TextView cntTv = new TextView(activity);
                    cntTv.setText("×" + succ);
                    cntTv.setTextSize(11.5f);
                    cntTv.setTypeface(Typeface.DEFAULT_BOLD);
                    cntTv.setTextColor(0xff86efac);
                    top.addView(cntTv);
                }
                row.addView(top);

                StringBuilder meta = new StringBuilder(h.optString("cro", ""));
                if (preTested) {
                    meta.append(" · Baseline [x]");
                    if (succ > 0) meta.append(" · Logged hits: ").append(succ);
                } else if (verified) {
                    meta.append(" · Verified ").append(lastUtc);
                } else {
                    meta.append(" · Not verified in-game yet");
                }
                if (to > 0 || fb > 0) {
                    meta.append(" · timeouts=").append(to).append(" fallbacks=").append(fb);
                }

                TextView subTv = new TextView(activity);
                subTv.setText(meta.toString());
                subTv.setTextSize(11f);
                subTv.setTextColor(0xffcbd5e1);
                subTv.setPadding(0, px(d, 2), 0, 0);
                row.addView(subTv);
                listHost.addView(row, rlp);
            }
        }

        if (shown == 0) {
            TextView emptyTv = new TextView(activity);
            emptyTv.setText(filterMode == 1
                    ? "All 46 hooks have been verified!"
                    : "No matching hooks in this filter.");
            emptyTv.setTextSize(13f);
            emptyTv.setTextColor(0xff94a3b8);
            emptyTv.setPadding(px(d, 6), px(d, 16), px(d, 6), px(d, 16));
            listHost.addView(emptyTv);
        }

        JSONArray events = root.optJSONArray("events");
        if (events != null && events.length() > 0 && filterMode != 1) {
            TextView evHdr = new TextView(activity);
            evHdr.setText("Recent Verification Log");
            evHdr.setTextSize(12f);
            evHdr.setTypeface(Typeface.DEFAULT_BOLD);
            evHdr.setTextColor(0xff38bdf8);
            evHdr.setPadding(px(d, 2), px(d, 12), px(d, 2), px(d, 4));
            listHost.addView(evHdr);

            int limit = Math.min(20, events.length());
            for (int i = 0; i < limit; i++) {
                JSONObject ev = events.optJSONObject(i);
                if (ev == null) continue;
                String outcome = ev.optString("outcome", "verified");
                TextView evTv = new TextView(activity);
                evTv.setText(ev.optString("utc", "") + "  ·  " + outcome.toUpperCase(Locale.US)
                        + "  ·  " + ev.optString("hook_name", ""));
                evTv.setTextSize(11f);
                evTv.setTextColor("verified".equals(outcome) ? 0xff86efac : 0xfffca5a5);
                evTv.setPadding(px(d, 4), px(d, 2), px(d, 4), px(d, 2));
                listHost.addView(evTv);
            }
        }
    }

    private static void launchMarkdownExport(Activity activity) {
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("text/markdown");
        String ts = new SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(new Date());
        intent.putExtra(Intent.EXTRA_TITLE, "PokemonZ-hook-tracker-" + ts + ".md");
        try {
            activity.startActivityForResult(intent, REQ_EXPORT_HOOK_TRACKER);
        } catch (Exception e) {
            Toast.makeText(activity, "No document picker available: " + e.getMessage(), Toast.LENGTH_LONG).show();
        }
    }

    static boolean handleActivityResult(Activity activity, int requestCode, int resultCode, Intent data) {
        if (requestCode != REQ_EXPORT_HOOK_TRACKER) return false;
        if (resultCode != Activity.RESULT_OK || data == null || data.getData() == null) {
            return true;
        }
        final Uri uri = data.getData();
        final String filesDir = activity.getFilesDir().getAbsolutePath();
        new Thread(() -> {
            String msg;
            try {
                String md = PokeZCompanion.nativeHookTrackerMarkdown(filesDir);
                try (OutputStream out = activity.getContentResolver().openOutputStream(uri, "wt")) {
                    if (out == null) throw new IllegalStateException("Cannot write selected file.");
                    out.write(md.getBytes(StandardCharsets.UTF_8));
                }
                msg = "Hook Test Tracker exported as Markdown!";
            } catch (Exception e) {
                msg = "Export failed: " + e.getMessage();
            }
            final String fMsg = msg;
            activity.runOnUiThread(() -> Toast.makeText(activity, fMsg, Toast.LENGTH_LONG).show());
        }, "pokez-export-hook-tracker").start();
        return true;
    }

    private static void copyReportToClipboard(Activity activity, String filesDir) {
        try {
            String md = PokeZCompanion.nativeHookTrackerMarkdown(filesDir);
            ClipboardManager cm = (ClipboardManager) activity.getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null) {
                cm.setPrimaryClip(ClipData.newPlainText("Pokémon Z Hook Tracker", md));
                Toast.makeText(activity, "Hook Tracker Markdown copied to clipboard!", Toast.LENGTH_SHORT).show();
            }
        } catch (Exception e) {
            Toast.makeText(activity, "Copy failed: " + e.getMessage(), Toast.LENGTH_LONG).show();
        }
    }

    private static void confirmReset(
            Activity activity, Palette p, String filesDir, Runnable onDone) {
        AlertDialog ask = new AlertDialog.Builder(activity, p.dialogTheme())
                .setTitle("Reset Hook Test Tracker?")
                .setMessage("This clears all in-game hook verification counts, timestamps, and events recorded so far.")
                .setPositiveButton("Reset", (d, w) -> {
                    PokeZCompanion.nativeResetHookTracker(filesDir);
                    onDone.run();
                    Toast.makeText(activity, "Hook tracker reset.", Toast.LENGTH_SHORT).show();
                })
                .setNegativeButton("Cancel", null)
                .create();
        ask.show();
        p.dialog(ask, false);
    }

    private static TextView actionButton(
            Activity activity, float d, String label, int top, int bot, int stroke, Runnable onClick) {
        TextView tv = new TextView(activity);
        tv.setText(label);
        tv.setTextSize(12f);
        tv.setTypeface(Typeface.DEFAULT_BOLD);
        tv.setTextColor(0xffffffff);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(px(d, 10), px(d, 10), px(d, 10), px(d, 10));
        tv.setBackground(PokeZTheme.glossButton(activity, top, bot, stroke, 9));
        tv.setOnClickListener(v -> onClick.run());
        return tv;
    }

    private static int px(float d, float dpVal) {
        return Math.round(d * dpVal);
    }
}
