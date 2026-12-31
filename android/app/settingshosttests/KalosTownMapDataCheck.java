package io.github.zakuro.android;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Host checks for Kalos Town Map zone matching and Nearby Radar calculations. */
public final class KalosTownMapDataCheck {
    private static void require(boolean cond, String msg) {
        if (!cond) throw new AssertionError(msg);
    }

    public static void main(String[] args) {
        // 1. Word-boundary vs substring digit isolation
        require(KalosTownMapData.zoneMatchesExact("Route 2", "route 2"), "exact Route 2");
        require(!KalosTownMapData.zoneMatchesExact("Route 2 · Avance Trail", "Route 2"), "exact rejects subtitle");
        require(KalosTownMapData.zoneMatchesWordBoundary("Route 2", "Route 2"), "boundary exact Route 2");
        require(KalosTownMapData.zoneMatchesWordBoundary("Route 2 · Avance Trail", "Route 2"), "boundary decorated Route 2");
        require(!KalosTownMapData.zoneMatchesWordBoundary("Route 1", "Route 10"), "Route 10 != Route 1");
        for (int r = 10; r <= 19; r++) {
            require(!KalosTownMapData.zoneMatchesWordBoundary("Route " + r, "Route 1"),
                    "Route 1 must not match Route " + r);
        }
        for (int r = 20; r <= 22; r++) {
            require(!KalosTownMapData.zoneMatchesWordBoundary("Route " + r, "Route 2"),
                    "Route 2 must not match Route " + r);
        }

        // 2. findByZoneName selects the right node even for Route 1 vs 10..19 and Route 2 vs 20..22
        require("Vaniville Town".equals(KalosTownMapData.findByZoneName("Route 1").name), "Route 1 -> Vaniville");
        require("Route 2".equals(KalosTownMapData.findByZoneName("Route 2").name), "Route 2");
        require("Route 10".equals(KalosTownMapData.findByZoneName("Route 10").name), "Route 10");
        require("Route 11".equals(KalosTownMapData.findByZoneName("Route 11").name), "Route 11");
        require("Route 12".equals(KalosTownMapData.findByZoneName("Route 12").name), "Route 12");
        require("Route 20".equals(KalosTownMapData.findByZoneName("Route 20").name), "Route 20");
        require("Route 21".equals(KalosTownMapData.findByZoneName("Route 21").name), "Route 21");
        require("Route 22".equals(KalosTownMapData.findByZoneName("Route 22").name), "Route 22");
        require("Santalune Forest".equals(KalosTownMapData.findByZoneName("Santalune Forest").name), "Santalune Forest");

        // 3. computeNearbyRadarStatsFromMaps matches per-route species & caught counts without digit bleed
        Map<Integer, String> zoneNames = new HashMap<>();
        Map<Integer, List<Integer>> zoneSlots = new HashMap<>();
        zoneNames.put(258, "Route 1");
        zoneNames.put(259, "Route 2");
        zoneSlots.put(259, Arrays.asList(10, 13, 16, 25, 659, 661, 661)); // 6 unique (dup 661 across methods)
        zoneNames.put(268, "Route 10");
        zoneSlots.put(268, Arrays.asList(133, 209, 228, 309, 622, 674, 677, 684, 701)); // 9 unique
        zoneNames.put(269, "Route 11");
        zoneSlots.put(269, Arrays.asList(30, 32, 316, 396, 434, 656, 660, 672, 682, 702, 703)); // 11 unique
        zoneNames.put(270, "Route 12");
        zoneSlots.put(270, Arrays.asList(79, 80, 128, 131, 241, 417, 441, 672, 672)); // 8 unique (dup 672)
        zoneNames.put(282, "Route 20");
        zoneSlots.put(282, Arrays.asList(39, 164, 574, 588, 590, 616, 670, 708)); // 8 unique
        zoneNames.put(283, "Route 21");
        zoneSlots.put(283, Arrays.asList(123, 217, 327, 333, 419, 618)); // 6 unique
        zoneNames.put(285, "Route 22");
        zoneSlots.put(285, Arrays.asList(21, 54, 83, 263, 280, 667)); // 6 unique

        Set<Integer> caught = new HashSet<>(Arrays.asList(16, 661, 133, 79, 672, 39, 123, 21));

        int[] r1 = KalosTownMapData.computeNearbyRadarStatsFromMaps("Route 1", zoneNames, zoneSlots, caught);
        require(r1[0] == 0 && r1[1] == 0, "Route 1 must be 0/0, got " + Arrays.toString(r1));

        int[] r2 = KalosTownMapData.computeNearbyRadarStatsFromMaps("Route 2", zoneNames, zoneSlots, caught);
        require(r2[0] == 2 && r2[1] == 6, "Route 2 must be 2/6, got " + Arrays.toString(r2));

        int[] r12 = KalosTownMapData.computeNearbyRadarStatsFromMaps("Route 12", zoneNames, zoneSlots, caught);
        require(r12[0] == 2 && r12[1] == 8, "Route 12 must be 2/8, got " + Arrays.toString(r12));

        // Decorated zone name fallback works via word boundary without colliding with Route 20..22
        Map<Integer, String> decoratedNames = Collections.singletonMap(259, "Route 2 · Avance Trail");
        Map<Integer, List<Integer>> decoratedSlots = new HashMap<>();
        decoratedSlots.put(259, Arrays.asList(10, 16, 661));
        decoratedSlots.put(282, Arrays.asList(39, 164));
        Map<Integer, String> decoratedAll = new HashMap<>(decoratedNames);
        decoratedAll.put(282, "Route 20 · Winding Woods");
        int[] decR2 = KalosTownMapData.computeNearbyRadarStatsFromMaps("Route 2", decoratedAll, decoratedSlots, caught);
        require(decR2[0] == 2 && decR2[1] == 3, "Decorated Route 2 must be 2/3, got " + Arrays.toString(decR2));
    }
}
