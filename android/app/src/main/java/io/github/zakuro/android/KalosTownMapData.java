package io.github.zakuro.android;

import android.util.SparseArray;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Kalos Town Map destination catalog (native 320x240 bottom-screen coordinates),
 * Quick-Fly category filters, facility tags, and Regional Kalos Dex counters.
 */
final class KalosTownMapData {
    static final int CAT_TOWN = 1;
    static final int CAT_ROUTE = 2;
    static final int CAT_PLAZA = 3;

    static final int FILTER_ALL = 0;
    static final int FILTER_TOWNS = 1;
    static final int FILTER_ROUTES = 2;
    static final int FILTER_PLAZAS = 3;

    static final class KalosNode {
        final String name;
        final String region;
        final int category;
        final int mapX;
        final int mapY;
        final String summary;
        final String[] landmarks;
        final String radarZone;

        KalosNode(String name, String region, int category, int mapX, int mapY,
                  String summary, String[] landmarks, String radarZone) {
            this.name = name;
            this.region = region;
            this.category = category;
            this.mapX = mapX;
            this.mapY = mapY;
            this.summary = summary;
            this.landmarks = landmarks;
            this.radarZone = radarZone;
        }
    }

    static final List<KalosNode> ALL_NODES = new ArrayList<>();

    static {
        // Central Kalos Towns & Cities (exact 320x240 pixel centers from XY DllTownMap)
        ALL_NODES.add(new KalosNode("Vaniville Town", "Central Kalos", CAT_TOWN, 212, 180,
                "A peaceful southern Kalos village surrounded by flower beds and stone walls.",
                new String[]{"Player's Home", "Vaniville Pathway"}, "Route 1"));
        ALL_NODES.add(new KalosNode("Aquacorde Town", "Central Kalos", CAT_TOWN, 212, 157,
                "A riverside town where new Trainers receive their first Pokémon and Pokédex.",
                new String[]{"Pokémon Shop Terrace", "Starter Cafe"}, "Route 2"));
        ALL_NODES.add(new KalosNode("Santalune City", "Central Kalos", CAT_TOWN, 198, 119,
                "A scenic plaza city built around a large Roselia fountain and the first Kalos Gym.",
                new String[]{"Pokémon Center", "Santalune Gym (Bug)", "Trainer's School", "Boutique"}, "Route 3"));
        ALL_NODES.add(new KalosNode("Lumiose City", "Central Kalos", CAT_TOWN, 166, 76,
                "Kalos's vast circular metropolis centered on Prism Tower and the Electric Gym.",
                new String[]{"Pokémon Center", "Prism Tower Gym (Elec)", "Sycamore Lab", "Café Soleil"}, "Route 4"));
        ALL_NODES.add(new KalosNode("Camphrier Town", "Central Kalos", CAT_TOWN, 130, 122,
                "A quiet historic town perched near Shabboneau Castle.",
                new String[]{"Pokémon Center", "Shabboneau Castle", "Cassius PC Storage"}, "Route 5"));

        // Coastal Kalos Towns & Cities
        ALL_NODES.add(new KalosNode("Parfum Palace", "Coastal Kalos", CAT_TOWN, 94, 94,
                "An opulent estate featuring sculpted gardens, hedges, and ornate Poké Flute grounds.",
                new String[]{"Grand Courtyard", "Maze Garden"}, "Route 6"));
        ALL_NODES.add(new KalosNode("Cyllage City", "Coastal Kalos", CAT_TOWN, 56, 121,
                "A coastal cycling hub anchored beneath rugged cliffside walls and a Rock-type Gym.",
                new String[]{"Pokémon Center", "Cyllage Gym (Rock)", "Bike Shop", "Boutique"}, "Route 8"));
        ALL_NODES.add(new KalosNode("Ambrette Town", "Coastal Kalos", CAT_TOWN, 74, 158,
                "A seaside research port famous for its aquarium and fossil restoration lab.",
                new String[]{"Pokémon Center", "Fossil Lab", "Ambrette Aquarium", "Hotel"}, "Route 8"));
        ALL_NODES.add(new KalosNode("Geosenge Town", "Coastal Kalos", CAT_TOWN, 29, 97,
                "A stone-ringed highland town nestled above towering ancient monoliths.",
                new String[]{"Pokémon Center", "Ancient Stones", "Geosenge Hotel"}, "Route 10"));
        ALL_NODES.add(new KalosNode("Shalour City", "Coastal Kalos", CAT_TOWN, 50, 74,
                "A breezy coastal bay town overlooking the Tower of Mastery and Mega Evolution.",
                new String[]{"Pokémon Center", "Shalour Gym (Fighting)", "Tower of Mastery"}, "Route 11"));
        ALL_NODES.add(new KalosNode("Coumarine City", "Coastal Kalos", CAT_TOWN, 110, 62,
                "A two-tiered harbor and hillside resort linked by a scenic coastal monorail.",
                new String[]{"Pokémon Center", "Coumarine Gym (Grass)", "Seafront Station"}, "Route 12"));

        // Mountain Kalos Towns & Cities
        ALL_NODES.add(new KalosNode("Laverre City", "Mountain Kalos", CAT_TOWN, 165, 24,
                "An autumn-toned forest town home to a sprawling ancient tree and Fairy-type Gym.",
                new String[]{"Pokémon Center", "Laverre Gym (Fairy)", "Boutique", "Poké Ball Factory"}, "Route 14"));
        ALL_NODES.add(new KalosNode("Dendemille Town", "Mountain Kalos", CAT_TOWN, 220, 62,
                "A cool northern mountain village surrounded by timber windmills.",
                new String[]{"Pokémon Center", "Move Reminder", "Windmill Terrace"}, "Route 15"));
        ALL_NODES.add(new KalosNode("Anistar City", "Mountain Kalos", CAT_TOWN, 280, 78,
                "An eastern crystalline city housing the floating Sundial and Psychic-type Gym.",
                new String[]{"Pokémon Center", "Anistar Gym (Psychic)", "Sundial Overlook", "Boutique"}, "Route 17"));
        ALL_NODES.add(new KalosNode("Couriway Town", "Mountain Kalos", CAT_TOWN, 297, 97,
                "A waterfall-fed mountain pass town connected by the Kalos Rail Station.",
                new String[]{"Pokémon Center", "Rail Station", "Terminus Overlook"}, "Route 18"));
        ALL_NODES.add(new KalosNode("Snowbelle City", "Mountain Kalos", CAT_TOWN, 271, 118,
                "A snow-blanketed alpine city known for evergreen pines and the Ice-type Gym.",
                new String[]{"Pokémon Center", "Snowbelle Gym (Ice)", "Boutique"}, "Route 20"));
        ALL_NODES.add(new KalosNode("Kiloude City", "Mountain Kalos", CAT_TOWN, 240, 193,
                "A southern island resort reached by train, built for post-game battles and Safari trips.",
                new String[]{"Pokémon Center", "Battle Maison", "Friend Safari", "Stats Judge"}, "Route 21"));
        ALL_NODES.add(new KalosNode("Pokémon League", "Mountain Kalos", CAT_TOWN, 235, 93,
                "The grand citadel beyond Victory Road where the Elite Four and Champion await.",
                new String[]{"Pokémon Center", "Hall of Fame", "Victory Road Gate"}, "Route 22"));

        // Lumiose Plazas & Boulevards
        ALL_NODES.add(new KalosNode("Centrico Plaza", "Central Kalos", CAT_PLAZA, 166, 76,
                "The illuminated central square surrounding Lumiose City's Prism Tower.",
                new String[]{"Prism Tower Gym", "Central Fountain Circle"}, "Route 4"));
        ALL_NODES.add(new KalosNode("North Boulevard", "Central Kalos", CAT_PLAZA, 166, 64,
                "Northern ring road leading to Lumiose Station, the Art Museum, and Hotel Richissime.",
                new String[]{"Lumiose Station", "Kalos Museum", "Gourmet Cab"}, "Route 13"));
        ALL_NODES.add(new KalosNode("South Boulevard", "Central Kalos", CAT_PLAZA, 166, 88,
                "Southern ring avenue home to Prof. Sycamore's Lab, Trainer PR Studio, and Cafés.",
                new String[]{"Sycamore Lab", "Trainer PR Studio", "Pokémon Center"}, "Route 4"));
        ALL_NODES.add(new KalosNode("Rouge Plaza", "Central Kalos", CAT_PLAZA, 154, 76,
                "Western inner plaza connecting Magenta and North Boulevards.",
                new String[]{"Loto-ID Center", "Sushi High Roller"}, "Route 5"));
        ALL_NODES.add(new KalosNode("Bleu Plaza", "Central Kalos", CAT_PLAZA, 178, 76,
                "Eastern inner plaza near Autumnal Avenue and Poké Ball Boutique.",
                new String[]{"Poké Ball Boutique", "Looker Bureau"}, "Route 16"));

        // Routes & Landmarks
        ALL_NODES.add(new KalosNode("Route 2", "Central Kalos", CAT_ROUTE, 212, 147,
                "Avance Trail linking Aquacorde Town north toward Santalune Forest.",
                new String[]{"Short Grass", "Trainer Tips Sign"}, "Route 2"));
        ALL_NODES.add(new KalosNode("Santalune Forest", "Central Kalos", CAT_ROUTE, 212, 137,
                "Sun-dappled woods rich with early Kalos Bug Pokémon and hidden items.",
                new String[]{"Woodland Trail", "Shauna Rest Spot"}, "Santalune Forest"));
        ALL_NODES.add(new KalosNode("Route 3", "Central Kalos", CAT_ROUTE, 204, 128,
                "Ouvert Way winding uphill between Santalune Forest and Santalune City.",
                new String[]{"Tall Grass", "Berry Tree"}, "Route 3"));
        ALL_NODES.add(new KalosNode("Route 4", "Central Kalos", CAT_ROUTE, 186, 102,
                "Parterre Way lined with red and yellow flower beds leading to Lumiose City.",
                new String[]{"Red Flowers", "Yellow Flowers"}, "Route 4"));
        ALL_NODES.add(new KalosNode("Route 5", "Central Kalos", CAT_ROUTE, 144, 104,
                "Versant Road featuring skate rails and purple flower meadows west of Lumiose.",
                new String[]{"Purple Flowers", "Skate Rail"}, "Route 5"));
        ALL_NODES.add(new KalosNode("Route 6", "Coastal Kalos", CAT_ROUTE, 112, 108,
                "Palais Lane flanked by tall grass walkways leading up to Parfum Palace.",
                new String[]{"Tall Grass", "Scenic Hedge"}, "Route 6"));
        ALL_NODES.add(new KalosNode("Route 7", "Coastal Kalos", CAT_ROUTE, 98, 122,
                "Rivière Walk passing the Day Care Center, Berry Fields, and Battle Chateau.",
                new String[]{"Kalos Day Care", "Berry Fields", "Battle Chateau"}, "Route 7"));
        ALL_NODES.add(new KalosNode("Route 8", "Coastal Kalos", CAT_ROUTE, 65, 140,
                "Muraille Coast running along cliffs overlooking the shimmering western sea.",
                new String[]{"Coastal Cliffs", "Rocky Beach"}, "Route 8"));
        ALL_NODES.add(new KalosNode("Route 9", "Coastal Kalos", CAT_ROUTE, 95, 159,
                "Spikes Passage crossed by Rhyhorn en route to Glittering Cave.",
                new String[]{"Rhyhorn Trail", "Glittering Cave Gate"}, "Route 9"));
        ALL_NODES.add(new KalosNode("Route 10", "Coastal Kalos", CAT_ROUTE, 42, 109,
                "Menhir Trail dotted with standing stones leading north into Geosenge Town.",
                new String[]{"Menhir Stones", "Flower Patches"}, "Route 10"));
        ALL_NODES.add(new KalosNode("Route 11", "Coastal Kalos", CAT_ROUTE, 40, 86,
                "Miroir Way curving toward Reflection Cave and coastal Shalour City.",
                new String[]{"Grass Terrace", "Reflection Cave"}, "Route 11"));
        ALL_NODES.add(new KalosNode("Route 12", "Coastal Kalos", CAT_ROUTE, 80, 68,
                "Fourrage Road crossing green pastures, Azure Bay, and Baa de Mer Ranch.",
                new String[]{"Baa de Mer Ranch", "Skiddo Pastures"}, "Route 12"));
        ALL_NODES.add(new KalosNode("Route 13", "Mountain Kalos", CAT_ROUTE, 132, 69,
                "Lumiose Badlands swept by desert gusts outside Kalos Power Plant.",
                new String[]{"Kalos Power Plant", "Sand Plains"}, "Route 13"));
        ALL_NODES.add(new KalosNode("Route 14", "Mountain Kalos", CAT_ROUTE, 165, 44,
                "Laverre Nature Trail crossing misty swamp boardwalks and eerie woods.",
                new String[]{"Swamp Walk", "Scary House"}, "Route 14"));
        ALL_NODES.add(new KalosNode("Route 15", "Mountain Kalos", CAT_ROUTE, 194, 44,
                "Brun Way through crimson autumn leaves beside Lost Hotel.",
                new String[]{"Autumn Leaves", "Lost Hotel Ruins"}, "Route 15"));
        ALL_NODES.add(new KalosNode("Route 16", "Mountain Kalos", CAT_ROUTE, 200, 68,
                "Mélancolie Path connecting eastern Lumiose toward Dendemille and Lost Hotel.",
                new String[]{"Fishing House", "Autumn Tall Grass"}, "Route 16"));
        ALL_NODES.add(new KalosNode("Route 17", "Mountain Kalos", CAT_ROUTE, 250, 70,
                "Mamoswine Road climbing deep snowy drifts from Dendemille to Anistar.",
                new String[]{"Mamoswine Trail", "Deep Snow"}, "Route 17"));
        ALL_NODES.add(new KalosNode("Route 18", "Mountain Kalos", CAT_ROUTE, 289, 88,
                "Vallée Étroite Way curving past mountain rails and Terminus Cave.",
                new String[]{"Terminus Cave", "Inverse Battle House"}, "Route 18"));
        ALL_NODES.add(new KalosNode("Route 19", "Mountain Kalos", CAT_ROUTE, 284, 108,
                "Grande Vallée Way crossing wooden canyon bridges above misty marshes.",
                new String[]{"Wooden Bridge", "Marshland"}, "Route 19"));
        ALL_NODES.add(new KalosNode("Route 20", "Mountain Kalos", CAT_ROUTE, 265, 139,
                "The Winding Woods leading deeper south into Pokémon Village.",
                new String[]{"Winding Woods", "Pokémon Village"}, "Route 20"));
        ALL_NODES.add(new KalosNode("Route 21", "Mountain Kalos", CAT_ROUTE, 254, 117,
                "Dernière Way linking Snowbelle City to Victory Road through flower meadows.",
                new String[]{"Alpine Meadow", "Victory Road"}, "Route 21"));
        ALL_NODES.add(new KalosNode("Route 22", "Central Kalos", CAT_ROUTE, 217, 117,
                "Détourner Way leading east from Santalune toward the Pokémon League gate.",
                new String[]{"Chamber of Emptiness", "Victory Road Gate"}, "Route 22"));
    }

    private KalosTownMapData() {}

    static List<KalosNode> nodesForFilter(int filterMode) {
        if (filterMode == FILTER_ALL) return ALL_NODES;
        int want = filterMode == FILTER_TOWNS ? CAT_TOWN
                : (filterMode == FILTER_ROUTES ? CAT_ROUTE : CAT_PLAZA);
        List<KalosNode> out = new ArrayList<>();
        for (KalosNode n : ALL_NODES) {
            if (n.category == want) out.add(n);
        }
        return out;
    }

    static KalosNode nearestNode(int tx, int ty) {
        KalosNode best = ALL_NODES.get(0);
        int bestDist = Integer.MAX_VALUE;
        for (KalosNode n : ALL_NODES) {
            int dx = n.mapX - tx;
            int dy = n.mapY - ty;
            int d2 = dx * dx + dy * dy;
            if (d2 < bestDist) {
                bestDist = d2;
                best = n;
            }
        }
        return best;
    }

    static boolean zoneMatchesExact(String loc, String needle) {
        if (loc == null || needle == null) return false;
        String a = loc.trim();
        String b = needle.trim();
        return !a.isEmpty() && !b.isEmpty() && a.equalsIgnoreCase(b);
    }

    static boolean zoneMatchesWordBoundary(String loc, String needle) {
        if (loc == null || needle == null) return false;
        String hay = loc.trim().toLowerCase(Locale.ROOT);
        String nd = needle.trim().toLowerCase(Locale.ROOT);
        if (hay.isEmpty() || nd.isEmpty()) return false;
        int from = 0;
        while (from <= hay.length() - nd.length()) {
            int idx = hay.indexOf(nd, from);
            if (idx < 0) return false;
            boolean leftOk = (idx == 0) || !Character.isLetterOrDigit(hay.charAt(idx - 1));
            int end = idx + nd.length();
            boolean rightOk = (end == hay.length()) || !Character.isLetterOrDigit(hay.charAt(end));
            if (leftOk && rightOk) return true;
            from = idx + 1;
        }
        return false;
    }

    static KalosNode findByZoneName(String zoneName) {
        if (zoneName == null || zoneName.trim().isEmpty()) return ALL_NODES.get(2); // Santalune default
        for (KalosNode n : ALL_NODES) {
            if (zoneMatchesExact(zoneName, n.name)) return n;
        }
        for (KalosNode n : ALL_NODES) {
            if (zoneMatchesExact(zoneName, n.radarZone)) return n;
        }
        KalosNode bestName = null;
        int bestNameLen = -1;
        for (KalosNode n : ALL_NODES) {
            if ((zoneMatchesWordBoundary(zoneName, n.name) || zoneMatchesWordBoundary(n.name, zoneName))
                    && n.name.length() > bestNameLen) {
                bestName = n;
                bestNameLen = n.name.length();
            }
        }
        if (bestName != null) return bestName;

        KalosNode bestRadar = null;
        int bestRadarLen = -1;
        for (KalosNode n : ALL_NODES) {
            if ((zoneMatchesWordBoundary(zoneName, n.radarZone) || zoneMatchesWordBoundary(n.radarZone, zoneName))
                    && n.radarZone.length() > bestRadarLen) {
                bestRadar = n;
                bestRadarLen = n.radarZone.length();
            }
        }
        return bestRadar != null ? bestRadar : ALL_NODES.get(3); // Lumiose City
    }

    private static boolean zoneNameMatches(String loc, String radarZone, boolean exactOnly) {
        return exactOnly ? zoneMatchesExact(loc, radarZone) : zoneMatchesWordBoundary(loc, radarZone);
    }

    private static void collectMatchingSlotSpecies(
            String radarZone,
            Map<Integer, String> zoneNames,
            Map<Integer, List<Integer>> zoneSlotSpecies,
            boolean exactOnly,
            Set<Integer> outSpecies) {
        for (Map.Entry<Integer, List<Integer>> e : zoneSlotSpecies.entrySet()) {
            Integer zid = e.getKey();
            List<Integer> list = e.getValue();
            if (zid == null || list == null || list.isEmpty()) continue;
            String loc = zoneNames != null ? zoneNames.get(zid) : null;
            if (!zoneNameMatches(loc, radarZone, exactOnly)) continue;
            for (Integer sid : list) {
                if (sid != null && sid > 0) outSpecies.add(sid);
            }
        }
    }

    /** Host-testable Nearby Radar calculation over plain Maps: returns {caughtCount, totalCount}. */
    static int[] computeNearbyRadarStatsFromMaps(
            String radarZone,
            Map<Integer, String> zoneNames,
            Map<Integer, List<Integer>> zoneSlotSpecies,
            Set<Integer> caughtSet) {
        if (radarZone == null || radarZone.trim().isEmpty()) {
            return new int[]{0, 0};
        }
        Set<Integer> uniqueSpecies = new HashSet<>();
        if (zoneSlotSpecies != null) {
            collectMatchingSlotSpecies(radarZone, zoneNames, zoneSlotSpecies, true, uniqueSpecies);
            if (uniqueSpecies.isEmpty()) {
                collectMatchingSlotSpecies(radarZone, zoneNames, zoneSlotSpecies, false, uniqueSpecies);
            }
        }
        int caught = 0;
        if (caughtSet != null) {
            for (int sid : uniqueSpecies) {
                if (caughtSet.contains(sid)) caught++;
            }
        }
        return new int[]{caught, uniqueSpecies.size()};
    }

    private static String resolveZoneName(
            int zid,
            JSONObject zo,
            SparseArray<JSONObject> zoneById,
            SparseArray<String> zoneNames) {
        String loc = zoneNames != null ? zoneNames.get(zid) : null;
        if (loc == null || loc.isEmpty()) {
            JSONObject zObj = zo != null ? zo : (zoneById != null ? zoneById.get(zid) : null);
            if (zObj != null) {
                loc = zObj.optString("loc", "");
            }
        }
        return loc;
    }

    private static void collectZoneArraySpecies(
            String radarZone,
            SparseArray<JSONObject> zoneById,
            SparseArray<String> zoneNames,
            boolean exactOnly,
            Set<Integer> outSpecies) {
        for (int i = 0; i < zoneById.size(); i++) {
            int zid = zoneById.keyAt(i);
            JSONObject zo = zoneById.valueAt(i);
            String loc = resolveZoneName(zid, zo, zoneById, zoneNames);
            if (!zoneNameMatches(loc, radarZone, exactOnly) || zo == null) continue;
            JSONArray slots = zo.optJSONArray("slots");
            if (slots != null) {
                for (int k = 0; k < slots.length(); k++) {
                    JSONObject sl = slots.optJSONObject(k);
                    int sid = sl != null ? sl.optInt("sp") : 0;
                    if (sid > 0) outSpecies.add(sid);
                }
            } else {
                JSONArray enc = zo.optJSONArray("sp");
                if (enc != null) {
                    for (int k = 0; k < enc.length(); k++) {
                        int sid = enc.optInt(k);
                        if (sid > 0) outSpecies.add(sid);
                    }
                }
            }
        }
    }

    private static void collectSpeciesZonesFallback(
            String radarZone,
            SparseArray<JSONObject> speciesById,
            SparseArray<JSONObject> zoneById,
            SparseArray<String> zoneNames,
            boolean exactOnly,
            Set<Integer> outSpecies) {
        for (int i = 0; i < speciesById.size(); i++) {
            int sid = speciesById.keyAt(i);
            JSONObject sp = speciesById.valueAt(i);
            JSONArray zones = sp != null ? sp.optJSONArray("zones") : null;
            if (sid <= 0 || zones == null) continue;
            for (int k = 0; k < zones.length(); k++) {
                int zid = zones.optInt(k);
                String loc = resolveZoneName(zid, null, zoneById, zoneNames);
                if (zoneNameMatches(loc, radarZone, exactOnly)) {
                    outSpecies.add(sid);
                    break;
                }
            }
        }
    }

    /** Returns {caughtCount, totalCount} for Nearby Radar on the selected Kalos Town Map node. */
    static int[] computeNearbyRadarStats(
            KalosNode node,
            SparseArray<JSONObject> zoneById,
            SparseArray<String> zoneNames,
            SparseArray<JSONObject> speciesById,
            Set<Integer> caughtSet) {
        if (node == null || node.radarZone == null || node.radarZone.trim().isEmpty()) {
            return new int[]{0, 0};
        }
        String radarZone = node.radarZone;
        Set<Integer> zoneSpecies = new HashSet<>();
        if (zoneById != null) {
            collectZoneArraySpecies(radarZone, zoneById, zoneNames, true, zoneSpecies);
            if (zoneSpecies.isEmpty()) {
                collectZoneArraySpecies(radarZone, zoneById, zoneNames, false, zoneSpecies);
            }
        }
        if (zoneSpecies.isEmpty() && speciesById != null) {
            collectSpeciesZonesFallback(radarZone, speciesById, zoneById, zoneNames, true, zoneSpecies);
            if (zoneSpecies.isEmpty()) {
                collectSpeciesZonesFallback(radarZone, speciesById, zoneById, zoneNames, false, zoneSpecies);
            }
        }
        int caught = 0;
        if (caughtSet != null) {
            for (int sid : zoneSpecies) {
                if (caughtSet.contains(sid)) caught++;
            }
        }
        return new int[]{caught, zoneSpecies.size()};
    }

    private static int regionBucketForZone(String loc) {
        if (loc == null) return 0;
        String s = loc.toLowerCase(Locale.ROOT);
        if (s.contains("laverre") || s.contains("dendemille") || s.contains("anistar")
                || s.contains("couriway") || s.contains("snowbelle") || s.contains("kiloude")
                || s.contains("victory") || s.contains("league") || s.contains("frost")
                || s.contains("terminus") || s.contains("lost hotel") || s.contains("village")
                || s.contains("winding") || s.contains("route 13") || s.contains("route 14")
                || s.contains("route 15") || s.contains("route 16") || s.contains("route 17")
                || s.contains("route 18") || s.contains("route 19") || s.contains("route 20")
                || s.contains("route 21")) {
            return 2; // Mountain
        }
        if (s.contains("parfum") || s.contains("cyllage") || s.contains("ambrette")
                || s.contains("geosenge") || s.contains("shalour") || s.contains("coumarine")
                || s.contains("azure") || s.contains("glittering") || s.contains("reflection")
                || s.contains("connecting") || s.contains("route 6") || s.contains("route 7")
                || s.contains("route 8") || s.contains("route 9") || s.contains("route 10")
                || s.contains("route 11") || s.contains("route 12")) {
            return 1; // Coastal
        }
        return 0; // Central
    }

    /** Returns {centralCaught, 150, coastalCaught, 153, mountainCaught, 151}. */
    static int[] computeKalosDexCounts(
            Set<Integer> caughtSet,
            SparseArray<JSONObject> speciesById,
            SparseArray<JSONObject> zoneById) {
        int[] caught = new int[3];
        int[] totals = new int[3];
        if (speciesById != null) {
            for (int i = 0; i < speciesById.size(); i++) {
                int sid = speciesById.keyAt(i);
                JSONObject sp = speciesById.valueAt(i);
                if (sid <= 0 || sp == null) continue;
                int kReg = sp.optInt("kalos_region", 0);
                if (kReg < 1 || kReg > 3) continue;
                int b = kReg - 1;
                totals[b]++;
                if (caughtSet != null && caughtSet.contains(sid)) {
                    caught[b]++;
                }
            }
        }
        if (totals[0] == 0) totals[0] = 150;
        if (totals[1] == 0) totals[1] = 153;
        if (totals[2] == 0) totals[2] = 151;
        return new int[]{caught[0], totals[0], caught[1], totals[1], caught[2], totals[2]};
    }
}
