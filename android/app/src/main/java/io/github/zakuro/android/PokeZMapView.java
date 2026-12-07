package io.github.zakuro.android;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.DashPathEffect;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.view.View;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Interactive top-down Gen 6 Kalos Overhead Cartography Map View.
 * Renders classified terrain tiles (elevation shadows, water contours, tall grass, ledges, trainers
 * with sight cones, warps/exits, and items), live player chevron, touch pan/zoom, and waypoint tracking.
 */
final class PokeZMapView extends View {
    interface OnPoiSelectedListener {
        void onPoiSelected(String kind, String label, float tileX, float tileY);
    }

    private static final int[] TILE_PALETTE = {
        0xff0b1324, // 0 Void
        0xff4b6b4f, // 1 Ground / Grass
        0xff1e293b, // 2 Wall / Obstacle
        0xff16803c, // 3 Tall grass
        0xff115e30, // 4 Very tall grass
        0xffeab308, // 5 Yellow flowers
        0xff9333ea, // 6 Purple flowers
        0xffdc2626, // 7 Red flowers
        0xff2563eb, // 8 Water / Surf
        0xff38bdf8, // 9 Waterfall
        0xff854d0e, // 10 Ledge S
        0xff854d0e, // 11 Ledge N
        0xff854d0e, // 12 Ledge W
        0xff854d0e, // 13 Ledge E
        0xff57534e, // 14 Cave floor
        0xffd6b374, // 15 Sand
        0xffbae6fd, // 16 Ice / Snow
        0xff64748b, // 17 Stairs / Rail
        0xffef4444, // 18 PC / Mart / Special
    };

    private int originX, originY, mapW, mapH;
    private byte[] tiles = new byte[0];
    private final List<Poi> pois = new ArrayList<>();
    private final List<TrainerCone> trainers = new ArrayList<>();

    private float playerX, playerY;
    private boolean hasPlayer;
    private int playerRot;
    private String posSrc = "";

    private boolean miniMode = false;
    private boolean showExits = true, showTrainers = true, showItems = true, showNpcs = true;
    private float zoom = 14f;
    private float panX, panY;
    private boolean initializedCenter;

    private boolean hasWaypoint;
    private float wpX, wpY;
    private String wpLabel = "";

    private float downX, downY, lastX, lastY;
    private boolean dragging;
    private OnPoiSelectedListener listener;

    private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint textPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint pathPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path tmpPath = new Path();
    private final RectF tmpRect = new RectF();

    private static final class Poi {
        final float x, y;
        final String kind, label;
        final int color;

        Poi(float x, float y, String kind, String label, int color) {
            this.x = x;
            this.y = y;
            this.kind = kind;
            this.label = label;
            this.color = color;
        }
    }

    private static final class TrainerCone {
        final float x, y;
        final int dir, sight, id;

        TrainerCone(float x, float y, int dir, int sight, int id) {
            this.x = x;
            this.y = y;
            this.dir = dir;
            this.sight = sight;
            this.id = id;
        }
    }

    PokeZMapView(Context ctx) {
        super(ctx);
        strokePaint.setStyle(Paint.Style.STROKE);
        textPaint.setColor(0xffffffff);
        textPaint.setTextSize(dp(10));
        pathPaint.setStyle(Paint.Style.STROKE);
        pathPaint.setColor(0xfffacc15);
        pathPaint.setStrokeWidth(dp(2));
        pathPaint.setPathEffect(new DashPathEffect(new float[]{dp(6), dp(4)}, 0));
    }

    private float dp(float v) {
        return v * getResources().getDisplayMetrics().density;
    }

    void setOnPoiSelectedListener(OnPoiSelectedListener l) {
        this.listener = l;
    }

    void setMiniMode(boolean mini) {
        this.miniMode = mini;
        if (mini) {
            this.zoom = dp(6);
            this.panX = 0f;
            this.panY = 0f;
            this.initializedCenter = true;
        }
        invalidate();
    }

    void setFilters(boolean exits, boolean trainersVisible, boolean items, boolean npcs) {
        this.showExits = exits;
        this.showTrainers = trainersVisible;
        this.showItems = items;
        this.showNpcs = npcs;
        invalidate();
    }

    void zoomBy(float factor) {
        zoom = Math.max(dp(4), Math.min(dp(28), zoom * factor));
        invalidate();
    }

    void centerOnPlayer() {
        panX = 0f;
        panY = 0f;
        initializedCenter = true;
        invalidate();
    }

    void setWaypoint(float x, float y, String label) {
        this.wpX = x;
        this.wpY = y;
        this.wpLabel = label == null ? "" : label;
        this.hasWaypoint = true;
        invalidate();
    }

    void clearWaypoint() {
        this.hasWaypoint = false;
        this.wpLabel = "";
        invalidate();
    }

    void updatePlayer(float tx, float ty, int rot, boolean valid) {
        updatePlayer(tx, ty, rot, valid, posSrc);
    }

    void updatePlayer(float tx, float ty, int rot, boolean valid, String src) {
        String cleanSrc = src == null ? "" : src;
        if (valid == hasPlayer && rot == playerRot && cleanSrc.equals(posSrc)
                && Math.abs(tx - playerX) < 0.02f && Math.abs(ty - playerY) < 0.02f) {
            return;
        }
        this.playerX = tx;
        this.playerY = ty;
        this.playerRot = rot;
        this.hasPlayer = valid;
        this.posSrc = cleanSrc;
        invalidate();
    }

    void setMapData(JSONObject map) {
        if (map == null || map.optInt("zone_id", -1) < 0) {
            mapW = 0;
            mapH = 0;
            tiles = new byte[0];
            pois.clear();
            trainers.clear();
            invalidate();
            return;
        }
        originX = map.optInt("origin_x");
        originY = map.optInt("origin_y");
        mapW = Math.max(0, map.optInt("width"));
        mapH = Math.max(0, map.optInt("height"));
        String hex = map.optString("tiles_hex", "");
        int n = Math.min(mapW * mapH, hex.length() / 2);
        tiles = new byte[mapW * mapH];
        for (int i = 0; i < n; i++) {
            try {
                tiles[i] = (byte) Integer.parseInt(hex.substring(i * 2, i * 2 + 2), 16);
            } catch (Exception ignored) {
            }
        }
        pois.clear();
        trainers.clear();
        JSONArray warps = map.optJSONArray("warps");
        if (warps != null) {
            for (int i = 0; i < warps.length(); i++) {
                JSONObject w = warps.optJSONObject(i);
                if (w == null) continue;
                String kind = w.optString("kind", "Door");
                int c = "Center".equals(kind) ? 0xfff43f5e
                        : "Cave".equals(kind) ? 0xffa855f7
                        : "Route".equals(kind) ? 0xff22c55e : 0xff38bdf8;
                pois.add(new Poi((float) w.optDouble("x"), (float) w.optDouble("y"),
                        "Exit:" + kind, w.optString("dest_name", "Exit"), c));
            }
        }
        JSONArray tr = map.optJSONArray("trainers");
        if (tr != null) {
            for (int i = 0; i < tr.length(); i++) {
                JSONObject t = tr.optJSONObject(i);
                if (t == null) continue;
                TrainerCone tc = new TrainerCone((float) t.optDouble("x"), (float) t.optDouble("y"),
                        t.optInt("dir"), t.optInt("sight"), t.optInt("id"));
                trainers.add(tc);
                pois.add(new Poi(tc.x, tc.y, "Trainer", "Trainer #" + tc.id, 0xffef4444));
            }
        }
        JSONArray its = map.optJSONArray("items");
        if (its != null) {
            for (int i = 0; i < its.length(); i++) {
                JSONObject it = its.optJSONObject(i);
                if (it == null) continue;
                String kind = it.optString("kind", "Item");
                pois.add(new Poi((float) it.optDouble("x"), (float) it.optDouble("y"),
                        kind, kind + " #" + it.optInt("script"),
                        "Hidden".equals(kind) ? 0xff38bdf8 : 0xfffacc15));
            }
        }
        JSONArray npcs = map.optJSONArray("npcs");
        if (npcs != null) {
            for (int i = 0; i < npcs.length(); i++) {
                JSONObject npc = npcs.optJSONObject(i);
                if (npc == null) continue;
                pois.add(new Poi((float) npc.optDouble("x"), (float) npc.optDouble("y"),
                        "NPC", npc.optString("kind", "NPC") + " #" + npc.optInt("script"), 0xffcbd5e1));
            }
        }
        if (!initializedCenter) {
            zoom = dp(miniMode ? 6 : 10);
            panX = 0f;
            panY = 0f;
            initializedCenter = true;
        }
        invalidate();
    }

    private boolean playerInExtractedBounds() {
        return hasPlayer
                && playerX >= originX - 8
                && playerX <= originX + mapW + 8
                && playerY >= originY - 8
                && playerY <= originY + mapH + 8;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        canvas.drawColor(0xff0b1324);
        if (mapW <= 0 || mapH <= 0 || tiles.length < mapW * mapH) {
            fillPaint.setColor(0xff94a3b8);
            textPaint.setColor(0xff94a3b8);
            canvas.drawText(miniMode ? "Loading Kalos map..." : "Enter overworld zone to render Kalos map.",
                    dp(10), getHeight() * 0.5f, textPaint);
            return;
        }

        boolean inBounds = playerInExtractedBounds();
        float focusX = inBounds ? (playerX - originX + 0.5f) : (mapW * 0.5f);
        float focusY = inBounds ? (playerY - originY + 0.5f) : (mapH * 0.5f);
        float pxPan = miniMode ? 0f : panX;
        float pyPan = miniMode ? 0f : panY;
        float baseLeft = getWidth() * 0.5f - focusX * zoom + pxPan;
        float baseTop = getHeight() * 0.5f - focusY * zoom + pyPan;

        int x0 = Math.max(0, (int) Math.floor(-baseLeft / zoom) - 1);
        int y0 = Math.max(0, (int) Math.floor(-baseTop / zoom) - 1);
        int x1 = Math.min(mapW - 1, (int) Math.ceil((getWidth() - baseLeft) / zoom) + 1);
        int y1 = Math.min(mapH - 1, (int) Math.ceil((getHeight() - baseTop) / zoom) + 1);

        // Pass 1: Terrain tiles + wall elevation drop shadows + shoreline highlight
        for (int y = y0; y <= y1; y++) {
            for (int x = x0; x <= x1; x++) {
                int tid = tiles[y * mapW + x] & 0xFF;
                if (tid == 0) continue;
                float l = baseLeft + x * zoom;
                float t = baseTop + y * zoom;
                float r = l + zoom + 0.5f;
                float b = t + zoom + 0.5f;
                int col = tid < TILE_PALETTE.length ? TILE_PALETTE[tid] : 0xff64748b;
                fillPaint.setColor(col);
                canvas.drawRect(l, t, r, b, fillPaint);

                if (tid == 2 && y + 1 < mapH && (tiles[(y + 1) * mapW + x] & 0xFF) != 2) {
                    fillPaint.setColor(0x55000000);
                    canvas.drawRect(l, b, r, b + Math.max(2f, zoom * 0.18f), fillPaint);
                } else if (tid == 8 && y > 0 && (tiles[(y - 1) * mapW + x] & 0xFF) != 8) {
                    fillPaint.setColor(0x88bae6fd);
                    canvas.drawRect(l, t, r, t + Math.max(1.5f, zoom * 0.14f), fillPaint);
                } else if (tid >= 10 && tid <= 13 && zoom >= 7f) {
                    strokePaint.setColor(0xfffde68a);
                    strokePaint.setStrokeWidth(Math.max(1.5f, zoom * 0.14f));
                    canvas.drawLine(l + zoom * 0.2f, t + zoom * 0.5f, r - zoom * 0.2f, t + zoom * 0.5f, strokePaint);
                }
            }
        }

        // Pass 2: Trainer sight cones
        if (showTrainers) {
            fillPaint.setColor(0x44ef4444);
            for (TrainerCone tc : trainers) {
                float sx = baseLeft + (tc.x - originX + 0.5f) * zoom;
                float sy = baseTop + (tc.y - originY + 0.5f) * zoom;
                float len = Math.max(1, tc.sight) * zoom;
                float dx = tc.dir == 2 ? -1f : tc.dir == 3 ? 1f : 0f;
                float dy = tc.dir == 0 ? -1f : tc.dir == 1 ? 1f : 0f;
                tmpPath.reset();
                tmpPath.moveTo(sx, sy);
                tmpPath.lineTo(sx + dx * len - dy * zoom * 0.45f, sy + dy * len + dx * zoom * 0.45f);
                tmpPath.lineTo(sx + dx * len + dy * zoom * 0.45f, sy + dy * len - dx * zoom * 0.45f);
                tmpPath.close();
                canvas.drawPath(tmpPath, fillPaint);
            }
        }

        // Pass 3: POIs (Exits, Trainers, Items, NPCs)
        float rad = Math.max(dp(3), zoom * 0.34f);
        for (Poi poi : pois) {
            boolean isExit = poi.kind.startsWith("Exit:");
            boolean isTr = "Trainer".equals(poi.kind);
            boolean isItem = "Item".equals(poi.kind) || "Hidden".equals(poi.kind);
            if ((isExit && !showExits) || (isTr && !showTrainers) || (isItem && !showItems)
                    || ("NPC".equals(poi.kind) || "Interact".equals(poi.kind)) && !showNpcs) {
                continue;
            }
            float px = baseLeft + (poi.x - originX + 0.5f) * zoom;
            float py = baseTop + (poi.y - originY + 0.5f) * zoom;
            fillPaint.setColor(poi.color);
            if (isExit) {
                tmpRect.set(px - rad, py - rad, px + rad, py + rad);
                canvas.drawRoundRect(tmpRect, rad * 0.4f, rad * 0.4f, fillPaint);
            } else {
                canvas.drawCircle(px, py, rad * 0.85f, fillPaint);
            }
            strokePaint.setColor(0xff0f172a);
            strokePaint.setStrokeWidth(dp(1.2f));
            canvas.drawCircle(px, py, rad * 0.85f, strokePaint);
        }

        // Pass 4: Waypoint dashed line & marker
        if (hasWaypoint) {
            float wx = baseLeft + (wpX - originX + 0.5f) * zoom;
            float wy = baseTop + (wpY - originY + 0.5f) * zoom;
            if (hasPlayer) {
                float px = baseLeft + (playerX - originX + 0.5f) * zoom;
                float py = baseTop + (playerY - originY + 0.5f) * zoom;
                canvas.drawLine(px, py, wx, wy, pathPaint);
            }
            strokePaint.setColor(0xfffacc15);
            strokePaint.setStrokeWidth(dp(2));
            canvas.drawCircle(wx, wy, rad * 1.4f, strokePaint);
        }

        // Pass 5: Live Player marker
        if (hasPlayer) {
            float px = baseLeft + (playerX - originX + 0.5f) * zoom;
            float py = baseTop + (playerY - originY + 0.5f) * zoom;
            fillPaint.setColor(0xff2563eb);
            canvas.drawCircle(px, py, rad * 1.15f, fillPaint);
            strokePaint.setColor(0xffffffff);
            strokePaint.setStrokeWidth(dp(1.8f));
            canvas.drawCircle(px, py, rad * 1.15f, strokePaint);
            // Facing dot from Situation6 rot
            double ang = (playerRot / 65536.0) * Math.PI * 2.0;
            fillPaint.setColor(0xfffacc15);
            canvas.drawCircle(px + (float) Math.sin(ang) * rad * 0.7f,
                    py + (float) Math.cos(ang) * rad * 0.7f, rad * 0.36f, fillPaint);
        }

        // Legend bar overlay (compact in miniMode)
        if (miniMode) {
            if (hasPlayer) {
                fillPaint.setColor(0xaa0f172a);
                canvas.drawRect(0, 0, getWidth(), dp(15), fillPaint);
                textPaint.setColor(0xffcbd5e1);
                textPaint.setTextSize(dp(8.5f));
                String label = posSrc.isEmpty()
                        ? String.format(java.util.Locale.ROOT, "(%.0f, %.0f)", playerX, playerY)
                        : String.format(java.util.Locale.ROOT, "(%.0f, %.0f) · %s", playerX, playerY, posSrc);
                canvas.drawText(label, dp(6), dp(11), textPaint);
            }
            return;
        }
        fillPaint.setColor(0xb00f172a);
        canvas.drawRect(0, 0, getWidth(), dp(20), fillPaint);
        textPaint.setColor(0xffe2e8f0);
        textPaint.setTextSize(dp(10));
        String hud = String.format(java.util.Locale.ROOT,
                "Player: (%.0f, %.0f)  ·  %dx%d tiles  ·  %s",
                playerX, playerY, mapW, mapH, hasWaypoint ? ("→ " + wpLabel) : "Tap marker to track");
        canvas.drawText(hud, dp(8), dp(14), textPaint);
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (miniMode || mapW <= 0 || mapH <= 0) return false;
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                getParent().requestDisallowInterceptTouchEvent(true);
                downX = lastX = event.getX();
                downY = lastY = event.getY();
                dragging = false;
                return true;
            case MotionEvent.ACTION_MOVE:
                float dx = event.getX() - lastX;
                float dy = event.getY() - lastY;
                if (Math.hypot(event.getX() - downX, event.getY() - downY) > dp(6)) {
                    dragging = true;
                }
                if (dragging) {
                    panX += dx;
                    panY += dy;
                    invalidate();
                }
                lastX = event.getX();
                lastY = event.getY();
                return true;
            case MotionEvent.ACTION_UP:
                getParent().requestDisallowInterceptTouchEvent(false);
                if (!dragging) {
                    pickNearestPoi(event.getX(), event.getY());
                }
                return true;
            case MotionEvent.ACTION_CANCEL:
                getParent().requestDisallowInterceptTouchEvent(false);
                return true;
        }
        return super.onTouchEvent(event);
    }

    private void pickNearestPoi(float sx, float sy) {
        boolean inBounds = playerInExtractedBounds();
        float focusX = inBounds ? (playerX - originX + 0.5f) : (mapW * 0.5f);
        float focusY = inBounds ? (playerY - originY + 0.5f) : (mapH * 0.5f);
        float baseLeft = getWidth() * 0.5f - focusX * zoom + panX;
        float baseTop = getHeight() * 0.5f - focusY * zoom + panY;

        Poi best = null;
        double bestDist = dp(28);
        for (Poi poi : pois) {
            float px = baseLeft + (poi.x - originX + 0.5f) * zoom;
            float py = baseTop + (poi.y - originY + 0.5f) * zoom;
            double d = Math.hypot(px - sx, py - sy);
            if (d < bestDist) {
                bestDist = d;
                best = poi;
            }
        }
        if (best != null) {
            setWaypoint(best.x, best.y, best.label);
            if (listener != null) listener.onPoiSelected(best.kind, best.label, best.x, best.y);
        }
    }
}
