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
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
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
        0xff64748b, // 22 Stairs E-W
        0xffcbd5e1, // 23 Plaza Mosaic Stonework
        0xfffacc15, // 24 Town Lamp Post
        0xff94a3b8, // 25 Indoor Counter / Desk
        0xffdc2626, // 26 Indoor Chair / Stool
        0xff4ade80, // 27 Mown Lawn Grass (BCH)
        0xff92400e, // 28 Low Stone & Brick Wall (BCH)
        0xff15803d, // 29 Ornamental Rose Hedge (BCH)
        0xff0f766e, // 30 Teal Wrought-Iron Fence (BCH)
        0xffc29b7a, // 31 Terracotta Brick Road (BCH)
        0xffa17c54, // 32 Outdoor Dirt Path (BCH)
        0xffe0f2fe, // 33 Poke Center Ice-White Floor
        0xff93c5fd, // 34 Poke Center Poke Ball Medallion
        0xffb47b44, // 35 Warm Oak Parquet
        0xfffafaf9, // 36 Boutique Diamond Marble
        0xfffef3c7, // 37 Cream & Gold Checkered Tile
        0xff1e3a8a, // 38 Royal Blue & Gold Rug
        0xff6b8f71, // 39 Sage Green & Gold Rug
        0xff9f1239, // 40 Plush Crimson Velvet Carpet
        0xff94a3b8, // 41 Polished Slate Limestone Hall
        0xffe2e8f0, // 42 Modern Lab White-Gray Tile
        0xff78350f, // 43 Rich Mahogany Cafe Planks
        0xfffbbf24, // 44 Gold & Cream Entrance Doormat
        0xff44403c, // 45 Interior Wainscoting Wall Top
        0xff92400e, // 46 Raised Wood Reception Trim
        0xff475569, // 47 Industrial Ribbed Steel Floor
        0xff1e293b, // 48 Dark Slate Gym & League Floor
    };

    private static final int BIOME_OUTDOOR = 0;
    private static final int BIOME_TOWN = 1;
    private static final int BIOME_INDOOR = 2;
    private static final int BIOME_CAVE = 3;
    private static final int BIOME_AUTUMN = 4;
    private static final int BIOME_SNOW = 5;
    private static final int BIOME_LAB = 6;

    private static Bitmap sCachedOrthoBmp;
    private static int sCachedOrthoZone = -1;
    private static int sCachedOrthoOx = -1;
    private static int sCachedOrthoOy = -1;
    private static int sCachedOrthoSeq = 0;

    private static int sSharedWpZone = -1;
    private static float sSharedWpX = -1f;
    private static float sSharedWpY = -1f;
    private static String sSharedWpLabel = "";

    private int mapZoneId = -1;
    private int originX, originY, mapW, mapH;
    private Bitmap orthoMapBitmap;
    private byte[] tiles = new byte[0];
    private String zoneName = "";
    private int zoneBiome = BIOME_OUTDOOR;
    private boolean isWoodIndoor = false;
    private boolean isBoutiqueIndoor = false;
    private boolean isCenterIndoor = false;
    private boolean isSchoolIndoor = false;
    private boolean isMarshZone = false;
    private boolean isRouteZone = false;
    private boolean isGymZone = false;
    private boolean isReflectionCave = false;
    private boolean isRoute9 = false;
    private boolean hasBchBrickTiles = false;
    private final List<Poi> pois = new ArrayList<>();
    private final List<TrainerCone> trainers = new ArrayList<>();
    private final List<WildMarker> liveWilds = new ArrayList<>();
    private byte[] cachedEventFlags = null;

    private float playerX, playerY;
    private float renderX, renderY;
    private float renderRotDeg = 180f;
    private boolean hasRenderPose;
    private long lastAnimNs;
    private boolean hasPlayer;
    private int playerRot;
    private String posSrc = "";
    private String cachedMiniLegend;
    private int cachedLegendX = Integer.MIN_VALUE;
    private int cachedLegendY = Integer.MIN_VALUE;
    private String cachedLegendSrc = "";
    private String cachedLegendWp = "";
    private int cachedLegendSteps = -1;

    private boolean miniMode = false;
    private boolean showExits = true, showTrainers = true, showItems = true, showNpcs = true;
    private float zoom = 14f;
    private float panX, panY;
    private boolean initializedCenter;

    private boolean hasWaypoint;
    private float wpX, wpY;
    private String wpLabel = "";
    private boolean pathDirty = true;
    private int lastPathStartX = Integer.MIN_VALUE;
    private int lastPathStartY = Integer.MIN_VALUE;
    private int lastPathGoalX = Integer.MIN_VALUE;
    private int lastPathGoalY = Integer.MIN_VALUE;
    private float[] routeTileX = new float[0];
    private float[] routeTileY = new float[0];
    private int routeNodeCount = 0;
    private int routeSteps = 0;
    private boolean routeDirectFallback = false;

    private float downX, downY, lastX, lastY;
    private boolean dragging;
    private OnPoiSelectedListener listener;

    private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint textPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint pathPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint routeCasePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint routeCorePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint tilePaint = new Paint();
    private final Paint spritePaint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
    private final Paint pixelArtPaint = new Paint();
    private final Paint orthoPaint = new Paint(Paint.FILTER_BITMAP_FLAG | Paint.DITHER_FLAG);
    private final Path tmpPath = new Path();
    private final Path tmpClipPath = new Path();
    private final Rect tmpSrc = new Rect();
    private final RectF tmpRect = new RectF();

    private boolean atlasesChecked = false;
    private Bitmap bmpTerrainA;
    private Bitmap bmpTerrainB;
    private Bitmap bmpTerrainC;
    private Bitmap bmpIcons;
    private Bitmap bmpBuildings;
    private Bitmap bmpProps;
    private Bitmap bmpDirtEdges;
    private Bitmap bmpGyms;
    private Bitmap bmpStorefronts;
    private Bitmap bmpLandmarks;
    private Bitmap bmpUnique;
    private Bitmap bmpBgBuildings;
    private Bitmap bmpInteriorFloors;
    private Bitmap bmpInteriorPropsA;
    private Bitmap bmpInteriorPropsB;
    private final HashMap<Long, Rect> cellCropCache = new HashMap<>();

    private static Bitmap sPlayerHeadBmp;
    private static final android.util.SparseArray<Bitmap> sNpcHeadCache =
            new android.util.SparseArray<>();
    private static final java.util.HashSet<Integer> sNpcHeadMiss = new java.util.HashSet<>();

    private static final class Poi {
        final float x, y;
        final float doorX, doorY;
        final String kind, label;
        final int color;
        final int span;
        final int model;
        final int rot;
        final float footW, footH;
        final int entityId;
        final int eventFlag;
        float liveX, liveY, liveRotDeg;
        float drawX, drawY, drawRotDeg;
        boolean liveVisible = true;
        boolean hasLivePose = false;
        boolean isDynamicLive = false;
        boolean liveSeen = false;
        boolean collected = false;

        Poi(float x, float y, String kind, String label, int color) {
            this(x, y, x, y, kind, label, color, 1, 0, 0, 0f, 0f, -1, 0);
        }

        Poi(float x, float y, String kind, String label, int color, int eventFlag) {
            this(x, y, x, y, kind, label, color, 1, 0, 0, 0f, 0f, -1, eventFlag);
        }

        Poi(float x, float y, String kind, String label, int color, int span, int model) {
            this(x, y, x, y, kind, label, color, span, model, 0, 0f, 0f, -1, 0);
        }

        Poi(float x, float y, float doorX, float doorY, String kind, String label, int color,
                int span, int model, float footW, float footH) {
            this(x, y, doorX, doorY, kind, label, color, span, model, 0, footW, footH, -1, 0);
        }

        Poi(float x, float y, String kind, String label, int color, int span, int model,
                int rot, float footW, float footH) {
            this(x, y, x, y, kind, label, color, span, model, rot, footW, footH, -1, 0);
        }

        Poi(float x, float y, float doorX, float doorY, String kind, String label, int color,
                int span, int model, int rot, float footW, float footH, int entityId) {
            this(x, y, doorX, doorY, kind, label, color, span, model, rot, footW, footH, entityId, 0);
        }

        Poi(float x, float y, float doorX, float doorY, String kind, String label, int color,
                int span, int model, int rot, float footW, float footH, int entityId, int eventFlag) {
            this.x = x;
            this.y = y;
            this.doorX = doorX;
            this.doorY = doorY;
            this.kind = kind;
            this.label = label;
            this.color = color;
            this.span = Math.max(1, span);
            this.model = Math.max(0, model);
            this.rot = ((rot % 360) + 360) % 360;
            this.footW = footW;
            this.footH = footH;
            this.entityId = entityId;
            this.eventFlag = eventFlag;
            this.liveX = x;
            this.liveY = y;
            this.liveRotDeg = this.rot;
            this.drawX = x;
            this.drawY = y;
            this.drawRotDeg = this.rot;
        }

        float activeX(boolean orthoMode) {
            return (orthoMode && kind.startsWith("Exit:")) ? doorX : x;
        }

        float activeY(boolean orthoMode) {
            return (orthoMode && kind.startsWith("Exit:")) ? doorY : y;
        }

        float currentX(boolean orthoMode) {
            return hasLivePose ? drawX : activeX(orthoMode);
        }

        float currentY(boolean orthoMode) {
            return hasLivePose ? drawY : activeY(orthoMode);
        }

        float currentRotDeg() {
            return hasLivePose ? drawRotDeg : rot;
        }
    }

    private static final class TrainerCone {
        final float x, y;
        final int dir, sight, id, trainerId;
        float liveX, liveY, liveRotDeg;
        float drawX, drawY, drawRotDeg;
        boolean liveVisible = true;
        boolean defeated = false;
        boolean hasLivePose = false;

        TrainerCone(float x, float y, int dir, int sight, int id, int trainerId) {
            this.x = x;
            this.y = y;
            this.dir = dir;
            this.sight = sight;
            this.id = id;
            this.trainerId = trainerId;
            float deg = dirToCompassDeg(dir);
            this.liveX = x;
            this.liveY = y;
            this.liveRotDeg = deg;
            this.drawX = x;
            this.drawY = y;
            this.drawRotDeg = deg;
        }
    }

    private static final class WildMarker {
        final int id;
        final int species;
        final boolean shiny;
        float liveX, liveY;
        float drawX, drawY;
        boolean seen;

        WildMarker(int id, int species, boolean shiny, float x, float y) {
            this.id = id;
            this.species = species;
            this.shiny = shiny;
            this.liveX = x;
            this.liveY = y;
            this.drawX = x;
            this.drawY = y;
            this.seen = true;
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
        routeCasePaint.setStyle(Paint.Style.STROKE);
        routeCasePaint.setStrokeCap(Paint.Cap.ROUND);
        routeCasePaint.setStrokeJoin(Paint.Join.ROUND);
        routeCorePaint.setStyle(Paint.Style.STROKE);
        routeCorePaint.setStrokeCap(Paint.Cap.ROUND);
        routeCorePaint.setStrokeJoin(Paint.Join.ROUND);
        tilePaint.setFilterBitmap(true);
        tilePaint.setAntiAlias(false);
        tilePaint.setDither(true);
        pixelArtPaint.setAntiAlias(false);
        pixelArtPaint.setFilterBitmap(false);
        pixelArtPaint.setDither(false);
        this.zoom = dp(24);
    }

    private static Bitmap decodeHeadIconArgb(int modelId) {
        try {
            int[] argb = PokeZCompanion.nativeNpcHeadIconArgb(modelId);
            if (argb != null && argb.length >= 2) {
                int bw = argb[0];
                int bh = argb[1];
                if (bw > 0 && bh > 0 && argb.length >= 2 + bw * bh) {
                    return Bitmap.createBitmap(argb, 2, bw, bw, bh, Bitmap.Config.ARGB_8888);
                }
            }
        } catch (Throwable ignored) {
        }
        return null;
    }

    private static void ensurePlayerHeadBitmap() {
        if (sPlayerHeadBmp == null || sPlayerHeadBmp.isRecycled()) {
            sPlayerHeadBmp = decodeHeadIconArgb(-1);
        }
    }

    private static void warmNpcHeadBitmap(int modelId) {
        if (modelId <= 0 || modelId >= 0x1000 || sNpcHeadMiss.contains(modelId)) return;
        Bitmap existing = sNpcHeadCache.get(modelId);
        if (existing != null && !existing.isRecycled()) return;
        Bitmap bmp = decodeHeadIconArgb(modelId);
        if (bmp != null) {
            sNpcHeadCache.put(modelId, bmp);
        } else {
            sNpcHeadMiss.add(modelId);
        }
    }

    private static Bitmap getCachedNpcHeadBitmap(int modelId) {
        if (modelId <= 0 || modelId >= 0x1000) return null;
        Bitmap bmp = sNpcHeadCache.get(modelId);
        return (bmp != null && !bmp.isRecycled()) ? bmp : null;
    }

    private static int dirToCompassDeg(int dir) {
        switch (dir) {
            case 0: return 0;   // North
            case 2: return 270; // West
            case 3: return 90;  // East
            default: return 180; // South
        }
    }

    private void drawHeadIconToken(Canvas canvas, Bitmap head, float px, float py, float headSize,
            int backFill, int ringColor, float ringStrokeDp, boolean softHalo,
            float facingDeg, int arrowColor) {
        float r = headSize * 0.56f;
        float ringR = r + dp(1.1f);
        if (softHalo) {
            fillPaint.setColor(0x4438bdf8);
            canvas.drawCircle(px, py, r + dp(3.0f), fillPaint);
        }
        fillPaint.setColor(backFill);
        canvas.drawCircle(px, py, r + dp(0.8f), fillPaint);
        strokePaint.setStyle(Paint.Style.STROKE);
        strokePaint.setColor(ringColor);
        strokePaint.setStrokeWidth(dp(ringStrokeDp));
        canvas.drawCircle(px, py, ringR, strokePaint);

        // Little outward-pointing facing arrow anchored on the ring edge
        float arrowLen = Math.max(dp(miniMode ? 3.8f : 5.0f), headSize * 0.24f);
        float arrowHalfW = arrowLen * 0.82f;
        canvas.save();
        canvas.rotate(facingDeg, px, py);
        tmpPath.reset();
        tmpPath.moveTo(px, py - ringR - arrowLen);
        tmpPath.lineTo(px - arrowHalfW, py - ringR + dp(0.7f));
        tmpPath.lineTo(px + arrowHalfW, py - ringR + dp(0.7f));
        tmpPath.close();
        strokePaint.setStyle(Paint.Style.STROKE);
        strokePaint.setStrokeJoin(Paint.Join.ROUND);
        strokePaint.setColor(0xe6081224);
        strokePaint.setStrokeWidth(dp(miniMode ? 1.8f : 2.2f));
        canvas.drawPath(tmpPath, strokePaint);
        fillPaint.setColor(arrowColor);
        canvas.drawPath(tmpPath, fillPaint);
        canvas.restore();

        float half = headSize * 0.5f;
        tmpRect.set(px - half, py - half, px + half, py + half);
        canvas.drawBitmap(head, null, tmpRect, pixelArtPaint);
    }

    private void ensureAtlases() {
        if (atlasesChecked) return;
        atlasesChecked = true;
        Context ctx = getContext();
        bmpTerrainA = PokeZTheme.optionalResBitmap(ctx, "pz_map_terrain_a");
        bmpTerrainB = PokeZTheme.optionalResBitmap(ctx, "pz_map_terrain_b");
        bmpTerrainC = PokeZTheme.optionalResBitmap(ctx, "pz_map_terrain_c");
        bmpIcons = PokeZTheme.optionalResBitmap(ctx, "pz_map_icons");
        bmpBuildings = PokeZTheme.optionalResBitmap(ctx, "pz_map_buildings");
        bmpProps = PokeZTheme.optionalResBitmap(ctx, "pz_map_props");
        bmpDirtEdges = PokeZTheme.optionalResBitmap(ctx, "pz_map_dirt_edges");
        bmpGyms = PokeZTheme.optionalResBitmap(ctx, "pz_map_gyms");
        bmpStorefronts = PokeZTheme.optionalResBitmap(ctx, "pz_map_storefronts");
        bmpLandmarks = PokeZTheme.optionalResBitmap(ctx, "pz_map_landmarks");
        bmpUnique = PokeZTheme.optionalResBitmap(ctx, "pz_map_unique");
        bmpBgBuildings = PokeZTheme.optionalResBitmap(ctx, "pz_map_bg_buildings");
        bmpInteriorFloors = PokeZTheme.optionalResBitmap(ctx, "pz_map_interior_floors");
        bmpInteriorPropsA = PokeZTheme.optionalResBitmap(ctx, "pz_map_interior_props_a");
        bmpInteriorPropsB = PokeZTheme.optionalResBitmap(ctx, "pz_map_interior_props_b");
    }

    private Rect getTightCellRect(Bitmap bmp, int cols, int rows, int col, int row) {
        int cw = Math.max(1, bmp.getWidth() / cols);
        int ch = Math.max(1, bmp.getHeight() / rows);
        int cx0 = col * cw;
        int cy0 = row * ch;
        int cellIdx = row * cols + col;
        long key = (((long) System.identityHashCode(bmp)) << 32)
                | ((cols & 0xFFFL) << 20)
                | ((rows & 0xFFL) << 12)
                | (cellIdx & 0xFFFL);
        Rect cached = cellCropCache.get(key);
        if (cached != null) return cached;

        int[] px = new int[cw * ch];
        bmp.getPixels(px, 0, cw, cx0, cy0, cw, ch);
        int minX = cw;
        int minY = ch;
        int maxX = -1;
        int maxY = -1;
        for (int yy = 0; yy < ch; yy++) {
            int rowOff = yy * cw;
            for (int xx = 0; xx < cw; xx++) {
                if ((px[rowOff + xx] >>> 24) > 20) {
                    if (xx < minX) minX = xx;
                    if (xx > maxX) maxX = xx;
                    if (yy < minY) minY = yy;
                    if (yy > maxY) maxY = yy;
                }
            }
        }
        Rect r = (minX <= maxX && minY <= maxY)
                ? new Rect(cx0 + minX, cy0 + minY, cx0 + maxX + 1, cy0 + maxY + 1)
                : new Rect(cx0, cy0, cx0 + cw, cy0 + ch);
        cellCropCache.put(key, r);
        return r;
    }

    private void drawAtlasCellTight(Canvas c, Bitmap bmp, int cols, int rows, int col, int row,
            float cx, float botY, float maxW, float maxH, boolean preserveTallAspect, Paint p) {
        if (bmp == null) return;
        Rect src = getTightCellRect(bmp, cols, rows, col, row);
        float drawW = maxW;
        if (preserveTallAspect && src.height() > 0 && maxH > 0f) {
            float srcRatio = (float) src.width() / (float) src.height();
            drawW = Math.min(maxW, maxH * srcRatio * 1.25f);
        }
        tmpRect.set(cx - drawW * 0.5f, botY - maxH, cx + drawW * 0.5f, botY);
        c.drawBitmap(bmp, src, tmpRect, p);
    }

    private void drawAtlasCellFit(Canvas c, Bitmap bmp, int cols, int rows, int col, int row,
            float cx, float botY, float maxW, float maxH, Paint p) {
        if (bmp == null) return;
        Rect src = getTightCellRect(bmp, cols, rows, col, row);
        float sw = Math.max(1f, src.width());
        float sh = Math.max(1f, src.height());
        float scale = Math.min(maxW / sw, maxH / sh);
        float drawW = sw * scale;
        float drawH = sh * scale;
        tmpRect.set(cx - drawW * 0.5f, botY - drawH, cx + drawW * 0.5f, botY);
        c.drawBitmap(bmp, src, tmpRect, p);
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
        this.pathDirty = true;
        if (mapZoneId >= 0) {
            sSharedWpZone = mapZoneId;
            sSharedWpX = x;
            sSharedWpY = y;
            sSharedWpLabel = this.wpLabel;
        }
        invalidate();
    }

    void clearWaypoint() {
        this.hasWaypoint = false;
        this.wpLabel = "";
        this.routeNodeCount = 0;
        this.routeSteps = 0;
        this.pathDirty = true;
        sSharedWpZone = -1;
        sSharedWpLabel = "";
        invalidate();
    }

    boolean hasActiveWaypoint() {
        return hasWaypoint;
    }

    float activeWaypointX() {
        return wpX;
    }

    float activeWaypointY() {
        return wpY;
    }

    String activeWaypointLabel() {
        return wpLabel;
    }

    int activeRouteSteps() {
        ensureRoutePathComputed();
        return routeSteps;
    }

    private boolean syncSharedWaypoint() {
        if (mapZoneId < 0) return false;
        if (sSharedWpZone == mapZoneId) {
            if (!hasWaypoint
                    || Math.abs(wpX - sSharedWpX) > 0.05f
                    || Math.abs(wpY - sSharedWpY) > 0.05f
                    || !wpLabel.equals(sSharedWpLabel)) {
                wpX = sSharedWpX;
                wpY = sSharedWpY;
                wpLabel = sSharedWpLabel;
                hasWaypoint = true;
                pathDirty = true;
                return true;
            }
        } else if (hasWaypoint) {
            hasWaypoint = false;
            wpLabel = "";
            routeNodeCount = 0;
            routeSteps = 0;
            pathDirty = true;
            return true;
        }
        return false;
    }

    void updatePlayer(float tx, float ty, int rot, boolean valid) {
        updatePlayer(tx, ty, rot, valid, posSrc);
    }

    void updatePlayer(float tx, float ty, int rot, boolean valid, String src) {
        String cleanSrc = src == null ? "" : src;
        boolean wpSynced = syncSharedWaypoint();
        if (hasWaypoint && valid && Math.hypot(tx - wpX, ty - wpY) <= 1.20f) {
            clearWaypoint();
            wpSynced = true;
        }
        if (!wpSynced && valid == hasPlayer && rot == playerRot && cleanSrc.equals(posSrc)
                && Math.abs(tx - playerX) < 0.002f && Math.abs(ty - playerY) < 0.002f) {
            return;
        }
        int prevTileX = Math.round(this.playerX);
        int prevTileY = Math.round(this.playerY);
        this.playerX = tx;
        this.playerY = ty;
        this.playerRot = rot;
        this.hasPlayer = valid;
        this.posSrc = cleanSrc;
        if (!valid) {
            this.hasRenderPose = false;
        } else if (!this.hasRenderPose || !this.miniMode || Math.hypot(tx - this.renderX, ty - this.renderY) > 3.0) {
            this.renderX = tx;
            this.renderY = ty;
            this.renderRotDeg = 180f - (rot / 65536f) * 360f;
            this.hasRenderPose = true;
            this.lastAnimNs = System.nanoTime();
        }
        if (Math.round(tx) != prevTileX || Math.round(ty) != prevTileY) {
            this.pathDirty = true;
        }
        invalidate();
    }

    void updateLiveNpcs(float[] packed, int count) {
        if (mapZoneId < 0) return;
        for (Poi poi : pois) {
            if (poi.isDynamicLive) {
                poi.liveSeen = false;
            }
        }
        int limit = packed == null ? 0 : Math.min(Math.max(0, count), packed.length / 6);
        boolean changed = false;
        for (int i = 0; i < limit; i++) {
            int off = i * 6;
            int id = Math.round(packed[off]);
            int model = Math.round(packed[off + 1]);
            float tx = packed[off + 2];
            float ty = packed[off + 3];
            float deg = packed[off + 4];
            boolean vis = packed[off + 5] > 0.5f;
            if (id < 0 || !Float.isFinite(tx) || !Float.isFinite(ty) || !Float.isFinite(deg)) {
                continue;
            }
            if (mapW > 0 && mapH > 0 && (tx < originX - 8f || tx > originX + mapW + 8f
                    || ty < originY - 8f || ty > originY + mapH + 8f)) {
                continue;
            }
            boolean matched = false;
            for (Poi poi : pois) {
                if (poi.isDynamicLive || poi.entityId != id) continue;
                if (!"NPC".equals(poi.kind) && !"Trainer".equals(poi.kind)) continue;
                matched = true;
                boolean wasVis = poi.liveVisible;
                boolean first = !poi.hasLivePose;
                boolean jump = Math.hypot(tx - poi.drawX, ty - poi.drawY) > 4.0;
                if (first || Math.abs(tx - poi.liveX) > 0.002f || Math.abs(ty - poi.liveY) > 0.002f
                        || Math.abs(deg - poi.liveRotDeg) > 0.5f || wasVis != vis) {
                    changed = true;
                }
                poi.liveX = tx;
                poi.liveY = ty;
                poi.liveRotDeg = deg;
                poi.liveVisible = vis;
                poi.hasLivePose = true;
                if (first || jump) {
                    poi.drawX = tx;
                    poi.drawY = ty;
                    poi.drawRotDeg = deg;
                }
            }
            for (TrainerCone tc : trainers) {
                if (tc.id != id) continue;
                matched = true;
                boolean wasVis = tc.liveVisible;
                boolean first = !tc.hasLivePose;
                boolean jump = Math.hypot(tx - tc.drawX, ty - tc.drawY) > 4.0;
                if (first || Math.abs(tx - tc.liveX) > 0.002f || Math.abs(ty - tc.liveY) > 0.002f
                        || Math.abs(deg - tc.liveRotDeg) > 0.5f || wasVis != vis) {
                    changed = true;
                }
                tc.liveX = tx;
                tc.liveY = ty;
                tc.liveRotDeg = deg;
                tc.liveVisible = vis;
                tc.hasLivePose = true;
                if (first || jump) {
                    tc.drawX = tx;
                    tc.drawY = ty;
                    tc.drawRotDeg = deg;
                }
            }
            if (!matched) {
                Poi dynBest = null;
                double dynBestDist2 = Double.MAX_VALUE;
                for (Poi poi : pois) {
                    if (!poi.isDynamicLive || poi.liveSeen || poi.entityId != id || poi.model != model) {
                        continue;
                    }
                    double dx = poi.liveX - tx;
                    double dy = poi.liveY - ty;
                    double d2 = dx * dx + dy * dy;
                    if (d2 < dynBestDist2) {
                        dynBestDist2 = d2;
                        dynBest = poi;
                    }
                }
                if (dynBest != null) {
                    dynBest.liveSeen = true;
                    boolean wasVis = dynBest.liveVisible;
                    boolean jump = Math.hypot(tx - dynBest.drawX, ty - dynBest.drawY) > 4.0;
                    if (Math.abs(tx - dynBest.liveX) > 0.002f || Math.abs(ty - dynBest.liveY) > 0.002f
                            || Math.abs(deg - dynBest.liveRotDeg) > 0.5f || wasVis != vis) {
                        changed = true;
                    }
                    dynBest.liveX = tx;
                    dynBest.liveY = ty;
                    dynBest.liveRotDeg = deg;
                    dynBest.liveVisible = vis;
                    dynBest.hasLivePose = true;
                    if (jump) {
                        dynBest.drawX = tx;
                        dynBest.drawY = ty;
                        dynBest.drawRotDeg = deg;
                    }
                } else if (vis && model > 0 && model < 0x1000) {
                    warmNpcHeadBitmap(model);
                    if (getCachedNpcHeadBitmap(model) != null) {
                        Poi dynPoi = new Poi(tx, ty, tx, ty, "NPC", "NPC #" + id, 0xffcbd5e1,
                                1, model, Math.round(deg), 0f, 0f, id);
                        dynPoi.isDynamicLive = true;
                        dynPoi.hasLivePose = true;
                        dynPoi.liveVisible = true;
                        dynPoi.liveSeen = true;
                        pois.add(dynPoi);
                        changed = true;
                    }
                }
            }
        }
        for (int i = pois.size() - 1; i >= 0; i--) {
            Poi poi = pois.get(i);
            if (poi.isDynamicLive && !poi.liveSeen) {
                pois.remove(i);
                changed = true;
            }
        }
        if (changed) {
            invalidate();
        }
    }

    void updateLiveWilds(float[] packed, int count) {
        if (mapZoneId < 0) return;
        for (int i = 0; i < liveWilds.size(); i++) {
            liveWilds.get(i).seen = false;
        }
        boolean changed = false;
        int limit = packed == null ? 0 : Math.min(Math.max(0, count), packed.length / 5);
        for (int i = 0; i < limit; i++) {
            int off = i * 5;
            int id = Math.round(packed[off]);
            int species = Math.round(packed[off + 1]);
            float tx = packed[off + 2];
            float ty = packed[off + 3];
            boolean shiny = packed[off + 4] > 0.5f;
            if (species <= 0 || !Float.isFinite(tx) || !Float.isFinite(ty)) continue;
            if (mapW > 0 && mapH > 0 && (tx < originX - 8f || tx > originX + mapW + 8f
                    || ty < originY - 8f || ty > originY + mapH + 8f)) {
                continue;
            }
            WildMarker found = null;
            for (int j = 0; j < liveWilds.size(); j++) {
                WildMarker wm = liveWilds.get(j);
                if (wm.id == id && wm.species == species) {
                    found = wm;
                    break;
                }
            }
            if (found != null) {
                found.seen = true;
                boolean jump = Math.hypot(tx - found.drawX, ty - found.drawY) > 4.0;
                if (Math.abs(tx - found.liveX) > 0.002f || Math.abs(ty - found.liveY) > 0.002f) {
                    changed = true;
                }
                found.liveX = tx;
                found.liveY = ty;
                if (jump) {
                    found.drawX = tx;
                    found.drawY = ty;
                }
            } else {
                liveWilds.add(new WildMarker(id, species, shiny, tx, ty));
                changed = true;
            }
        }
        for (int i = liveWilds.size() - 1; i >= 0; i--) {
            if (!liveWilds.get(i).seen) {
                liveWilds.remove(i);
                changed = true;
            }
        }
        if (changed) {
            invalidate();
        }
    }

    void updateEventFlags(byte[] flags) {
        if (flags == null || flags.length < 416) return;
        if (cachedEventFlags == null || cachedEventFlags.length < 416) {
            cachedEventFlags = new byte[416];
        }
        System.arraycopy(flags, 0, cachedEventFlags, 0, 416);
        if (applyEventFlagsToEntities()) {
            invalidate();
        }
    }

    private boolean applyEventFlagsToEntities() {
        if (cachedEventFlags == null || cachedEventFlags.length < 416) return false;
        boolean changed = false;
        for (int i = 0; i < trainers.size(); i++) {
            TrainerCone tc = trainers.get(i);
            if (tc.trainerId >= 1 && tc.trainerId <= 613) {
                int flag = 1740 + tc.trainerId;
                boolean beaten = ((cachedEventFlags[flag >> 3] & 0xFF) & (1 << (flag & 7))) != 0;
                if (tc.defeated != beaten) {
                    tc.defeated = beaten;
                    changed = true;
                }
            }
        }
        for (int i = 0; i < pois.size(); i++) {
            Poi poi = pois.get(i);
            if (("Item".equals(poi.kind) || "Hidden".equals(poi.kind))
                    && poi.eventFlag > 0 && poi.eventFlag < 3328) {
                boolean picked = ((cachedEventFlags[poi.eventFlag >> 3] & 0xFF)
                        & (1 << (poi.eventFlag & 7))) != 0;
                if (poi.collected != picked) {
                    poi.collected = picked;
                    changed = true;
                }
            }
        }
        return changed;
    }

    private void classifyZoneBiome(String rawName, boolean forceIndoor) {
        zoneName = rawName == null ? "" : rawName;
        String lower = zoneName.toLowerCase(Locale.ROOT);
        isBoutiqueIndoor = containsAny(lower, "boutique", "salon", "coiffure");
        isCenterIndoor = containsAny(lower, "center");
        isSchoolIndoor = containsAny(lower, "trainer's school", "school");
        isWoodIndoor = !isBoutiqueIndoor && containsAny(lower, "house", "home", "room", "cafe",
                "café", "hotel", "trainer's school", "school");
        isMarshZone = containsAny(lower, "route 14", "swamp", "marsh");
        isRouteZone = containsAny(lower, "route");
        isGymZone = containsAny(lower, "gym");
        isReflectionCave = containsAny(lower, "reflection");
        isRoute9 = containsAny(lower, "route 9");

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
            mapZoneId = -1;
            hasRenderPose = false;
            mapW = 0;
            mapH = 0;
            orthoMapBitmap = null;
            tiles = new byte[0];
            zoneName = "";
            zoneBiome = BIOME_OUTDOOR;
            isWoodIndoor = false;
            isBoutiqueIndoor = false;
            isCenterIndoor = false;
            isSchoolIndoor = false;
            isMarshZone = false;
            isRouteZone = false;
            isGymZone = false;
            isReflectionCave = false;
            isRoute9 = false;
            hasBchBrickTiles = false;
            pois.clear();
            trainers.clear();
            liveWilds.clear();
            routeNodeCount = 0;
            pathDirty = true;
            invalidate();
            return;
        }
        int newZoneId = map.optInt("zone_id", -1);
        int renderSeq = map.optInt("render_seq", 0);
        if (newZoneId != mapZoneId) {
            hasRenderPose = false;
            liveWilds.clear();
        }
        mapZoneId = newZoneId;
        classifyZoneBiome(map.optString("name", ""), map.optBoolean("is_indoor", false));
        hasBchBrickTiles = false;
        originX = map.optInt("origin_x");
        originY = map.optInt("origin_y");
        mapW = Math.max(0, map.optInt("width"));
        mapH = Math.max(0, map.optInt("height"));

        if (renderSeq > 0) {
            if (sCachedOrthoBmp != null
                    && sCachedOrthoZone == newZoneId
                    && sCachedOrthoOx == originX
                    && sCachedOrthoOy == originY
                    && sCachedOrthoSeq == renderSeq) {
                orthoMapBitmap = sCachedOrthoBmp;
            } else {
                Bitmap decoded = null;
                try {
                    int[] argb = PokeZCompanion.nativeZoneMapImageArgb(newZoneId, originX, originY);
                    if (argb != null && argb.length >= 2) {
                        int bw = argb[0];
                        int bh = argb[1];
                        if (bw > 0 && bh > 0 && argb.length >= 2 + bw * bh) {
                            decoded = Bitmap.createBitmap(argb, 2, bw, bw, bh, Bitmap.Config.ARGB_8888);
                        }
                    }
                } catch (Throwable ignored) {
                }
                orthoMapBitmap = decoded;
                if (decoded != null) {
                    sCachedOrthoBmp = decoded;
                    sCachedOrthoZone = newZoneId;
                    sCachedOrthoOx = originX;
                    sCachedOrthoOy = originY;
                    sCachedOrthoSeq = renderSeq;
                }
            }
        } else {
            orthoMapBitmap = null;
        }
        String hex = map.optString("tiles_hex", "");
        int n = Math.min(mapW * mapH, hex.length() / 2);
        tiles = new byte[mapW * mapH];
        for (int i = 0; i < n; i++) {
            try {
                tiles[i] = (byte) Integer.parseInt(hex.substring(i * 2, i * 2 + 2), 16);
                if ((tiles[i] & 0xFF) == 31) {
                    hasBchBrickTiles = true;
                }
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
                float doorX = (float) w.optDouble("x");
                float doorY = (float) w.optDouble("y");
                float bldgCx = (float) w.optDouble("bldg_cx", 0.0);
                float wx = bldgCx > 0.5f ? bldgCx : doorX;
                float bw = (float) w.optDouble("bldg_w", 0.0);
                float bh = (float) w.optDouble("bldg_h", 0.0);
                pois.add(new Poi(wx, doorY, doorX, doorY,
                        "Exit:" + kind, w.optString("dest_name", "Exit"), c, 1, 0, bw, bh));
            }
        }
        ensurePlayerHeadBitmap();
        JSONArray tr = map.optJSONArray("trainers");
        if (tr != null) {
            for (int i = 0; i < tr.length(); i++) {
                JSONObject t = tr.optJSONObject(i);
                if (t == null) continue;
                TrainerCone tc = new TrainerCone((float) t.optDouble("x"), (float) t.optDouble("y"),
                        t.optInt("dir"), t.optInt("sight"), t.optInt("id"), t.optInt("trainer_id", 0));
                int trModel = t.optInt("model", 0);
                warmNpcHeadBitmap(trModel);
                trainers.add(tc);
                pois.add(new Poi(tc.x, tc.y, tc.x, tc.y, "Trainer", "Trainer #" + tc.id, 0xffef4444,
                        1, trModel, dirToCompassDeg(tc.dir), 0f, 0f, tc.id));
            }
        }
        JSONArray its = map.optJSONArray("items");
        if (its != null) {
            for (int i = 0; i < its.length(); i++) {
                JSONObject it = its.optJSONObject(i);
                if (it == null) continue;
                String kind = it.optString("kind", "Item");
                String resolved = it.optString("label", "");
                String itemLabel = !resolved.isEmpty()
                        ? ("Hidden".equals(kind) && !"Berry Tree".equals(resolved)
                                ? ("Hidden: " + resolved) : resolved)
                        : (kind + " #" + it.optInt("script"));
                int evFlag = it.optInt("event_flag", 0);
                pois.add(new Poi((float) it.optDouble("x"), (float) it.optDouble("y"),
                        kind, itemLabel,
                        "Hidden".equals(kind) ? 0xff38bdf8 : 0xfffacc15, evFlag));
            }
        }
        JSONArray npcs = map.optJSONArray("npcs");
        if (npcs != null) {
            for (int i = 0; i < npcs.length(); i++) {
                JSONObject npc = npcs.optJSONObject(i);
                if (npc == null) continue;
                String kind = npc.optString("kind", "NPC");
                int model = npc.optInt("model", 0);
                if ("NPC".equals(kind)) {
                    warmNpcHeadBitmap(model);
                }
                int span = ("Fountain".equals(kind) || "BgBldg".equals(kind))
                        ? Math.max(1, npc.optInt("script", 5))
                        : "CafeTable".equals(kind) ? 3
                        : Math.max(1, model);
                int col = "Fountain".equals(kind) ? 0xff38bdf8
                        : ("Billboard".equals(kind) || "Sign".equals(kind)) ? 0xff60a5fa
                        : "BgBldg".equals(kind) ? 0xffa8a29e
                        : ("CafeTable".equals(kind) || "Bench".equals(kind)) ? 0xffd97706
                        : "GymStatue".equals(kind) ? 0xfffbbf24
                        : "CutTree".equals(kind) ? 0xff22c55e
                        : "StrengthBoulder".equals(kind) ? 0xff94a3b8
                        : "RockSmash".equals(kind) ? 0xffb45309
                        : kind.startsWith("Furn:") ? 0xff93c5fd
                        : 0xffcbd5e1;
                String lbl = "Fountain".equals(kind) ? "Plaza Fountain"
                        : "BgBldg".equals(kind) ? "Building"
                        : "CafeTable".equals(kind) ? "Café Table"
                        : "Bench".equals(kind) ? "Park Bench"
                        : "GymStatue".equals(kind) ? "Gym Statue"
                        : "CutTree".equals(kind) ? "Cuttable Tree (HM01)"
                        : "StrengthBoulder".equals(kind) ? "Strength Boulder (HM04)"
                        : "RockSmash".equals(kind) ? "Smashable Rock (TM94)"
                        : kind.startsWith("Furn:") ? kind.substring(5)
                        : (kind + " #" + npc.optInt("script"));
                float fx = (float) npc.optDouble("fx", npc.optDouble("x"));
                float fy = (float) npc.optDouble("fy", npc.optDouble("y"));
                int rot = npc.optInt("rot", 0);
                float fw = (float) npc.optDouble("w", 0.0);
                float fh = (float) npc.optDouble("h", 0.0);
                int entId = "NPC".equals(kind) ? npc.optInt("id", -1) : -1;
                pois.add(new Poi(fx, fy, fx, fy, kind, lbl, col, span, model, rot, fw, fh, entId));
            }
        }
        Collections.sort(pois, (a, b) -> Float.compare(a.y, b.y));
        applyEventFlagsToEntities();
        syncSharedWaypoint();
        pathDirty = true;
        if (!initializedCenter) {
            zoom = dp(miniMode ? 15 : 24);
            panX = 0f;
            panY = 0f;
            initializedCenter = true;
        }
        invalidate();
    }

    private static int colorForWarpKind(String kind) {
        if (kind.startsWith("Gym")) return 0xfff59e0b;
        if (kind.startsWith("Landmark:")) return 0xffa855f7;
        if (kind.startsWith("Store:")) return 0xff3b82f6;
        if (kind.startsWith("Unique:")) return 0xff14b8a6;
        switch (kind) {
            case "Center": return 0xfff43f5e;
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

    private static boolean isTownWalkableTile(int t) {
        return t == 1 || t == 20 || t == 21 || t == 23 || t == 24 || t == 27 || t == 31 || t == 32;
    }

    private static boolean isGrassBorderNeighbor(int t) {
        return t == 2 || t == 3 || t == 4 || t == 5 || t == 6 || t == 7
                || (t >= 10 && t <= 13) || t == 19 || t == 27 || t == 28 || t == 29 || t == 30;
    }

    private int tileAtGrid(int x, int y) {
        if (x < 0 || x >= mapW || y < 0 || y >= mapH) return 0;
        return tiles[y * mapW + x] & 0xFF;
    }

    private boolean isBarrierTile(int x, int y, int group) {
        return tileAtGrid(x, y) == group;
    }

    private boolean isVerticalBarrier(int x, int y, int group) {
        int hConn = (isBarrierTile(x - 1, y, group) ? 1 : 0) + (isBarrierTile(x + 1, y, group) ? 1 : 0);
        int vConn = (isBarrierTile(x, y - 1, group) ? 1 : 0) + (isBarrierTile(x, y + 1, group) ? 1 : 0);
        if (vConn > hConn) return true;
        if (hConn > vConn) return false;
        boolean walkLR = isTownWalkableTile(tileAtGrid(x - 1, y)) || isTownWalkableTile(tileAtGrid(x + 1, y));
        boolean walkUD = isTownWalkableTile(tileAtGrid(x, y - 1)) || isTownWalkableTile(tileAtGrid(x, y + 1));
        return walkLR && !walkUD;
    }

    private boolean isTownEdgeGrass(int x, int y) {
        if (zoneBiome != BIOME_TOWN) return false;
        boolean wWall = tileAtGrid(x - 1, y) == 2;
        boolean eWall = tileAtGrid(x + 1, y) == 2;
        boolean sWall = tileAtGrid(x, y + 1) == 2;
        if (wWall && !eWall && isTownWalkableTile(tileAtGrid(x + 1, y))
                && isTownWalkableTile(tileAtGrid(x + 2, y))
                && tileAtGrid(x - 1, y) != 19 && tileAtGrid(x, y - 1) != 19) {
            return true;
        }
        if (eWall && !wWall && isTownWalkableTile(tileAtGrid(x - 1, y))
                && isTownWalkableTile(tileAtGrid(x - 2, y))
                && tileAtGrid(x + 1, y) != 19 && tileAtGrid(x, y - 1) != 19) {
            return true;
        }
        if (sWall && tileAtGrid(x, y - 1) != 2
                && isTownWalkableTile(tileAtGrid(x, y - 1))
                && isTownWalkableTile(tileAtGrid(x, y - 2))) {
            return true;
        }
        return false;
    }

    private int underFloorForIndoorProp(int x, int y) {
        int[][] dirs = {{0, 1}, {0, -1}, {-1, 0}, {1, 0}, {-1, 1}, {1, 1}};
        for (int[] d : dirs) {
            int nt = tileAtGrid(x + d[0], y + d[1]);
            if (nt >= 33 && nt <= 48 && nt != 45) {
                return nt;
            }
        }
        return 1;
    }

    private void drawIndoorFixture(Canvas canvas, String kind, float px, float py, float z,
            int rot, float footW, float footH) {
        Bitmap sheet = null;
        int cols = 4, rows = 4, col = 0, row = 0;
        float w = z * 1.4f, h = z * 1.4f;
        switch (kind) {
            case "Furn:HealCounter": sheet = bmpInteriorPropsA; col = 0; row = 0; w = z * 4.4f; h = z * 2.9f; break;
            case "Furn:PC":          sheet = bmpInteriorPropsA; col = 1; row = 0; w = z * 1.2f; h = z * 2.0f; break;
            case "Furn:MartCounter": sheet = bmpInteriorPropsA; col = 2; row = 0; w = z * 2.4f; h = z * 1.6f; break;
            case "Furn:FitRoom":     sheet = bmpInteriorPropsA; col = 3; row = 0; w = z * 1.7f; h = z * 2.1f; break;
            case "Furn:Display":     sheet = bmpInteriorPropsA; col = 0; row = 1; w = z * 1.8f; h = z * 1.5f; break;
            case "Furn:Bed":         sheet = bmpInteriorPropsA; col = 1; row = 1; w = z * 1.5f; h = z * 2.2f; break;
            case "Furn:TV":          sheet = bmpInteriorPropsA; col = 2; row = 1; w = z * 2.1f; h = z * 1.7f; break;
            case "Furn:Bookshelf":   sheet = bmpInteriorPropsA; col = 3; row = 1; w = z * 1.6f; h = z * 1.9f; break;
            case "Furn:Cabinet":     sheet = bmpInteriorPropsA; col = 0; row = 2; w = z * 1.6f; h = z * 2.0f; break;
            case "Furn:Kitchen":     sheet = bmpInteriorPropsA; col = 1; row = 2; w = z * 2.3f; h = z * 1.5f; break;
            case "Furn:Fridge":      sheet = bmpInteriorPropsA; col = 2; row = 2; w = z * 1.2f; h = z * 2.0f; break;
            case "Furn:Table":       sheet = bmpInteriorPropsA; col = 3; row = 2; w = z * 2.0f; h = z * 1.4f; break;
            case "Furn:Plant":       sheet = bmpInteriorPropsA; col = 0; row = 3; w = z * 1.2f; h = z * 1.5f; break;
            case "Furn:Sofa":        sheet = bmpInteriorPropsA; col = 1; row = 3; w = z * 2.2f; h = z * 1.4f; break;
            case "Furn:Chair":       sheet = bmpInteriorPropsA; col = 2; row = 3; w = z * 0.95f; h = z * 1.35f; break;
            case "Furn:Desk":        sheet = bmpInteriorPropsA; col = 3; row = 3; w = z * 1.5f; h = z * 1.2f; break;
            case "Furn:CafeTable":   sheet = bmpInteriorPropsB; rows = 3; col = 0; row = 0; w = z * 1.4f; h = z * 1.5f; break;
            case "Furn:CafeChair":   sheet = bmpInteriorPropsB; rows = 3; col = 1; row = 0; w = z * 1.0f; h = z * 1.4f; break;
            case "Furn:Nightstand":  sheet = bmpInteriorPropsB; rows = 3; col = 2; row = 0; w = z * 1.1f; h = z * 1.3f; break;
            case "Furn:Vase":        sheet = bmpInteriorPropsB; rows = 3; col = 3; row = 0; w = z * 1.1f; h = z * 1.8f; break;
            case "Furn:Trash":       sheet = bmpInteriorPropsB; rows = 3; col = 0; row = 1; w = z * 0.9f; h = z * 1.3f; break;
            case "Furn:LabMachine":  sheet = bmpInteriorPropsB; rows = 3; col = 1; row = 1; w = z * 2.0f; h = z * 1.9f; break;
            case "Furn:Fireplace":   sheet = bmpInteriorPropsB; rows = 3; col = 2; row = 1; w = z * 2.0f; h = z * 2.1f; break;
            case "Furn:Elevator":    sheet = bmpInteriorPropsB; rows = 3; col = 3; row = 1; w = z * 2.2f; h = z * 2.1f; break;
            case "Furn:WarpPad":     sheet = bmpInteriorPropsB; rows = 3; col = 0; row = 2; w = z * 1.8f; h = z * 1.3f; break;
            case "Furn:Bench":       sheet = bmpInteriorPropsB; rows = 3; col = 1; row = 2; w = z * 2.2f; h = z * 1.4f; break;
            case "Furn:GymStatue":   sheet = bmpInteriorPropsB; rows = 3; col = 2; row = 2; w = z * 1.15f; h = z * 1.95f; break;
            case "Furn:Crate":       sheet = bmpInteriorPropsB; rows = 3; col = 3; row = 2; w = z * 1.1f; h = z * 1.5f; break;
            default: break;
        }
        if (footW > 0.6f && footH > 0.6f) {
            float major = Math.max(footW, footH);
            float baseMajor = Math.max(1.1f, Math.max(w, h) / z);
            float mult = Math.max(0.82f, Math.min(1.45f, major / baseMajor));
            w *= mult;
            h *= mult;
        }
        boolean isDirectional = "Furn:WarpPad".equals(kind)
                || "Furn:Bed".equals(kind)
                || "Furn:Sofa".equals(kind)
                || "Furn:Bench".equals(kind)
                || "Furn:Table".equals(kind)
                || "Furn:Desk".equals(kind)
                || "Furn:CafeTable".equals(kind);
        if (sheet != null) {
            if (rot != 0 && isDirectional) {
                float cwDeg = (360 - (rot % 360)) % 360;
                canvas.save();
                canvas.rotate(cwDeg, px, py);
                drawAtlasCellFit(canvas, sheet, cols, rows, col, row, px, py + h * 0.5f, w, h, spritePaint);
                canvas.restore();
            } else {
                float botY = py + h * 0.42f;
                boolean flipX = rot == 270 && ("Furn:Chair".equals(kind) || "Furn:CafeChair".equals(kind));
                if (flipX) {
                    canvas.save();
                    canvas.scale(-1f, 1f, px, py);
                    drawAtlasCellFit(canvas, sheet, cols, rows, col, row, px, botY, w, h, spritePaint);
                    canvas.restore();
                } else {
                    drawAtlasCellFit(canvas, sheet, cols, rows, col, row, px, botY, w, h, spritePaint);
                }
            }
            return;
        }
        float hw = z * 0.42f;
        float hh = z * 0.38f;
        tmpRect.set(px - hw, py - hh, px + hw, py + hh);
        fillPaint.setColor(0xff78350f);
        canvas.drawRoundRect(tmpRect, z * 0.12f, z * 0.12f, fillPaint);
        strokePaint.setColor(0xfffbbf24);
        strokePaint.setStrokeWidth(Math.max(1.2f, z * 0.06f));
        canvas.drawRoundRect(tmpRect, z * 0.12f, z * 0.12f, strokePaint);
    }

    private void drawRouteDirtEdges(Canvas canvas, int x, int y, float l, float t, float r, float b) {
        if (bmpDirtEdges == null) return;
        int ew = bmpDirtEdges.getWidth() / 2;
        int eh = bmpDirtEdges.getHeight();
        int stripSrcW = Math.max(1, Math.round(ew * 0.43f));
        float stripDstW = (r - l) * 0.43f;
        float stripDstH = (b - t) * 0.43f;
        float cx = (l + r) * 0.5f;
        float cy = (t + b) * 0.5f;

        if (isGrassBorderNeighbor(tileAtGrid(x - 1, y))) {
            tmpSrc.set(0, 0, stripSrcW, eh);
            tmpRect.set(l, t, l + stripDstW, b);
            canvas.drawBitmap(bmpDirtEdges, tmpSrc, tmpRect, tilePaint);
        }
        if (isGrassBorderNeighbor(tileAtGrid(x + 1, y))) {
            tmpSrc.set(ew * 2 - stripSrcW, 0, ew * 2, eh);
            tmpRect.set(r - stripDstW, t, r, b);
            canvas.drawBitmap(bmpDirtEdges, tmpSrc, tmpRect, tilePaint);
        }
        if (isGrassBorderNeighbor(tileAtGrid(x, y - 1))) {
            canvas.save();
            canvas.rotate(90f, cx, cy);
            tmpSrc.set(0, 0, stripSrcW, eh);
            tmpRect.set(cx - (b - t) * 0.5f, cy - (r - l) * 0.5f,
                    cx - (b - t) * 0.5f + stripDstH, cy + (r - l) * 0.5f);
            canvas.drawBitmap(bmpDirtEdges, tmpSrc, tmpRect, tilePaint);
            canvas.restore();
        }
        if (isGrassBorderNeighbor(tileAtGrid(x, y + 1))) {
            canvas.save();
            canvas.rotate(90f, cx, cy);
            tmpSrc.set(ew * 2 - stripSrcW, 0, ew * 2, eh);
            tmpRect.set(cx + (b - t) * 0.5f - stripDstH, cy - (r - l) * 0.5f,
                    cx + (b - t) * 0.5f, cy + (r - l) * 0.5f);
            canvas.drawBitmap(bmpDirtEdges, tmpSrc, tmpRect, tilePaint);
            canvas.restore();
        }
    }

    private void drawTerrainTile(Canvas canvas, int x, int y, int tid, float l, float t, float r, float b) {
        int wx = originX + x;
        int wy = originY + y;
        if (bmpTerrainA != null && bmpTerrainB != null) {
            Bitmap sheet = bmpTerrainA;
            int col = 0;
            int row = 0;
            boolean flipV = false;
            float rotDeg = 0f;
            boolean quadrant = false;
            switch (tid) {
                case 0:
                    if (bmpTerrainC != null) {
                        drawAtlasQuadrant(canvas, bmpTerrainC, 4, 4, 0, 0, wx, wy, l, t, r, b, tilePaint);
                    } else {
                        fillPaint.setColor(TILE_PALETTE[0]);
                        canvas.drawRect(l, t, r, b, fillPaint);
                    }
                    return;
                case 1:
                    if (zoneBiome == BIOME_LAB) {
                        if (bmpInteriorFloors != null) {
                            sheet = bmpInteriorFloors; col = 1; row = 2; // Modern Lab Clean White-Gray Tile
                        } else {
                            sheet = bmpTerrainB; col = 1; row = 3; // Metal grate/lab
                        }
                    } else if (zoneBiome == BIOME_INDOOR) {
                        if (isGymZone && bmpInteriorFloors != null) {
                            sheet = bmpInteriorFloors; col = 3; row = 3; // Dark Slate Gym Floor
                            quadrant = true;
                        } else if (isGymZone && bmpTerrainC != null) {
                            sheet = bmpTerrainC; col = 1; row = 3;
                        } else if (isCenterIndoor && bmpInteriorFloors != null) {
                            sheet = bmpInteriorFloors; col = 0; row = 0; // Poke Center Ice-White Floor
                            quadrant = true;
                        } else if (isBoutiqueIndoor && bmpInteriorFloors != null) {
                            sheet = bmpInteriorFloors; col = 3; row = 0; // Boutique Diamond Marble
                            quadrant = true;
                        } else if (isBoutiqueIndoor && bmpTerrainC != null) {
                            sheet = bmpTerrainC; col = 1; row = 1;
                        } else if (isWoodIndoor && bmpInteriorFloors != null) {
                            sheet = bmpInteriorFloors; col = 2; row = 0; // Warm Oak Parquet
                            quadrant = true;
                        } else if (isWoodIndoor) {
                            sheet = bmpTerrainB; col = 2; row = 3;
                            quadrant = true;
                        } else if (bmpInteriorFloors != null) {
                            sheet = bmpInteriorFloors; col = 0; row = 2; // Polished Slate Limestone Hall
                            quadrant = true;
                        } else {
                            col = 3; row = 3;
                            quadrant = true;
                        }
                    } else if (zoneBiome == BIOME_CAVE) {
                        if (isReflectionCave && bmpTerrainC != null) {
                            sheet = bmpTerrainC; col = 0; row = 3; // Reflection cave mirror floor
                        } else {
                            col = 3; row = 2; // Cave rock floor
                        }
                        quadrant = true;
                    } else if (zoneBiome == BIOME_SNOW) {
                        if (bmpTerrainC != null) {
                            sheet = bmpTerrainC; col = 0; row = 2; // Deep snowdrift
                        } else {
                            col = 1; row = 3; // Snow
                        }
                        quadrant = true;
                    } else if (isWaterBridgeTile(x, y)) {
                        sheet = bmpTerrainB; col = 1; row = 0; // Wooden bridge
                    } else if (zoneBiome == BIOME_AUTUMN) {
                        if (isMarshZone && bmpTerrainC != null) {
                            sheet = bmpTerrainC; col = 3; row = 1; // Rainwater puddle
                        } else {
                            sheet = bmpTerrainB;
                            col = isMarshZone ? 0 : 2;
                            row = isMarshZone ? 2 : 1; // Marsh or Autumn leaves
                            quadrant = true;
                        }
                    } else if (zoneBiome == BIOME_TOWN) {
                        if (hasBchBrickTiles || isTownEdgeGrass(x, y)) {
                            col = 0; row = 0; // Mown grass (explicit BCH brick uses tid 31)
                        } else if (bmpTerrainC != null) {
                            sheet = bmpTerrainC; col = 0; row = 1; // Terracotta brick fallback when no BCH brick data
                        } else {
                            col = 1; row = 0; // Cobblestone fallback
                        }
                        quadrant = true;
                    } else if (isRoute9 && bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 1; row = 2; // Rhyhorn boulder ridge
                        quadrant = true;
                    } else if (isRouteZone) {
                        sheet = bmpTerrainB; col = 0; row = 0; // Outdoor route dirt road
                        quadrant = true;
                    } else {
                        col = 0; row = 0; // Lush green grass
                        quadrant = true;
                    }
                    break;
                case 21:
                case 24:
                    if (zoneBiome == BIOME_TOWN || zoneBiome == BIOME_OUTDOOR) {
                        col = 0; row = 0; // Lush grass beneath benches and lamp posts
                        quadrant = true;
                    } else if (zoneBiome == BIOME_SNOW) {
                        sheet = bmpTerrainC != null ? bmpTerrainC : bmpTerrainA;
                        col = bmpTerrainC != null ? 0 : 1;
                        row = bmpTerrainC != null ? 2 : 3;
                        quadrant = true;
                    } else if (zoneBiome == BIOME_AUTUMN) {
                        sheet = bmpTerrainB; col = 2; row = 1;
                        quadrant = true;
                    } else {
                        col = 3; row = 3;
                        quadrant = true;
                    }
                    break;
                case 25:
                case 26:
                    // Draw neighboring indoor floor under counters (25) and chairs (26), then overlay sprite
                    drawTerrainTile(canvas, x, y, underFloorForIndoorProp(x, y), l, t, r, b);
                    if (bmpInteriorPropsA != null) {
                        float cw = r - l;
                        float ch = b - t;
                        if (tid == 25) {
                            if (bmpInteriorPropsB != null && (isWoodIndoor || isBoutiqueIndoor)) {
                                drawAtlasCellFit(canvas, bmpInteriorPropsB, 4, 3, 2, 0,
                                        (l + r) * 0.5f, b - ch * 0.04f, cw * 1.15f, ch * 1.18f, spritePaint);
                            } else {
                                drawAtlasCellFit(canvas, bmpInteriorPropsA, 4, 4, 3, 3,
                                        (l + r) * 0.5f, b - ch * 0.04f, cw * 1.15f, ch * 1.15f, spritePaint);
                            }
                        } else {
                            if (bmpInteriorPropsB != null && (isWoodIndoor || isBoutiqueIndoor)) {
                                drawAtlasCellFit(canvas, bmpInteriorPropsB, 4, 3, 1, 0,
                                        (l + r) * 0.5f, b - ch * 0.05f, cw * 1.05f, ch * 1.22f, spritePaint);
                            } else {
                                drawAtlasCellFit(canvas, bmpInteriorPropsA, 4, 4, 2, 3,
                                        (l + r) * 0.5f, b - ch * 0.05f, cw * 1.05f, ch * 1.22f, spritePaint);
                            }
                        }
                    } else {
                        float pad = (tid == 26) ? (r - l) * 0.22f : (r - l) * 0.10f;
                        fillPaint.setColor(tid == 25 ? (isWoodIndoor ? 0xff92400e : 0xff64748b) : 0xffb91c1c);
                        tmpRect.set(l + pad, t + pad, r - pad, b - pad);
                        canvas.drawRoundRect(tmpRect, (r - l) * 0.14f, (r - l) * 0.14f, fillPaint);
                        strokePaint.setColor(tid == 25 ? 0xffe2e8f0 : 0xff450a0a);
                        strokePaint.setStrokeWidth(Math.max(1f, (r - l) * 0.06f));
                        canvas.drawRoundRect(tmpRect, (r - l) * 0.14f, (r - l) * 0.14f, strokePaint);
                    }
                    return;
                case 27:
                    col = 0; row = 0; // Mown Lawn Grass (BCH)
                    quadrant = true;
                    break;
                case 28:
                    if (bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 1; row = 0; // Low Stone & Brick Wall (BCH)
                        if (isVerticalBarrier(x, y, 28)) rotDeg = 90f;
                    } else {
                        col = 2; row = 0; quadrant = true;
                    }
                    break;
                case 29:
                    if (bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 3; row = 0; // Ornamental Rose Hedge (BCH)
                        quadrant = true;
                    } else {
                        col = 2; row = 0; quadrant = true;
                    }
                    break;
                case 30:
                    if (bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 2; row = 0; // Teal Wrought-Iron Fence (BCH)
                        if (isVerticalBarrier(x, y, 30)) rotDeg = 90f;
                    } else {
                        col = 2; row = 0; quadrant = true;
                    }
                    break;
                case 31:
                    if (bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 0; row = 1; // Terracotta Brick Road (BCH)
                    } else {
                        col = 1; row = 0;
                    }
                    quadrant = true;
                    break;
                case 32:
                    sheet = bmpTerrainB; col = 0; row = 0; // Outdoor Dirt Path (BCH)
                    quadrant = true;
                    break;
                case 33: case 34: case 35: case 36:
                case 37: case 38: case 39: case 40:
                case 41: case 42: case 43: case 44:
                case 45: case 46: case 47: case 48:
                    if (bmpInteriorFloors != null) {
                        int idx = tid - 33;
                        sheet = bmpInteriorFloors;
                        col = idx % 4;
                        row = idx / 4;
                        quadrant = !(tid == 34 || tid == 44 || tid == 45 || tid == 46);
                    } else {
                        col = 3; row = 3; quadrant = true;
                    }
                    break;
                case 19:
                    col = 0; row = 0; // Building lawn grass
                    quadrant = true;
                    break;
                case 20:
                    if (zoneBiome == BIOME_TOWN && bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 0; row = 1; // Terracotta elevated town path
                        quadrant = true;
                    } else if (zoneBiome == BIOME_TOWN) {
                        col = 1; row = 0;
                        quadrant = true;
                    } else {
                        sheet = bmpTerrainB; col = 1; row = 0; // Wooden bridge
                    }
                    break;
                case 23:
                    if (bmpInteriorFloors != null) {
                        sheet = bmpInteriorFloors; col = 0; row = 2; // Seamless warm-gray plaza limestone pavers
                        quadrant = true;
                    } else {
                        col = 1; row = 0; // Cobblestone fallback
                        quadrant = true;
                    }
                    break;
                case 2:
                    if (zoneBiome == BIOME_INDOOR || zoneBiome == BIOME_LAB) {
                        int sTid = y + 1 < mapH ? (tiles[(y + 1) * mapW + x] & 0xFF) : 0;
                        boolean northWall = sTid == 1 || sTid == 25 || sTid == 26 || (sTid >= 33 && sTid <= 48 && sTid != 45);
                        if (bmpInteriorFloors != null && northWall) {
                            sheet = bmpInteriorFloors; col = 0; row = 3; // Interior Wainscoting Wall Top
                        } else {
                            sheet = bmpTerrainB; col = 3; row = 2; // Indoor dark boundary wall
                        }
                    } else if (zoneBiome == BIOME_CAVE) {
                        sheet = bmpTerrainB; col = 2; row = 0; // Cliff rock
                        quadrant = true;
                    } else if (zoneBiome == BIOME_SNOW) {
                        if (bmpTerrainC != null && y + 1 < mapH && isTownWalkableTile(tiles[(y + 1) * mapW + x] & 0xFF)) {
                            sheet = bmpTerrainC; col = 2; row = 2; // North-facing cliff above path
                        } else {
                            sheet = bmpTerrainB; col = 2; row = 0; // Cliff rock
                            quadrant = true;
                        }
                    } else if (zoneBiome == BIOME_AUTUMN) {
                        sheet = bmpTerrainB; col = 3; row = 1; // Autumn trees
                        quadrant = true;
                    } else {
                        col = 2; row = 0; // Dense lush trees
                        quadrant = true;
                    }
                    break;
                case 3:
                    col = 3; row = 0; // Tall grass
                    quadrant = true;
                    break;
                case 4:
                    if (isMarshZone && bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 3; row = 1; // Rainwater puddle
                    } else if (isMarshZone) {
                        sheet = bmpTerrainB; col = 0; row = 2; // Marsh / puddle
                        quadrant = true;
                    } else {
                        col = 0; row = 1; // Deep / very tall grass
                        quadrant = true;
                    }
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
                    } else if (bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 0; row = 2; // Deep snowdrift
                        quadrant = true;
                    } else {
                        col = 1; row = 3; // Snow
                        quadrant = true;
                    }
                    break;
                case 17:
                    if (zoneBiome == BIOME_CAVE) {
                        sheet = bmpTerrainB; col = 3; row = 3; // Cave stairs
                    } else {
                        col = 2; row = 3; // Stone stairs (N-S)
                    }
                    break;
                case 22:
                    if (zoneBiome == BIOME_CAVE) {
                        sheet = bmpTerrainB; col = 3; row = 3;
                    } else {
                        col = 2; row = 3; // Stone stairs (E-W)
                    }
                    rotDeg = 90f;
                    break;
                case 18:
                    if (zoneBiome == BIOME_LAB && bmpTerrainC != null) {
                        sheet = bmpTerrainC; col = 3; row = 3; // Sci-Fi warp pad
                    } else {
                        sheet = bmpTerrainB; col = 0; row = 3; // Red carpet / special terminal
                    }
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
            } else if (rotDeg != 0f) {
                canvas.save();
                canvas.rotate(rotDeg, (l + r) * 0.5f, (t + b) * 0.5f);
                drawAtlasCell(canvas, sheet, 4, 4, col, row, l, t, r, b, 2, tilePaint);
                canvas.restore();
            } else if (quadrant) {
                drawAtlasQuadrant(canvas, sheet, 4, 4, col, row, wx, wy, l, t, r, b, tilePaint);
            } else {
                drawAtlasCell(canvas, sheet, 4, 4, col, row, l, t, r, b, 2, tilePaint);
            }
            if (isRouteZone && !isRoute9 && (tid == 1 || tid == 32) && zoneBiome == BIOME_OUTDOOR && !isWaterBridgeTile(x, y)) {
                drawRouteDirtEdges(canvas, x, y, l, t, r, b);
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

    private static boolean isAStarWalkable(int tid) {
        return tid != 0 && tid != 2 && tid != 19 && tid != 24 && tid != 25
                && tid != 28 && tid != 29 && tid != 30 && tid != 45;
    }

    private static boolean isDecorativePropKind(String kind) {
        return "BgBldg".equals(kind)
                || "Fountain".equals(kind)
                || "CafeTable".equals(kind)
                || "Bench".equals(kind)
                || "GymStatue".equals(kind)
                || "Billboard".equals(kind)
                || "Sign".equals(kind)
                || kind.startsWith("Furn:");
    }

    private static void heapPush(long[] heap, int[] sizeRef, long val) {
        int i = sizeRef[0]++;
        heap[i] = val;
        while (i > 0) {
            int p = (i - 1) >>> 1;
            if (heap[p] <= val) break;
            heap[i] = heap[p];
            heap[p] = val;
            i = p;
        }
    }

    private static long heapPop(long[] heap, int[] sizeRef) {
        long top = heap[0];
        int lastIdx = --sizeRef[0];
        if (lastIdx > 0) {
            long last = heap[lastIdx];
            int i = 0;
            int half = lastIdx >>> 1;
            while (i < half) {
                int c = (i << 1) + 1;
                int r = c + 1;
                if (r < lastIdx && heap[r] < heap[c]) {
                    c = r;
                }
                if (last <= heap[c]) break;
                heap[i] = heap[c];
                i = c;
            }
            heap[i] = last;
        }
        return top;
    }

    private void ensureRoutePathComputed() {
        if (!hasWaypoint || !hasPlayer || mapW <= 0 || mapH <= 0 || tiles.length < mapW * mapH
                || !playerInExtractedBounds()) {
            routeNodeCount = 0;
            routeSteps = 0;
            routeDirectFallback = true;
            return;
        }
        int sx = Math.max(0, Math.min(mapW - 1, Math.round(playerX) - originX));
        int sy = Math.max(0, Math.min(mapH - 1, Math.round(playerY) - originY));
        int gx = Math.max(0, Math.min(mapW - 1, Math.round(wpX) - originX));
        int gy = Math.max(0, Math.min(mapH - 1, Math.round(wpY) - originY));
        if (!pathDirty
                && sx == lastPathStartX
                && sy == lastPathStartY
                && gx == lastPathGoalX
                && gy == lastPathGoalY) {
            return;
        }
        pathDirty = false;
        lastPathStartX = sx;
        lastPathStartY = sy;
        lastPathGoalX = gx;
        lastPathGoalY = gy;

        // If player is mid-step on a doorway/edge tile, snap start to nearest walkable neighbor.
        if (!isAStarWalkable(tileAtGrid(sx, sy))) {
            int[][] snapDirs = {{0, 1}, {0, -1}, {-1, 0}, {1, 0}};
            for (int[] d : snapDirs) {
                int nx = sx + d[0];
                int ny = sy + d[1];
                if (nx >= 0 && nx < mapW && ny >= 0 && ny < mapH && isAStarWalkable(tileAtGrid(nx, ny))) {
                    sx = nx;
                    sy = ny;
                    break;
                }
            }
        }

        int n = mapW * mapH;
        int startIdx = sy * mapW + sx;
        int goalIdx = gy * mapW + gx;
        if (startIdx == goalIdx) {
            if (routeTileX.length < 1) {
                routeTileX = new float[2];
                routeTileY = new float[2];
            }
            routeTileX[0] = wpX;
            routeTileY[0] = wpY;
            routeNodeCount = 1;
            routeSteps = 0;
            routeDirectFallback = false;
            return;
        }

        boolean[] hmBlocked = new boolean[n];
        for (Poi p : pois) {
            if ("CutTree".equals(p.kind) || "StrengthBoulder".equals(p.kind) || "RockSmash".equals(p.kind)) {
                int ox = Math.round(p.x) - originX;
                int oy = Math.round(p.y) - originY;
                if (ox >= 0 && ox < mapW && oy >= 0 && oy < mapH && (ox != gx || oy != gy)) {
                    hmBlocked[oy * mapW + ox] = true;
                }
            }
        }

        int[] gScore = new int[n];
        int[] parent = new int[n];
        Arrays.fill(gScore, Integer.MAX_VALUE);
        Arrays.fill(parent, -1);

        long[] heap = new long[Math.max(64, Math.min(n * 4, 131072))];
        int[] heapSize = {0};
        gScore[startIdx] = 0;
        int h0 = (Math.abs(sx - gx) + Math.abs(sy - gy)) * 10;
        heapPush(heap, heapSize, (((long) h0) << 32) | (startIdx & 0xFFFFFFFFL));

        final int[] dxs = {0, 0, -1, 1};
        final int[] dys = {-1, 1, 0, 0};
        boolean reached = false;

        while (heapSize[0] > 0) {
            long top = heapPop(heap, heapSize);
            int cur = (int) top;
            if (cur == goalIdx) {
                reached = true;
                break;
            }
            int curF = (int) (top >>> 32);
            int curG = gScore[cur];
            if (curG == Integer.MAX_VALUE) continue;
            int cx = cur % mapW;
            int cy = cur / mapW;
            if (curF > curG + (Math.abs(cx - gx) + Math.abs(cy - gy)) * 10) {
                continue;
            }
            int ct = tiles[cur] & 0xFF;

            for (int dir = 0; dir < 4; dir++) {
                int dx = dxs[dir];
                int dy = dys[dir];
                // Leaving a one-way jumpable ledge tile must continue in its jump direction.
                if (ct == 10 && !(dx == 0 && dy == 1)) continue;
                if (ct == 11 && !(dx == 0 && dy == -1)) continue;
                if (ct == 12 && !(dx == -1 && dy == 0)) continue;
                if (ct == 13 && !(dx == 1 && dy == 0)) continue;

                int nx = cx + dx;
                int ny = cy + dy;
                if (nx < 0 || nx >= mapW || ny < 0 || ny >= mapH) continue;
                int nextIdx = ny * mapW + nx;
                int nt = tiles[nextIdx] & 0xFF;

                // One-way jumpable ledge entry constraints (`10`=S, `11`=N, `12`=W, `13`=E).
                if (nt == 10 && !(dx == 0 && dy == 1)) continue;
                if (nt == 11 && !(dx == 0 && dy == -1)) continue;
                if (nt == 12 && !(dx == -1 && dy == 0)) continue;
                if (nt == 13 && !(dx == 1 && dy == 0)) continue;

                if (nextIdx != goalIdx) {
                    if (!isAStarWalkable(nt) || hmBlocked[nextIdx]) continue;
                }

                int stepCost = (nt == 8 || nt == 9) ? 55
                        : (nt >= 10 && nt <= 13) ? 18
                        : (nt >= 3 && nt <= 7) ? 14
                        : 10;
                int tentativeG = curG + stepCost;
                if (tentativeG < gScore[nextIdx] && heapSize[0] + 1 < heap.length) {
                    gScore[nextIdx] = tentativeG;
                    parent[nextIdx] = cur;
                    int f = tentativeG + (Math.abs(nx - gx) + Math.abs(ny - gy)) * 10;
                    heapPush(heap, heapSize, (((long) f) << 32) | (nextIdx & 0xFFFFFFFFL));
                }
            }
        }

        if (!reached) {
            routeNodeCount = 0;
            routeSteps = Math.abs(gx - sx) + Math.abs(gy - sy);
            routeDirectFallback = true;
            return;
        }

        int count = 0;
        for (int at = goalIdx; at != -1 && count <= n; at = parent[at]) {
            count++;
            if (at == startIdx) break;
        }
        if (routeTileX.length < count) {
            routeTileX = new float[count];
            routeTileY = new float[count];
        }
        int write = count - 1;
        for (int at = goalIdx; at != -1 && write >= 0; at = parent[at]) {
            int tx = originX + (at % mapW);
            int ty = originY + (at / mapW);
            routeTileX[write] = tx;
            routeTileY[write] = ty;
            write--;
            if (at == startIdx) break;
        }
        // Anchor final node to exact fractional doorway / POI coordinate.
        if (count > 0) {
            routeTileX[count - 1] = wpX;
            routeTileY[count - 1] = wpY;
        }
        routeNodeCount = count;
        routeSteps = Math.max(1, count - 1);
        routeDirectFallback = false;
    }

    private static String shortFacilityTag(String exitKind, String fullLabel) {
        if ("Center".equals(exitKind)) return "Center";
        if ("Mart".equals(exitKind)) return "Mart";
        if (exitKind.startsWith("Gym")) return "Gym";
        if ("Store:Cafe".equals(exitKind)) return "Café";
        if ("Store:Hotel".equals(exitKind)) return "Hotel";
        if ("Store:Station".equals(exitKind)) return "Station";
        if ("Store:CoiffureClips".equals(exitKind)) return "Salon";
        if ("Store:PRVideo".equals(exitKind)) return "PR Studio";
        if ("Store:JuiceShoppe".equals(exitKind)) return "Juice";
        if ("Store:BattleInstitute".equals(exitKind)) return "Institute";
        if ("Store:FriendSafari".equals(exitKind)) return "Safari";
        if ("Unique:TrainersSchool".equals(exitKind)) return "School";
        if (fullLabel == null || fullLabel.isEmpty()) return "";
        String lower = fullLabel.toLowerCase(Locale.ROOT);
        if (lower.contains("boutique")) return "Boutique";
        if (lower.contains("pokémon center") || lower.contains("pokemon center")) return "Center";
        if (lower.contains("school")) return "School";
        if (lower.contains("lab")) return "Lab";
        if ("Door".equals(exitKind)) return "";
        int dot = fullLabel.lastIndexOf('·');
        String trimmed = dot >= 0 && dot + 1 < fullLabel.length()
                ? fullLabel.substring(dot + 1).trim()
                : fullLabel.trim();
        return trimmed.length() > 16 ? trimmed.substring(0, 15) + "…" : trimmed;
    }

    private void drawOrthoFacilityPin(Canvas canvas, String exitKind, String fullLabel, int badgeColor,
            float px, float py) {
        boolean majorFacility = !"Door".equals(exitKind);
        float rPin = Math.max(dp(miniMode ? (majorFacility ? 6.2f : 4.6f) : (majorFacility ? 8.2f : 6.0f)),
                zoom * (majorFacility ? 0.36f : 0.27f));

        // Dark contrast halo
        fillPaint.setColor(0xdc081224);
        canvas.drawCircle(px, py, rPin + dp(1.8f), fillPaint);

        // Colored badge body + crisp white rim
        fillPaint.setColor(badgeColor);
        canvas.drawCircle(px, py, rPin, fillPaint);
        strokePaint.setStyle(Paint.Style.STROKE);
        strokePaint.setColor(0xf2ffffff);
        strokePaint.setStrokeWidth(dp(1.25f));
        canvas.drawCircle(px, py, rPin, strokePaint);

        // Crisp inner white emblem
        fillPaint.setColor(0xffffffff);
        if ("Center".equals(exitKind)) {
            float arm = rPin * 0.54f;
            float th = Math.max(dp(1.2f), rPin * 0.22f);
            canvas.drawRect(px - arm, py - th, px + arm, py + th, fillPaint);
            canvas.drawRect(px - th, py - arm, px + th, py + arm, fillPaint);
        } else if (exitKind.startsWith("Gym") || exitKind.startsWith("Landmark:")) {
            float d = rPin * 0.56f;
            tmpPath.reset();
            tmpPath.moveTo(px, py - d);
            tmpPath.lineTo(px + d, py);
            tmpPath.lineTo(px, py + d);
            tmpPath.lineTo(px - d, py);
            tmpPath.close();
            canvas.drawPath(tmpPath, fillPaint);
        } else if ("Cave".equals(exitKind)) {
            fillPaint.setColor(0xff0b1324);
            tmpRect.set(px - rPin * 0.46f, py - rPin * 0.44f, px + rPin * 0.46f, py + rPin * 0.52f);
            canvas.drawRoundRect(tmpRect, rPin * 0.46f, rPin * 0.46f, fillPaint);
        } else {
            strokePaint.setColor(0xffffffff);
            strokePaint.setStrokeWidth(Math.max(dp(1.3f), rPin * 0.22f));
            tmpPath.reset();
            tmpPath.moveTo(px - rPin * 0.42f, py + rPin * 0.18f);
            tmpPath.lineTo(px, py - rPin * 0.28f);
            tmpPath.lineTo(px + rPin * 0.42f, py + rPin * 0.18f);
            canvas.drawPath(tmpPath, strokePaint);
        }

        // Compact floating dark-glass facility tag on zoomed Companion Map
        if (!miniMode && majorFacility && zoom >= dp(17)) {
            String tag = shortFacilityTag(exitKind, fullLabel);
            if (!tag.isEmpty()) {
                textPaint.setTextSize(dp(8.8f));
                float tw = textPaint.measureText(tag);
                float padX = dp(4.5f);
                float pillH = dp(13.5f);
                float bot = py - rPin - dp(3.0f);
                tmpRect.set(px - tw * 0.5f - padX, bot - pillH, px + tw * 0.5f + padX, bot);
                fillPaint.setColor(0xd80b1324);
                canvas.drawRoundRect(tmpRect, dp(4), dp(4), fillPaint);
                strokePaint.setColor(badgeColor);
                strokePaint.setStrokeWidth(dp(1.0f));
                canvas.drawRoundRect(tmpRect, dp(4), dp(4), strokePaint);
                textPaint.setColor(0xfff8fafc);
                canvas.drawText(tag, px - tw * 0.5f, bot - dp(3.4f), textPaint);
            }
        }
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        canvas.drawColor(0xff0b1324);
        if (mapW <= 0 || mapH <= 0 || tiles.length < mapW * mapH) {
            fillPaint.setColor(0xff94a3b8);
            textPaint.setColor(0xff94a3b8);
            textPaint.setTextSize(dp(10));
            canvas.drawText(miniMode ? "Loading Kalos map..." : "Enter overworld zone to render Kalos map.",
                    dp(10), getHeight() * 0.5f, textPaint);
            return;
        }
        ensureAtlases();
        syncSharedWaypoint();

        boolean needNextFrame = false;
        long nowNs = System.nanoTime();
        double dt = lastAnimNs > 0L ? (nowNs - lastAnimNs) * 1e-9 : (1.0 / 60.0);
        if (dt < 0.001) dt = 0.001;
        if (dt > 0.05) dt = 0.05;
        lastAnimNs = nowNs;

        if (hasPlayer) {
            float targetRotDeg = 180f - (playerRot / 65536f) * 360f;
            if (!hasRenderPose || !miniMode) {
                renderX = playerX;
                renderY = playerY;
                renderRotDeg = targetRotDeg;
                hasRenderPose = true;
            } else {
                float dx = playerX - renderX;
                float dy = playerY - renderY;
                if (Math.abs(dx) > 0.0015f || Math.abs(dy) > 0.0015f) {
                    float posAlpha = 1f - (float) Math.exp(-dt * 24.0);
                    renderX += dx * posAlpha;
                    renderY += dy * posAlpha;
                    needNextFrame = true;
                } else {
                    renderX = playerX;
                    renderY = playerY;
                }

                float diff = (targetRotDeg - renderRotDeg) % 360f;
                if (diff > 180f) diff -= 360f;
                else if (diff < -180f) diff += 360f;
                if (Math.abs(diff) > 0.25f) {
                    float rotAlpha = 1f - (float) Math.exp(-dt * 18.0);
                    renderRotDeg += diff * rotAlpha;
                    needNextFrame = true;
                } else {
                    renderRotDeg = targetRotDeg;
                }
            }
        }
        float npcPosAlpha = 1f - (float) Math.exp(-dt * 20.0);
        float npcRotAlpha = 1f - (float) Math.exp(-dt * 18.0);
        for (Poi poi : pois) {
            if (!poi.hasLivePose) continue;
            float dx = poi.liveX - poi.drawX;
            float dy = poi.liveY - poi.drawY;
            if (Math.abs(dx) > 0.0015f || Math.abs(dy) > 0.0015f) {
                poi.drawX += dx * npcPosAlpha;
                poi.drawY += dy * npcPosAlpha;
                needNextFrame = true;
            } else {
                poi.drawX = poi.liveX;
                poi.drawY = poi.liveY;
            }
            float diff = (poi.liveRotDeg - poi.drawRotDeg) % 360f;
            if (diff > 180f) diff -= 360f;
            else if (diff < -180f) diff += 360f;
            if (Math.abs(diff) > 0.25f) {
                poi.drawRotDeg += diff * npcRotAlpha;
                needNextFrame = true;
            } else {
                poi.drawRotDeg = poi.liveRotDeg;
            }
        }
        for (TrainerCone tc : trainers) {
            if (!tc.hasLivePose) continue;
            float dx = tc.liveX - tc.drawX;
            float dy = tc.liveY - tc.drawY;
            if (Math.abs(dx) > 0.0015f || Math.abs(dy) > 0.0015f) {
                tc.drawX += dx * npcPosAlpha;
                tc.drawY += dy * npcPosAlpha;
                needNextFrame = true;
            } else {
                tc.drawX = tc.liveX;
                tc.drawY = tc.liveY;
            }
            float diff = (tc.liveRotDeg - tc.drawRotDeg) % 360f;
            if (diff > 180f) diff -= 360f;
            else if (diff < -180f) diff += 360f;
            if (Math.abs(diff) > 0.25f) {
                tc.drawRotDeg += diff * npcRotAlpha;
                needNextFrame = true;
            } else {
                tc.drawRotDeg = tc.liveRotDeg;
            }
        }
        for (int i = 0; i < liveWilds.size(); i++) {
            WildMarker wm = liveWilds.get(i);
            float dx = wm.liveX - wm.drawX;
            float dy = wm.liveY - wm.drawY;
            if (Math.abs(dx) > 0.0015f || Math.abs(dy) > 0.0015f) {
                wm.drawX += dx * npcPosAlpha;
                wm.drawY += dy * npcPosAlpha;
                needNextFrame = true;
            } else {
                wm.drawX = wm.liveX;
                wm.drawY = wm.liveY;
            }
        }
        float drawX = hasPlayer ? renderX : playerX;
        float drawY = hasPlayer ? renderY : playerY;

        boolean orthoMode = orthoMapBitmap != null && !orthoMapBitmap.isRecycled();
        boolean inBounds = playerInExtractedBounds();
        float focusX = inBounds ? (drawX - originX + 0.5f) : (mapW * 0.5f);
        float focusY = inBounds ? (drawY - originY + 0.5f) : (mapH * 0.5f);
        float pxPan = miniMode ? 0f : panX;
        float pyPan = miniMode ? 0f : panY;
        float baseLeft = getWidth() * 0.5f - focusX * zoom + pxPan;
        float baseTop = getHeight() * 0.5f - focusY * zoom + pyPan;

        int x0 = Math.max(0, (int) Math.floor(-baseLeft / zoom) - 1);
        int y0 = Math.max(0, (int) Math.floor(-baseTop / zoom) - 1);
        int x1 = Math.min(mapW - 1, (int) Math.ceil((getWidth() - baseLeft) / zoom) + 1);
        int y1 = Math.min(mapH - 1, (int) Math.ceil((getHeight() - baseTop) / zoom) + 1);

        // Pass 1: True-3D Orthographic ROM Map Bitmap (or 2D pixel-art tile fallback for synthetic tests)
        if (orthoMode) {
            tmpSrc.set(0, 0, orthoMapBitmap.getWidth(), orthoMapBitmap.getHeight());
            tmpRect.set(baseLeft, baseTop, baseLeft + mapW * zoom, baseTop + mapH * zoom);
            canvas.drawBitmap(orthoMapBitmap, tmpSrc, tmpRect, orthoPaint);
        } else {
            for (int y = y0; y <= y1; y++) {
                for (int x = x0; x <= x1; x++) {
                    int tid = tiles[y * mapW + x] & 0xFF;
                    float l = baseLeft + x * zoom;
                    float t = baseTop + y * zoom;
                    float r = l + zoom + 0.6f;
                    float b = t + zoom + 0.6f;
                    drawTerrainTile(canvas, x, y, tid, l, t, r, b);

                    int sTid = y + 1 < mapH ? (tiles[(y + 1) * mapW + x] & 0xFF) : 0;
                    if (tid == 2 && sTid != 2 && sTid != 28 && sTid != 30) {
                        fillPaint.setColor(0x48000000);
                        canvas.drawRect(l, b - 0.5f, r, b + Math.max(2f, zoom * 0.16f), fillPaint);
                    } else if (tid == 8 && y > 0 && (tiles[(y - 1) * mapW + x] & 0xFF) != 8) {
                        fillPaint.setColor(0x66bae6fd);
                        canvas.drawRect(l, t, r, t + Math.max(1.5f, zoom * 0.12f), fillPaint);
                    }
                }
            }
        }

        // Pass 2: Trainer sight cones
        if (showTrainers) {
            fillPaint.setColor(0x44ef4444);
            for (TrainerCone tc : trainers) {
                if (!tc.liveVisible || tc.defeated) continue;
                float sx = baseLeft + (tc.drawX - originX + 0.5f) * zoom;
                float sy = baseTop + (tc.drawY - originY + 0.5f) * zoom;
                float len = Math.max(1, tc.sight) * zoom;
                double radAng = Math.toRadians(tc.drawRotDeg);
                float dx = (float) Math.sin(radAng);
                float dy = (float) -Math.cos(radAng);
                tmpPath.reset();
                tmpPath.moveTo(sx, sy);
                tmpPath.lineTo(sx + dx * len - dy * zoom * 0.45f, sy + dy * len + dx * zoom * 0.45f);
                tmpPath.lineTo(sx + dx * len + dy * zoom * 0.45f, sy + dy * len - dx * zoom * 0.45f);
                tmpPath.close();
                canvas.drawPath(tmpPath, fillPaint);
            }
        }

        // Pass 2.5: 2D fallback terrain-anchored benches (21) & lamp posts (24) — skipped in True-3D orthoMode
        if (!orthoMode) {
            int px0 = Math.max(0, x0 - 4);
            int py0 = Math.max(0, y0 - 4);
            for (int y = py0; y <= y1; y++) {
                for (int x = px0; x <= x1; x++) {
                    int tid = tiles[y * mapW + x] & 0xFF;
                    if (tid == 24) {
                        float cx = baseLeft + (x + 0.5f) * zoom;
                        float cy = baseTop + (y + 0.5f) * zoom;
                        if (bmpProps != null) {
                            float lw = zoom * 1.10f;
                            float lh = zoom * 1.85f;
                            float bot = cy + zoom * 0.25f;
                            drawAtlasCellTight(canvas, bmpProps, 4, 3, 0, 0,
                                    cx, bot, lw, lh, true, spritePaint);
                        } else {
                            fillPaint.setColor(0xfffacc15);
                            canvas.drawCircle(cx, cy, Math.max(dp(2.5f), zoom * 0.28f), fillPaint);
                        }
                    } else if (tid == 21) {
                        boolean prevX = x > 0 && (tiles[y * mapW + x - 1] & 0xFF) == 21;
                        boolean prevY = y > 0 && (tiles[(y - 1) * mapW + x] & 0xFF) == 21;
                        if (prevX || prevY) continue;
                        int lenX = 1;
                        while (x + lenX < mapW && (tiles[y * mapW + x + lenX] & 0xFF) == 21) lenX++;
                        int lenY = 1;
                        while (y + lenY < mapH && (tiles[(y + lenY) * mapW + x] & 0xFF) == 21) lenY++;
                        boolean vertical = lenY > lenX;
                        float bCx = baseLeft + (x + lenX * 0.5f) * zoom;
                        float bCy = baseTop + (y + lenY * 0.5f) * zoom;
                        float spanLen = Math.max(1.3f, (vertical ? lenY : lenX)) * zoom;
                        float thick = zoom * 1.15f;
                        if (bmpProps != null) {
                            if (vertical) {
                                canvas.save();
                                canvas.rotate(90f, bCx, bCy);
                                drawAtlasCell(canvas, bmpProps, 4, 3, 3, 0,
                                        bCx - spanLen * 0.5f, bCy - thick * 0.5f,
                                        bCx + spanLen * 0.5f, bCy + thick * 0.5f, 0, spritePaint);
                                canvas.restore();
                            } else {
                                drawAtlasCell(canvas, bmpProps, 4, 3, 3, 0,
                                        bCx - spanLen * 0.5f, bCy - thick * 0.5f,
                                        bCx + spanLen * 0.5f, bCy + thick * 0.5f, 0, spritePaint);
                            }
                        } else {
                            fillPaint.setColor(0xff92400e);
                            float hw = (vertical ? thick : spanLen) * 0.45f;
                            float hh = (vertical ? spanLen : thick) * 0.45f;
                            tmpRect.set(bCx - hw, bCy - hh, bCx + hw, bCy + hh);
                            canvas.drawRoundRect(tmpRect, dp(2), dp(2), fillPaint);
                        }
                    }
                }
            }
        }

        // Pass 3: Interactive Gameplay Markers (HM obstacles, Exits/Facilities, Trainers, Items & NPCs)
        float rad = Math.max(dp(3), zoom * 0.34f);
        float pinSize = Math.max(dp(miniMode ? 15 : 20), zoom * 1.05f);
        float itemSize = Math.max(dp(miniMode ? 13 : 16), zoom * 0.85f);
        float exitSize = Math.max(dp(miniMode ? 14 : 18), zoom * 0.92f);
        boolean indoorMap = zoneBiome == BIOME_INDOOR || zoneBiome == BIOME_LAB;

        for (Poi poi : pois) {
            boolean isExit = poi.kind.startsWith("Exit:");
            boolean isTr = "Trainer".equals(poi.kind);
            boolean isItem = "Item".equals(poi.kind) || "Hidden".equals(poi.kind);
            boolean isHm = "CutTree".equals(poi.kind)
                    || "StrengthBoulder".equals(poi.kind)
                    || "RockSmash".equals(poi.kind);
            boolean isDecorProp = isDecorativePropKind(poi.kind);
            if (orthoMode && isDecorProp) {
                // Real 3D buildings, fountains, furniture, tables & benches are already in orthoMapBitmap!
                continue;
            }
            boolean isProp = isHm || isDecorProp;
            boolean isNpc = !isExit && !isTr && !isItem && !isProp;
            if ((isExit && !showExits) || (isTr && !showTrainers) || (isItem && !showItems)
                    || (isNpc && !showNpcs)) {
                continue;
            }
            if ((isTr || isNpc) && !poi.liveVisible) {
                continue;
            }
            float px = baseLeft + (poi.currentX(orthoMode) - originX + 0.5f) * zoom;
            float py = baseTop + (poi.currentY(orthoMode) - originY + 0.5f) * zoom;

            if (isHm) {
                float hmRad = Math.max(dp(miniMode ? 7.5f : 9.5f), zoom * 0.52f);
                fillPaint.setColor(0xc8081224);
                canvas.drawCircle(px, py, hmRad, fillPaint);
                strokePaint.setStyle(Paint.Style.STROKE);
                strokePaint.setColor(poi.color);
                strokePaint.setStrokeWidth(dp(1.3f));
                canvas.drawCircle(px, py, hmRad, strokePaint);
                if (bmpIcons != null) {
                    int iconCol = "CutTree".equals(poi.kind) ? 0
                            : "StrengthBoulder".equals(poi.kind) ? 1 : 2;
                    float sz = Math.max(dp(miniMode ? 14 : 18), zoom * ("CutTree".equals(poi.kind) ? 1.18f : 1.12f));
                    drawAtlasCellTight(canvas, bmpIcons, 4, 3, iconCol, 0,
                            px, py + sz * 0.44f, sz, sz, true, spritePaint);
                }
                continue;
            }

            if (isDecorProp) {
                if (poi.kind.startsWith("Furn:")) {
                    drawIndoorFixture(canvas, poi.kind, px, py, zoom, poi.rot, poi.footW, poi.footH);
                    continue;
                }
                if ("GymStatue".equals(poi.kind)) {
                    if (bmpInteriorPropsB != null) {
                        drawAtlasCellTight(canvas, bmpInteriorPropsB, 4, 3, 2, 2,
                                px, py + zoom * 0.28f, zoom * 1.15f, zoom * 1.95f, true, spritePaint);
                    } else if (bmpProps != null) {
                        drawAtlasCellTight(canvas, bmpProps, 4, 3, 3, 1,
                                px, py + zoom * 0.28f, zoom * 1.15f, zoom * 1.65f, true, spritePaint);
                    }
                    continue;
                }
                if ("CafeTable".equals(poi.kind)) {
                    if (bmpProps != null) {
                        float cw = poi.footW > 0.5f ? zoom * Math.max(1.8f, poi.footW) : zoom * 2.8f;
                        float ch = poi.footH > 0.5f ? zoom * Math.max(1.3f, poi.footH) : zoom * 1.65f;
                        drawAtlasCellTight(canvas, bmpProps, 4, 3, 0, 1,
                                px, py + ch * 0.28f, cw, ch, false, spritePaint);
                    }
                    continue;
                }
                if ("Bench".equals(poi.kind)) {
                    if (bmpProps != null) {
                        float bw = poi.footW > 0.5f ? zoom * Math.max(1.2f, poi.footW) : zoom * 1.8f;
                        float bh = poi.footH > 0.5f ? zoom * Math.max(0.95f, poi.footH) : zoom * 1.15f;
                        if (poi.rot == 270) {
                            canvas.save();
                            canvas.scale(-1f, 1f, px, py);
                            drawAtlasCellTight(canvas, bmpProps, 4, 3, 3, 0,
                                    px, py + zoom * 0.35f, bw, bh, true, spritePaint);
                            canvas.restore();
                        } else {
                            drawAtlasCellTight(canvas, bmpProps, 4, 3, 3, 0,
                                    px, py + zoom * 0.35f, bw, bh, true, spritePaint);
                        }
                    }
                    continue;
                }
                if ("BgBldg".equals(poi.kind)) {
                    if (bmpBgBuildings != null) {
                        int bCol = poi.model % 3;
                        int bRow = Math.min(2, poi.model / 3);
                        float bx = px + (poi.span - 1) * 0.5f * zoom;
                        float bW = zoom * (Math.max(4.5f, poi.span) + 0.35f);
                        float bH = zoom * Math.max(4.6f, Math.min(5.6f, poi.span * 0.80f));
                        float bot = py + zoom * 0.85f;
                        drawAtlasCellTight(canvas, bmpBgBuildings, 3, 3, bCol, bRow,
                                bx, bot, bW, bH, false, spritePaint);
                    }
                    continue;
                }
                if (bmpProps != null) {
                    if ("Fountain".equals(poi.kind)) {
                        float baseSpan = Math.max(poi.span, Math.max(poi.footW, poi.footH));
                        if (bmpTerrainC != null) {
                            float medSize = zoom * Math.max(8.8f, baseSpan * 1.85f);
                            float medRad = medSize * 0.485f;
                            canvas.save();
                            tmpClipPath.reset();
                            tmpClipPath.addCircle(px, py, medRad, Path.Direction.CW);
                            canvas.clipPath(tmpClipPath);
                            drawAtlasCell(canvas, bmpTerrainC, 4, 4, 1, 1,
                                    px - medSize * 0.5f, py - medSize * 0.5f,
                                    px + medSize * 0.5f, py + medSize * 0.5f, 0, tilePaint);
                            canvas.restore();
                            strokePaint.setStyle(Paint.Style.STROKE);
                            strokePaint.setColor(0x80a89f91);
                            strokePaint.setStrokeWidth(Math.max(1f, zoom * 0.08f));
                            canvas.drawCircle(px, py, medRad, strokePaint);
                        }
                        float fSize = zoom * Math.max(4.6f, baseSpan * 0.98f);
                        float bot = py + fSize * 0.50f;
                        drawAtlasCellTight(canvas, bmpProps, 4, 3, 1, 0,
                                px, bot, fSize, fSize, true, spritePaint);
                    } else if ("Billboard".equals(poi.kind)) {
                        boolean hasBch = poi.footW > 0.5f;
                        float bx = hasBch ? px : px + (poi.span - 1) * 0.5f * zoom;
                        float bw = zoom * Math.max(1.75f, (hasBch ? poi.footW : poi.span) * 0.96f);
                        float bh = hasBch && poi.footH > 0.5f ? zoom * Math.max(1.5f, poi.footH) : zoom * 1.85f;
                        float bot = py + zoom * 0.25f;
                        drawAtlasCellTight(canvas, bmpProps, 4, 3, 2, 0,
                                bx, bot, bw, bh, true, spritePaint);
                    } else {
                        float sw = poi.footW > 0.5f ? zoom * Math.max(0.95f, poi.footW) : zoom * 1.05f;
                        float sh = poi.footH > 0.5f ? zoom * Math.max(1.05f, poi.footH) : zoom * 1.25f;
                        float bot = py + zoom * 0.25f;
                        drawAtlasCellTight(canvas, bmpProps, 4, 3, 1, 1,
                                px, bot, sw, sh, true, spritePaint);
                    }
                }
                continue;
            }

            if (isExit && orthoMode) {
                String exitKind = poi.kind.substring(5);
                if ("Route".equals(exitKind) && bmpIcons != null) {
                    float deg = routeChevronDegrees(poi.doorX, poi.doorY);
                    canvas.save();
                    canvas.rotate(deg, px, py);
                    drawAtlasCell(canvas, bmpIcons, 4, 3, 0, 2,
                            px - exitSize * 0.5f, py - exitSize * 0.5f,
                            px + exitSize * 0.5f, py + exitSize * 0.5f, 0, spritePaint);
                    canvas.restore();
                } else if (indoorMap && !"Cave".equals(exitKind) && bmpIcons != null) {
                    drawAtlasCell(canvas, bmpIcons, 4, 3, 1, 2,
                            px - exitSize * 0.55f, py - exitSize * 0.55f,
                            px + exitSize * 0.55f, py + exitSize * 0.55f, 0, spritePaint);
                } else {
                    drawOrthoFacilityPin(canvas, exitKind, poi.label, poi.color, px, py);
                }
                continue;
            }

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
                    float bW = poi.footW > 1f ? zoom * (poi.footW + 0.35f) : zoom * 4.9f;
                    float bH = poi.footH > 1f ? zoom * poi.footH : zoom * 4.2f;
                    float bBot = py + zoom * 0.35f;
                    drawAtlasCellTight(canvas, bmpIcons, 4, 3, 3, 2,
                            px, bBot, bW, bH, false, spritePaint);
                } else {
                    Bitmap bSheet = bmpBuildings;
                    int bCols = 3;
                    int bRows = 2;
                    int bCol;
                    int bRow;
                    float bW;
                    float bH;
                    switch (exitKind) {
                        case "Center": bCol = 0; bRow = 0; bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Mart":   bCol = 1; bRow = 0; bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Gate":   bCol = 2; bRow = 1; bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Cave":   bCol = 1; bRow = 1; bW = zoom * 3.8f; bH = zoom * 3.4f; break;
                        case "Gym":
                        case "Gym:Santalune":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 0; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Gym:Cyllage":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 1; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Gym:Shalour":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 2; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Gym:Coumarine":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 3; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Gym:Lumiose":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 0; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Gym:Laverre":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 1; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Gym:Anistar":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 2; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Gym:Snowbelle":
                            if (bmpGyms != null) { bSheet = bmpGyms; bCols = 4; bRows = 2; bCol = 3; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Store:Hotel":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 0; bRow = 0; }
                            else { bCol = 1; bRow = 0; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Store:Station":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 1; bRow = 0; }
                            else { bCol = 2; bRow = 1; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Store:Cafe":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 2; bRow = 0; }
                            else { bCol = 1; bRow = 0; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Store:CoiffureClips":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 3; bRow = 0; }
                            else { bCol = 1; bRow = 0; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Store:PRVideo":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 0; bRow = 1; }
                            else { bCol = 1; bRow = 0; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Store:JuiceShoppe":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 1; bRow = 1; }
                            else { bCol = 1; bRow = 0; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Store:BattleInstitute":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 2; bRow = 1; }
                            else { bCol = 1; bRow = 0; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Store:FriendSafari":
                            if (bmpStorefronts != null) { bSheet = bmpStorefronts; bCols = 4; bRows = 2; bCol = 3; bRow = 1; }
                            else { bCol = 1; bRow = 0; }
                            bW = zoom * 4.9f; bH = zoom * 4.2f; break;
                        case "Landmark:League":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 0; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Landmark:ParfumPalace":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 1; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Landmark:TowerOfMastery":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 2; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Landmark:PokeBallFactory":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 3; bRow = 0; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Landmark:PowerPlant":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 0; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Landmark:FossilLab":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 1; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Landmark:BattleMaison":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 2; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Landmark:BattleChateau":
                            if (bmpLandmarks != null) { bSheet = bmpLandmarks; bCols = 4; bRows = 2; bCol = 3; bRow = 1; }
                            else { bCol = 0; bRow = 1; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:Aquarium":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 0; bRow = 0; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:Windmill":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 1; bRow = 0; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:LostHotel":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 2; bRow = 0; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:TrainersSchool":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 3; bRow = 0; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:ShabboneauCastle":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 0; bRow = 1; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:Museum":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 1; bRow = 1; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:ScaryHouse":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 2; bRow = 1; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        case "Unique:Sundial":
                            if (bmpUnique != null) { bSheet = bmpUnique; bCols = 4; bRows = 2; bCol = 3; bRow = 1; }
                            else { bCol = 2; bRow = 0; }
                            bW = zoom * 6.4f; bH = zoom * 5.2f; break;
                        default:
                            bCol = 2; bRow = 0; bW = zoom * 6.8f; bH = zoom * 4.8f; break; // Kalos House
                    }
                    if (poi.footW > 1f) {
                        bW = zoom * (poi.footW + 0.35f);
                    }
                    if (poi.footH > 1f) {
                        bH = zoom * poi.footH;
                    }
                    float bBot = py + zoom * 0.35f;
                    boolean tallSpire = "Gym:Lumiose".equals(exitKind)
                            || "Landmark:TowerOfMastery".equals(exitKind)
                            || "Unique:Windmill".equals(exitKind)
                            || "Unique:Sundial".equals(exitKind);
                    drawAtlasCellTight(canvas, bSheet, bCols, bRows, bCol, bRow,
                            px, bBot, bW, bH, tallSpire, spritePaint);
                }
                continue;
            }
            if (isTr) {
                Bitmap trHead = getCachedNpcHeadBitmap(poi.model);
                if (trHead != null) {
                    float sz = Math.min(dp(miniMode ? 24 : 36),
                            Math.max(dp(miniMode ? 16 : 22), zoom * (miniMode ? 1.04f : 1.12f)));
                    drawHeadIconToken(canvas, trHead, px, py, sz, 0xd80b1324, 0xffef4444,
                            miniMode ? 1.6f : 2.1f, false, poi.currentRotDeg(), 0xffef4444);
                } else if (bmpIcons != null) {
                    drawAtlasCell(canvas, bmpIcons, 4, 3, 1, 1,
                            px - pinSize * 0.5f, py - pinSize * 0.85f,
                            px + pinSize * 0.5f, py + pinSize * 0.15f, 0, spritePaint);
                }
                continue;
            }
            if (isItem && bmpIcons != null) {
                if (orthoMode) {
                    fillPaint.setColor(0xc8081224);
                    canvas.drawCircle(px, py, itemSize * 0.56f, fillPaint);
                }
                int iCol = "Hidden".equals(poi.kind) ? 3 : 2;
                if (poi.collected) {
                    spritePaint.setAlpha(115);
                }
                drawAtlasCell(canvas, bmpIcons, 4, 3, iCol, 1,
                        px - itemSize * 0.5f, py - itemSize * 0.5f,
                        px + itemSize * 0.5f, py + itemSize * 0.5f, 0, spritePaint);
                if (poi.collected) {
                    spritePaint.setAlpha(255);
                    float cr = itemSize * 0.42f;
                    strokePaint.setStyle(Paint.Style.STROKE);
                    strokePaint.setColor(0xffef4444);
                    strokePaint.setStrokeWidth(dp(miniMode ? 1.8f : 2.2f));
                    canvas.drawLine(px - cr, py - cr, px + cr, py + cr, strokePaint);
                    canvas.drawLine(px - cr, py + cr, px + cr, py - cr, strokePaint);
                }
                if (!miniMode && zoom >= dp(12) && poi.label != null && !poi.label.isEmpty()) {
                    textPaint.setTextSize(dp(8.5f));
                    float tw = textPaint.measureText(poi.label);
                    float padX = dp(4.2f);
                    float pillH = dp(13.0f);
                    float top = py + itemSize * 0.5f + dp(2.0f);
                    tmpRect.set(px - tw * 0.5f - padX, top, px + tw * 0.5f + padX, top + pillH);
                    fillPaint.setColor(poi.collected ? 0xc00b1324 : 0xd80b1324);
                    canvas.drawRoundRect(tmpRect, dp(4), dp(4), fillPaint);
                    strokePaint.setStyle(Paint.Style.STROKE);
                    strokePaint.setColor(poi.collected ? 0xff64748b : poi.color);
                    strokePaint.setStrokeWidth(dp(1.0f));
                    canvas.drawRoundRect(tmpRect, dp(4), dp(4), strokePaint);
                    int prevFlags = textPaint.getFlags();
                    if (poi.collected) {
                        textPaint.setFlags(prevFlags | Paint.STRIKE_THRU_TEXT_FLAG);
                        textPaint.setColor(0xff94a3b8);
                    } else {
                        textPaint.setColor(0xfff8fafc);
                    }
                    canvas.drawText(poi.label, px - tw * 0.5f, top + pillH - dp(3.3f), textPaint);
                    textPaint.setFlags(prevFlags);
                }
                continue;
            }
            if (isNpc) {
                Bitmap npcHead = getCachedNpcHeadBitmap(poi.model);
                if (npcHead != null) {
                    float sz = Math.min(dp(miniMode ? 22 : 34),
                            Math.max(dp(miniMode ? 14.5f : 20), zoom * (miniMode ? 0.94f : 1.04f)));
                    drawHeadIconToken(canvas, npcHead, px, py, sz, 0xc40f172a, 0xff64748b,
                            miniMode ? 1.2f : 1.5f, false, poi.currentRotDeg(), 0xffcbd5e1);
                    continue;
                }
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
            strokePaint.setStyle(Paint.Style.STROKE);
            strokePaint.setColor(0xff0f172a);
            strokePaint.setStrokeWidth(dp(1.1f));
            canvas.drawCircle(px, py, drawRad, strokePaint);
        }

        // Pass 3.5: Overworld Wild Pokémon (clean 2D sprites — no circle background, no arrows)
        for (int i = 0; i < liveWilds.size(); i++) {
            WildMarker wm = liveWilds.get(i);
            Bitmap bmp = PokeZSprites.pokemonBitmap(wm.species);
            if (bmp == null || bmp.isRecycled()) continue;
            float px = baseLeft + (wm.drawX - originX + 0.5f) * zoom;
            float py = baseTop + (wm.drawY - originY + 0.5f) * zoom;
            float maxDim = Math.min(dp(miniMode ? 24 : 36),
                    Math.max(dp(miniMode ? 17 : 23), zoom * (miniMode ? 1.15f : 1.25f)));
            float bw = bmp.getWidth();
            float bh = bmp.getHeight();
            float scale = maxDim / Math.max(1f, Math.max(bw, bh));
            float dw = bw * scale;
            float dh = bh * scale;
            tmpRect.set(px - dw * 0.5f, py - dh * 0.5f, px + dw * 0.5f, py + dh * 0.5f);
            canvas.drawBitmap(bmp, null, tmpRect, pixelArtPaint);
        }

        // Pass 4: Collision-Aware Traceable A* Route Path & Waypoint Reticle
        if (hasWaypoint) {
            ensureRoutePathComputed();
            float wx = baseLeft + (wpX - originX + 0.5f) * zoom;
            float wy = baseTop + (wpY - originY + 0.5f) * zoom;
            if (hasPlayer) {
                float px = baseLeft + (drawX - originX + 0.5f) * zoom;
                float py = baseTop + (drawY - originY + 0.5f) * zoom;
                if (!routeDirectFallback && routeNodeCount >= 1) {
                    tmpPath.reset();
                    tmpPath.moveTo(px, py);
                    int startNode = routeNodeCount > 1 ? 1 : 0;
                    for (int i = startNode; i < routeNodeCount; i++) {
                        float nx = baseLeft + (routeTileX[i] - originX + 0.5f) * zoom;
                        float ny = baseTop + (routeTileY[i] - originY + 0.5f) * zoom;
                        tmpPath.lineTo(nx, ny);
                    }
                    routeCasePaint.setColor(0xde081224);
                    routeCasePaint.setStrokeWidth(dp(miniMode ? 4.4f : 5.4f));
                    canvas.drawPath(tmpPath, routeCasePaint);

                    routeCorePaint.setColor(0xff38bdf8);
                    routeCorePaint.setStrokeWidth(dp(miniMode ? 2.2f : 2.8f));
                    canvas.drawPath(tmpPath, routeCorePaint);
                } else {
                    canvas.drawLine(px, py, wx, wy, pathPaint);
                }
            }
            float retRad = Math.max(dp(miniMode ? 6.5f : 8.5f), rad * 1.45f);
            fillPaint.setColor(0x3838bdf8);
            canvas.drawCircle(wx, wy, retRad * 1.25f, fillPaint);
            strokePaint.setStyle(Paint.Style.STROKE);
            strokePaint.setColor(0xdc081224);
            strokePaint.setStrokeWidth(dp(3.4f));
            canvas.drawCircle(wx, wy, retRad, strokePaint);
            strokePaint.setColor(routeDirectFallback ? 0xfffacc15 : 0xff38bdf8);
            strokePaint.setStrokeWidth(dp(1.9f));
            canvas.drawCircle(wx, wy, retRad, strokePaint);
        }

        // Pass 5: Front-facing Grayscale Green-Beanie Player Head (no directional arrow)
        if (hasPlayer) {
            float px = baseLeft + (drawX - originX + 0.5f) * zoom;
            float py = baseTop + (drawY - originY + 0.5f) * zoom;
            ensurePlayerHeadBitmap();
            if (sPlayerHeadBmp != null && !sPlayerHeadBmp.isRecycled()) {
                float sz = Math.min(dp(miniMode ? 27 : 40),
                        Math.max(dp(miniMode ? 18 : 24), zoom * (miniMode ? 1.16f : 1.22f)));
                drawHeadIconToken(canvas, sPlayerHeadBmp, px, py, sz, 0x990b1324, 0xdcf8fafc,
                        miniMode ? 1.5f : 1.9f, true, renderRotDeg, 0xff38bdf8);
            } else {
                float arrowSize = Math.max(dp(miniMode ? 18 : 22), zoom * 1.15f);
                fillPaint.setColor(0x5538bdf8);
                canvas.drawCircle(px, py, arrowSize * 0.52f, fillPaint);
                if (bmpIcons != null) {
                    canvas.save();
                    canvas.rotate(renderRotDeg, px, py);
                    drawAtlasCell(canvas, bmpIcons, 4, 3, 0, 1,
                            px - arrowSize * 0.5f, py - arrowSize * 0.5f,
                            px + arrowSize * 0.5f, py + arrowSize * 0.5f, 0, spritePaint);
                    canvas.restore();
                } else {
                    fillPaint.setColor(0xff2563eb);
                    canvas.drawCircle(px, py, rad * 1.15f, fillPaint);
                    strokePaint.setStyle(Paint.Style.STROKE);
                    strokePaint.setColor(0xffffffff);
                    strokePaint.setStrokeWidth(dp(1.8f));
                    canvas.drawCircle(px, py, rad * 1.15f, strokePaint);
                }
            }
        }

        // Legend bar overlay (compact in miniMode)
        if (miniMode) {
            if (hasPlayer) {
                fillPaint.setColor(0xaa0f172a);
                canvas.drawRect(0, 0, getWidth(), dp(15), fillPaint);
                textPaint.setColor(hasWaypoint ? 0xff7dd3fc : 0xffcbd5e1);
                textPaint.setTextSize(dp(8.5f));
                int lx = Math.round(drawX);
                int ly = Math.round(drawY);
                String curWp = hasWaypoint ? wpLabel : "";
                int curSteps = hasWaypoint ? routeSteps : 0;
                if (cachedMiniLegend == null || lx != cachedLegendX || ly != cachedLegendY
                        || !posSrc.equals(cachedLegendSrc) || !curWp.equals(cachedLegendWp)
                        || curSteps != cachedLegendSteps) {
                    cachedLegendX = lx;
                    cachedLegendY = ly;
                    cachedLegendSrc = posSrc;
                    cachedLegendWp = curWp;
                    cachedLegendSteps = curSteps;
                    if (hasWaypoint && routeSteps > 0) {
                        String shortWp = wpLabel.length() > 16 ? wpLabel.substring(0, 15) + "…" : wpLabel;
                        cachedMiniLegend = String.format(Locale.ROOT, "(%d, %d) → %s (%dst)",
                                lx, ly, shortWp, routeSteps);
                    } else {
                        cachedMiniLegend = posSrc.isEmpty()
                                ? String.format(Locale.ROOT, "(%d, %d)", lx, ly)
                                : String.format(Locale.ROOT, "(%d, %d) · %s", lx, ly, posSrc);
                    }
                }
                canvas.drawText(cachedMiniLegend, dp(6), dp(11), textPaint);
            }
            if (needNextFrame && isAttachedToWindow() && getVisibility() == View.VISIBLE) {
                postInvalidateOnAnimation();
            }
            return;
        }
        if (needNextFrame && isAttachedToWindow() && getVisibility() == View.VISIBLE) {
            postInvalidateOnAnimation();
        }
        fillPaint.setColor(0xb00f172a);
        canvas.drawRect(0, 0, getWidth(), dp(20), fillPaint);
        textPaint.setColor(0xffe2e8f0);
        textPaint.setTextSize(dp(10));
        String wpText = hasWaypoint
                ? (routeSteps > 0
                        ? String.format(Locale.ROOT, "→ %s (%d steps)", wpLabel, routeSteps)
                        : ("→ " + wpLabel))
                : "Tap marker to trace route";
        String hud = String.format(Locale.ROOT,
                "Player: (%.0f, %.0f)  ·  %dx%d tiles  ·  %s",
                playerX, playerY, mapW, mapH, wpText);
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
        boolean orthoMode = orthoMapBitmap != null && !orthoMapBitmap.isRecycled();
        boolean inBounds = playerInExtractedBounds();
        float focusX = inBounds ? (playerX - originX + 0.5f) : (mapW * 0.5f);
        float focusY = inBounds ? (playerY - originY + 0.5f) : (mapH * 0.5f);
        float baseLeft = getWidth() * 0.5f - focusX * zoom + panX;
        float baseTop = getHeight() * 0.5f - focusY * zoom + panY;

        Poi best = null;
        double bestDist = dp(28);
        for (Poi poi : pois) {
            if (orthoMode && isDecorativePropKind(poi.kind)) continue;
            boolean isExit = poi.kind.startsWith("Exit:");
            boolean isTr = "Trainer".equals(poi.kind);
            boolean isItem = "Item".equals(poi.kind) || "Hidden".equals(poi.kind);
            boolean isHm = "CutTree".equals(poi.kind)
                    || "StrengthBoulder".equals(poi.kind)
                    || "RockSmash".equals(poi.kind);
            boolean isNpc = !isExit && !isTr && !isItem && !isHm && !isDecorativePropKind(poi.kind);
            if ((isExit && !showExits) || (isTr && !showTrainers) || (isItem && !showItems)
                    || (isNpc && !showNpcs)) {
                continue;
            }
            if ((isTr || isNpc) && !poi.liveVisible) {
                continue;
            }
            float ax = poi.currentX(orthoMode);
            float ay = poi.currentY(orthoMode);
            float px = baseLeft + (ax - originX + 0.5f) * zoom;
            float py = baseTop + (ay - originY + 0.5f) * zoom;
            double d = Math.hypot(px - sx, py - sy);
            if (d < bestDist) {
                bestDist = d;
                best = poi;
            }
        }
        if (best != null) {
            float ax = best.currentX(orthoMode);
            float ay = best.currentY(orthoMode);
            setWaypoint(ax, ay, best.label);
            if (listener != null) listener.onPoiSelected(best.kind, best.label, ax, ay);
        }
    }
}
