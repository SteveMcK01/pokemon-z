package io.github.zakuro.android;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.DashPathEffect;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.view.View;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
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
        0xff4b6b4f, // 19 Building Lawn
        0xff92400e, // 20 Wooden Bridge / Elevated Path
        0xffa8a29e, // 21 Town Bench / Street Prop
    };

    private static final int BIOME_OUTDOOR = 0;
    private static final int BIOME_TOWN = 1;
    private static final int BIOME_INDOOR = 2;
    private static final int BIOME_CAVE = 3;
    private static final int BIOME_AUTUMN = 4;
    private static final int BIOME_SNOW = 5;
    private static final int BIOME_LAB = 6;

    private int originX, originY, mapW, mapH;
    private byte[] tiles = new byte[0];
    private String zoneName = "";
    private int zoneBiome = BIOME_OUTDOOR;
    private boolean isWoodIndoor = false;
    private boolean isMarshZone = false;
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
    private final Paint tilePaint = new Paint();
    private final Paint spritePaint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
    private final Path tmpPath = new Path();
    private final Rect tmpSrc = new Rect();
    private final RectF tmpRect = new RectF();

    private boolean atlasesChecked = false;
    private Bitmap bmpTerrainA;
    private Bitmap bmpTerrainB;
    private Bitmap bmpIcons;
    private Bitmap bmpBuildings;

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
        tilePaint.setFilterBitmap(true);
        tilePaint.setAntiAlias(false);
        tilePaint.setDither(true);
        this.zoom = dp(24);
    }

    private void ensureAtlases() {
        if (atlasesChecked) return;
        atlasesChecked = true;
        Context ctx = getContext();
        bmpTerrainA = PokeZTheme.optionalResBitmap(ctx, "pz_map_terrain_a");
        bmpTerrainB = PokeZTheme.optionalResBitmap(ctx, "pz_map_terrain_b");
        bmpIcons = PokeZTheme.optionalResBitmap(ctx, "pz_map_icons");
        bmpBuildings = PokeZTheme.optionalResBitmap(ctx, "pz_map_buildings");
    }

    private void drawAtlasCell(Canvas c, Bitmap bmp, int cols, int rows, int col, int row,
            float l, float t, float r, float b, int insetPx, Paint p) {
        if (bmp == null) return;
        int cw = bmp.getWidth() / cols;
        int ch = bmp.getHeight() / rows;
        int sl = col * cw + insetPx;
        int st = row * ch + insetPx;
        int sr = (col + 1) * cw - insetPx;
        int sb = (row + 1) * ch - insetPx;
        if (sr <= sl || sb <= st) {
            sl = col * cw;
            st = row * ch;
            sr = sl + cw;
            sb = st + ch;
        }
        tmpSrc.set(sl, st, sr, sb);
        tmpRect.set(l, t, r, b);
        c.drawBitmap(bmp, tmpSrc, tmpRect, p);
    }

    private void drawAtlasQuadrant(Canvas c, Bitmap bmp, int cols, int rows, int col, int row,
            int worldX, int worldY, float l, float t, float r, float b, Paint p) {
        if (bmp == null) return;
        int cw = bmp.getWidth() / cols;
        int ch = bmp.getHeight() / rows;
        int cellL = col * cw + 2;
        int cellT = row * ch + 2;
        int qw = (cw - 4) / 2;
        int qh = (ch - 4) / 2;
        int qx = worldX & 1;
        int qy = worldY & 1;
        int sl = cellL + qx * qw;
        int st = cellT + qy * qh;
        tmpSrc.set(sl, st, sl + qw, st + qh);
        tmpRect.set(l, t, r, b);
        c.drawBitmap(bmp, tmpSrc, tmpRect, p);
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
            this.zoom = dp(15);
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
        zoom = Math.max(dp(8), Math.min(dp(48), zoom * factor));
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

    private void classifyZoneBiome(String rawName, boolean forceIndoor) {
        zoneName = rawName == null ? "" : rawName;
        String lower = zoneName.toLowerCase(Locale.ROOT);
        isWoodIndoor = containsAny(lower, "house", "home", "room", "cafe", "café", "hotel", "salon", "boutique");
        isMarshZone = containsAny(lower, "route 14", "swamp", "marsh");

        if (containsAny(lower, "lab", "power plant", "factory", "team flare")) {
            zoneBiome = BIOME_LAB;
        } else if (forceIndoor || containsAny(lower, "center", "mart", "boutique", "house", "home", "room", "1f", "2f",
                "b1", "f1", "f2", "floor", "gym", "salon", "cafe", "café", "hotel", "studio", "gate",
                "castle", "palace", "hall", "museum", "library", "office", "restaurant", "shop",
                "emporium", "maison", "institute", "station", "inside", "interior")) {
            zoneBiome = BIOME_INDOOR;
        } else if (containsAny(lower, "cave", "cavern", "tunnel", "chamber", "mine", "den",
                "victory road", "terminus")) {
            zoneBiome = BIOME_CAVE;
        } else if (containsAny(lower, "route 17", "frost", "snowbelle", "mamoswine")) {
            zoneBiome = BIOME_SNOW;
        } else if (containsAny(lower, "route 14", "route 15", "route 16", "laverre")) {
            zoneBiome = BIOME_AUTUMN;
        } else if (containsAny(lower, "city", "town", "village", "lumiose", "santalune", "cyllage",
                "shalour", "coumarine", "anistar", "kiloude", "vaniville", "aquacorde", "camphrier",
                "ambrette", "geosenge", "dendemille", "couriway", "plaza", "boulevard", "avenue")) {
            zoneBiome = BIOME_TOWN;
        } else {
            zoneBiome = BIOME_OUTDOOR;
        }
    }

    private static boolean containsAny(String haystack, String... needles) {
        for (String n : needles) {
            if (haystack.contains(n)) return true;
        }
        return false;
    }

    void setMapData(JSONObject map) {
        if (map == null || map.optInt("zone_id", -1) < 0) {
            mapW = 0;
            mapH = 0;
            tiles = new byte[0];
            zoneName = "";
            zoneBiome = BIOME_OUTDOOR;
            isWoodIndoor = false;
            isMarshZone = false;
            pois.clear();
            trainers.clear();
            invalidate();
            return;
        }
        classifyZoneBiome(map.optString("name", ""), map.optBoolean("is_indoor", false));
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
                int c = colorForWarpKind(kind);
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
        Collections.sort(pois, (a, b) -> Float.compare(a.y, b.y));
        if (!initializedCenter) {
            zoom = dp(miniMode ? 15 : 24);
            panX = 0f;
            panY = 0f;
            initializedCenter = true;
        }
        invalidate();
    }

    private static int colorForWarpKind(String kind) {
        switch (kind) {
            case "Center": return 0xfff43f5e;
            case "Gym": return 0xfff59e0b;
            case "Mart": return 0xff3b82f6;
            case "Lab": return 0xff06b6d4;
            case "Gate": return 0xff94a3b8;
            case "Cave": return 0xffa855f7;
            case "Route": return 0xff22c55e;
            default: return 0xff38bdf8;
        }
    }

    private boolean playerInExtractedBounds() {
        return hasPlayer
                && playerX >= originX - 8
                && playerX <= originX + mapW + 8
                && playerY >= originY - 8
                && playerY <= originY + mapH + 8;
    }

    private boolean isWaterBridgeTile(int x, int y) {
        if (zoneBiome == BIOME_INDOOR || zoneBiome == BIOME_LAB || zoneBiome == BIOME_CAVE) {
            return false;
        }
        boolean waterLR = x > 0 && x + 1 < mapW
                && (tiles[y * mapW + x - 1] & 0xFF) == 8
                && (tiles[y * mapW + x + 1] & 0xFF) == 8;
        boolean waterUD = y > 0 && y + 1 < mapH
                && (tiles[(y - 1) * mapW + x] & 0xFF) == 8
                && (tiles[(y + 1) * mapW + x] & 0xFF) == 8;
        return waterLR || waterUD;
    }

    private void drawTerrainTile(Canvas canvas, int x, int y, int tid, float l, float t, float r, float b) {
        int wx = originX + x;
        int wy = originY + y;
        if (bmpTerrainA != null && bmpTerrainB != null) {
            Bitmap sheet = bmpTerrainA;
            int col = 0;
            int row = 0;
            boolean flipV = false;
            boolean quadrant = false;
            boolean drawBenchProp = false;
            switch (tid) {
                case 1:
                case 21:
                    drawBenchProp = (tid == 21);
                    if (zoneBiome == BIOME_LAB) {
                        sheet = bmpTerrainB; col = 1; row = 3; // Metal grate/lab
                    } else if (zoneBiome == BIOME_INDOOR) {
                        if (isWoodIndoor) {
                            sheet = bmpTerrainB; col = 2; row = 3; // Wooden floor
                            quadrant = true;
                        } else {
                            col = 3; row = 3; // Indoor checkered tile
                            quadrant = true;
                        }
                    } else if (zoneBiome == BIOME_CAVE) {
                        col = 3; row = 2; // Cave rock floor
                        quadrant = true;
                    } else if (zoneBiome == BIOME_SNOW) {
                        col = 1; row = 3; // Snow
                        quadrant = true;
                    } else if (!drawBenchProp && isWaterBridgeTile(x, y)) {
                        sheet = bmpTerrainB; col = 1; row = 0; // Wooden bridge
                    } else if (zoneBiome == BIOME_AUTUMN) {
                        sheet = bmpTerrainB;
                        col = isMarshZone ? 0 : 2;
                        row = isMarshZone ? 2 : 1; // Marsh/puddle or Autumn leaves
                        quadrant = true;
                    } else if (zoneBiome == BIOME_TOWN) {
                        col = 1; row = 0; // Cobblestone
                        quadrant = true;
                    } else {
                        col = 0; row = 0; // Lush green grass
                        quadrant = true;
                    }
                    break;
                case 19:
                    col = 0; row = 0; // Building lawn grass
                    quadrant = true;
                    break;
                case 20:
                    if (zoneBiome == BIOME_TOWN) {
                        col = 1; row = 0; // Elevated town stone path
                        quadrant = true;
                    } else {
                        sheet = bmpTerrainB; col = 1; row = 0; // Wooden bridge
                    }
                    break;
                case 2:
                    if (zoneBiome == BIOME_INDOOR || zoneBiome == BIOME_LAB) {
                        sheet = bmpTerrainB; col = 3; row = 2; // Indoor dark boundary wall
                    } else if (zoneBiome == BIOME_CAVE || zoneBiome == BIOME_SNOW) {
                        sheet = bmpTerrainB; col = 2; row = 0; // Cliff rock
                        quadrant = true;
                    } else if (zoneBiome == BIOME_AUTUMN) {
                        sheet = bmpTerrainB; col = 3; row = 1; // Autumn trees
                        quadrant = true;
                    } else {
                        col = 2; row = 0; // Dense lush trees (used for towns & routes alike)
                        quadrant = true;
                    }
                    break;
                case 3:
                    col = 3; row = 0; // Tall grass
                    quadrant = true;
                    break;
                case 4:
                    if (isMarshZone) {
                        sheet = bmpTerrainB; col = 0; row = 2; // Marsh / puddle
                    } else {
                        col = 0; row = 1; // Deep / very tall grass
                    }
                    quadrant = true;
                    break;
                case 5:
                    col = 1; row = 1; // Yellow flowers
                    break;
                case 6:
                    col = 2; row = 1; // Purple flowers
                    break;
                case 7:
                    col = 3; row = 1; // Red flowers
                    break;
                case 8:
                    col = 0; row = 2; // Water / Surf
                    quadrant = true;
                    break;
                case 9:
                    col = 1; row = 2; // Waterfall
                    break;
                case 10:
                    col = 2; row = 2; // Ledge South
                    break;
                case 11:
                    col = 2; row = 2; // Ledge North (flipped vertically)
                    flipV = true;
                    break;
                case 12:
                    sheet = bmpTerrainB; col = 0; row = 1; // Ledge West
                    break;
                case 13:
                    sheet = bmpTerrainB; col = 1; row = 1; // Ledge East
                    break;
                case 14:
                    col = 3; row = 2; // Cave rock floor
                    quadrant = true;
                    break;
                case 15:
                    col = 0; row = 3; // Sand
                    quadrant = true;
                    break;
                case 16:
                    if (zoneBiome == BIOME_CAVE) {
                        sheet = bmpTerrainB; col = 1; row = 2; // Ice sheet
                    } else {
                        col = 1; row = 3; // Snow
                        quadrant = true;
                    }
                    break;
                case 17:
                    if (zoneBiome == BIOME_CAVE) {
                        sheet = bmpTerrainB; col = 3; row = 3; // Cave stairs
                    } else {
                        col = 2; row = 3; // Stone stairs
                    }
                    break;
                case 18:
                    sheet = bmpTerrainB; col = 0; row = 3; // Red carpet / special terminal
                    break;
                default:
                    sheet = bmpTerrainB; col = 0; row = 0; // Dirt
                    quadrant = true;
                    break;
            }
            if (flipV) {
                canvas.save();
                canvas.scale(1f, -1f, (l + r) * 0.5f, (t + b) * 0.5f);
                drawAtlasCell(canvas, sheet, 4, 4, col, row, l, t, r, b, 2, tilePaint);
                canvas.restore();
            } else if (quadrant) {
                drawAtlasQuadrant(canvas, sheet, 4, 4, col, row, wx, wy, l, t, r, b, tilePaint);
            } else {
                drawAtlasCell(canvas, sheet, 4, 4, col, row, l, t, r, b, 2, tilePaint);
            }
            if (drawBenchProp) {
                float pw = (r - l) * 0.64f;
                float ph = (b - t) * 0.34f;
                float cx = (l + r) * 0.5f;
                float cy = (t + b) * 0.5f;
                tmpRect.set(cx - pw * 0.5f, cy - ph * 0.5f, cx + pw * 0.5f, cy + ph * 0.5f);
                fillPaint.setColor(0xff92400e);
                canvas.drawRoundRect(tmpRect, Math.max(2f, ph * 0.25f), Math.max(2f, ph * 0.25f), fillPaint);
                strokePaint.setColor(0xff451a03);
                strokePaint.setStrokeWidth(Math.max(1f, zoom * 0.06f));
                canvas.drawRoundRect(tmpRect, Math.max(2f, ph * 0.25f), Math.max(2f, ph * 0.25f), strokePaint);
            }
            return;
        }
        int col = tid < TILE_PALETTE.length ? TILE_PALETTE[tid] : 0xff64748b;
        fillPaint.setColor(col);
        canvas.drawRect(l, t, r, b, fillPaint);
    }

    private float routeChevronDegrees(float tx, float ty) {
        float lx = tx - originX;
        float ly = ty - originY;
        float dTop = Math.max(0f, ly);
        float dBot = Math.max(0f, (mapH - 1) - ly);
        float dLeft = Math.max(0f, lx);
        float dRight = Math.max(0f, (mapW - 1) - lx);
        float best = dBot;
        float deg = 0f; // pz_map_icons (0,2) points South / Down by default
        if (dTop < best) {
            best = dTop;
            deg = 180f;
        }
        if (dLeft < best) {
            best = dLeft;
            deg = 90f;
        }
        if (dRight < best) {
            deg = -90f;
        }
        return deg;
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
        ensureAtlases();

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

        // Pass 1: Pixel-art terrain tiles + wall elevation shadows + shoreline accents
        for (int y = y0; y <= y1; y++) {
            for (int x = x0; x <= x1; x++) {
                int tid = tiles[y * mapW + x] & 0xFF;
                if (tid == 0) continue;
                float l = baseLeft + x * zoom;
                float t = baseTop + y * zoom;
                float r = l + zoom + 0.6f;
                float b = t + zoom + 0.6f;
                drawTerrainTile(canvas, x, y, tid, l, t, r, b);

                if (tid == 2 && y + 1 < mapH && (tiles[(y + 1) * mapW + x] & 0xFF) != 2) {
                    fillPaint.setColor(0x48000000);
                    canvas.drawRect(l, b - 0.5f, r, b + Math.max(2f, zoom * 0.16f), fillPaint);
                } else if (tid == 8 && y > 0 && (tiles[(y - 1) * mapW + x] & 0xFF) != 8) {
                    fillPaint.setColor(0x66bae6fd);
                    canvas.drawRect(l, t, r, t + Math.max(1.5f, zoom * 0.12f), fillPaint);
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

        // Pass 3: Buildings, Exits, Trainers, Items & NPCs (pois pre-sorted by Y for painter's overlap)
        float rad = Math.max(dp(3), zoom * 0.34f);
        float bldgSize = Math.min(dp(miniMode ? 52 : 88), Math.max(dp(miniMode ? 28 : 42), zoom * 2.8f));
        float pinSize = Math.max(dp(miniMode ? 15 : 20), zoom * 1.05f);
        float itemSize = Math.max(dp(miniMode ? 13 : 16), zoom * 0.85f);
        float exitSize = Math.max(dp(miniMode ? 14 : 18), zoom * 0.92f);
        boolean indoorMap = zoneBiome == BIOME_INDOOR || zoneBiome == BIOME_LAB;

        for (Poi poi : pois) {
            boolean isExit = poi.kind.startsWith("Exit:");
            boolean isTr = "Trainer".equals(poi.kind);
            boolean isItem = "Item".equals(poi.kind) || "Hidden".equals(poi.kind);
            boolean isNpc = "NPC".equals(poi.kind) || "Interact".equals(poi.kind);
            if ((isExit && !showExits) || (isTr && !showTrainers) || (isItem && !showItems)
                    || (isNpc && (!showNpcs || miniMode))) {
                continue;
            }
            float px = baseLeft + (poi.x - originX + 0.5f) * zoom;
            float py = baseTop + (poi.y - originY + 0.5f) * zoom;

            if (isExit && bmpBuildings != null && bmpIcons != null) {
                String exitKind = poi.kind.substring(5);
                if ("Route".equals(exitKind)) {
                    float deg = routeChevronDegrees(poi.x, poi.y);
                    canvas.save();
                    canvas.rotate(deg, px, py);
                    drawAtlasCell(canvas, bmpIcons, 4, 3, 0, 2,
                            px - exitSize * 0.5f, py - exitSize * 0.5f,
                            px + exitSize * 0.5f, py + exitSize * 0.5f, 0, spritePaint);
                    canvas.restore();
                } else if (indoorMap && !"Cave".equals(exitKind)) {
                    drawAtlasCell(canvas, bmpIcons, 4, 3, 1, 2,
                            px - exitSize * 0.55f, py - exitSize * 0.55f,
                            px + exitSize * 0.55f, py + exitSize * 0.55f, 0, spritePaint);
                } else if ("Lab".equals(exitKind)) {
                    drawAtlasCell(canvas, bmpIcons, 4, 3, 3, 2,
                            px - bldgSize * 0.5f, py - bldgSize * 0.80f,
                            px + bldgSize * 0.5f, py + bldgSize * 0.20f, 0, spritePaint);
                } else {
                    int bCol;
                    int bRow;
                    switch (exitKind) {
                        case "Center": bCol = 0; bRow = 0; break;
                        case "Mart": bCol = 1; bRow = 0; break;
                        case "Gym": bCol = 0; bRow = 1; break;
                        case "Cave": bCol = 1; bRow = 1; break;
                        case "Gate": bCol = 2; bRow = 1; break;
                        default: bCol = 2; bRow = 0; break; // Kalos House
                    }
                    drawAtlasCell(canvas, bmpBuildings, 3, 2, bCol, bRow,
                            px - bldgSize * 0.5f, py - bldgSize * 0.80f,
                            px + bldgSize * 0.5f, py + bldgSize * 0.20f, 0, spritePaint);
                }
                continue;
            }
            if (isTr && bmpIcons != null) {
                drawAtlasCell(canvas, bmpIcons, 4, 3, 1, 1,
                        px - pinSize * 0.5f, py - pinSize * 0.85f,
                        px + pinSize * 0.5f, py + pinSize * 0.15f, 0, spritePaint);
                continue;
            }
            if (isItem && bmpIcons != null) {
                int iCol = "Hidden".equals(poi.kind) ? 3 : 2;
                drawAtlasCell(canvas, bmpIcons, 4, 3, iCol, 1,
                        px - itemSize * 0.5f, py - itemSize * 0.5f,
                        px + itemSize * 0.5f, py + itemSize * 0.5f, 0, spritePaint);
                continue;
            }

            // Fallback / generic NPC circle
            float drawRad = isNpc ? Math.max(dp(2.2f), rad * 0.58f) : rad * 0.85f;
            fillPaint.setColor(poi.color);
            if (isExit) {
                tmpRect.set(px - rad, py - rad, px + rad, py + rad);
                canvas.drawRoundRect(tmpRect, rad * 0.4f, rad * 0.4f, fillPaint);
            } else {
                canvas.drawCircle(px, py, drawRad, fillPaint);
            }
            strokePaint.setColor(0xff0f172a);
            strokePaint.setStrokeWidth(dp(1.1f));
            canvas.drawCircle(px, py, drawRad, strokePaint);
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
            canvas.drawCircle(wx, wy, rad * 1.45f, strokePaint);
        }

        // Pass 5: Live Directional Blue Player Arrow (with soft halo)
        if (hasPlayer) {
            float px = baseLeft + (playerX - originX + 0.5f) * zoom;
            float py = baseTop + (playerY - originY + 0.5f) * zoom;
            float arrowSize = Math.max(dp(miniMode ? 18 : 22), zoom * 1.15f);
            fillPaint.setColor(0x5538bdf8);
            canvas.drawCircle(px, py, arrowSize * 0.52f, fillPaint);
            if (bmpIcons != null) {
                float rotDeg = 180f - (playerRot / 65536f) * 360f;
                canvas.save();
                canvas.rotate(rotDeg, px, py);
                drawAtlasCell(canvas, bmpIcons, 4, 3, 0, 1,
                        px - arrowSize * 0.5f, py - arrowSize * 0.5f,
                        px + arrowSize * 0.5f, py + arrowSize * 0.5f, 0, spritePaint);
                canvas.restore();
            } else {
                fillPaint.setColor(0xff2563eb);
                canvas.drawCircle(px, py, rad * 1.15f, fillPaint);
                strokePaint.setColor(0xffffffff);
                strokePaint.setStrokeWidth(dp(1.8f));
                canvas.drawCircle(px, py, rad * 1.15f, strokePaint);
                double ang = (playerRot / 65536.0) * Math.PI * 2.0;
                fillPaint.setColor(0xfffacc15);
                canvas.drawCircle(px + (float) Math.sin(ang) * rad * 0.7f,
                        py + (float) Math.cos(ang) * rad * 0.7f, rad * 0.36f, fillPaint);
            }
        }

        // Legend bar overlay (compact in miniMode)
        if (miniMode) {
            if (hasPlayer) {
                fillPaint.setColor(0xaa0f172a);
                canvas.drawRect(0, 0, getWidth(), dp(15), fillPaint);
                textPaint.setColor(0xffcbd5e1);
                textPaint.setTextSize(dp(8.5f));
                String label = posSrc.isEmpty()
                        ? String.format(Locale.ROOT, "(%.0f, %.0f)", playerX, playerY)
                        : String.format(Locale.ROOT, "(%.0f, %.0f) · %s", playerX, playerY, posSrc);
                canvas.drawText(label, dp(6), dp(11), textPaint);
            }
            return;
        }
        fillPaint.setColor(0xb00f172a);
        canvas.drawRect(0, 0, getWidth(), dp(20), fillPaint);
        textPaint.setColor(0xffe2e8f0);
        textPaint.setTextSize(dp(10));
        String hud = String.format(Locale.ROOT,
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
