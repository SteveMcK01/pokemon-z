//! Android JNI bridge for Pokémon Z Kalos Companion (Type Checker & SAV6XY Inspector/Sorter).

use crate::{
    pokexy_cry, pokexy_custom_boy, pokexy_facility_hook, pokexy_fashion, pokexy_field,
    pokexy_hook_verify, pokexy_intro_hook, pokexy_live, pokexy_map, pokexy_pc, pokexy_save,
    pokexy_sm_anim, pokexy_sprites, pokexy_strinput_hook, pokexy_types,
};
use jni::{
    objects::{JFloatArray, JObject, JString},
    sys::{jboolean, jbyteArray, jfloat, jint, jintArray, jstring},
    JNIEnv,
};
use std::{fs, path::Path};

fn return_json(env: JNIEnv<'_>, text: &str) -> jstring {
    env.new_string(text)
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

fn error_json(msg: &str) -> String {
    serde_json::json!({ "ok": false, "error": msg }).to_string()
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("main");
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    fs::write(&tmp, data).map_err(|e| format!("write temp failed: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("rename failed: {e}")
    })
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLiveZoneId(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) -> jint {
    pokexy_live::live_zone_id()
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLiveHudJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_live::live_hud_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLivePlayerPose(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    out: JFloatArray<'_>,
) -> jboolean {
    if out.is_null() {
        return 0;
    }
    let Some(vals) = pokexy_live::live_player_pose_fast() else {
        return 0;
    };
    if env.set_float_array_region(&out, 0, &vals).is_err() {
        return 0;
    }
    1
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLiveNpcPoses(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    expected_zone_id: jint,
    out: JFloatArray<'_>,
) -> jint {
    if out.is_null() {
        return 0;
    }
    let Ok(out_len) = env.get_array_length(&out) else {
        return 0;
    };
    let max_floats = usize::try_from(out_len).unwrap_or(0).min(128 * 6);
    if max_floats < 6 {
        return 0;
    }
    let mut tmp = [0.0f32; 128 * 6];
    let n = pokexy_live::live_field_npcs_fast(expected_zone_id, &mut tmp[..max_floats]);
    if n > 0 && env.set_float_array_region(&out, 0, &tmp[..n * 6]).is_err() {
        return 0;
    }
    n as jint
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLiveWildPoses(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    expected_zone_id: jint,
    out: JFloatArray<'_>,
) -> jint {
    if out.is_null() {
        return 0;
    }
    let Ok(out_len) = env.get_array_length(&out) else {
        return 0;
    };
    let max_floats = usize::try_from(out_len).unwrap_or(0).min(16 * 5);
    if max_floats < 5 {
        return 0;
    }
    let mut tmp = [0.0f32; 16 * 5];
    let n = crate::pokexy_wild::live_wild_poses_fast(expected_zone_id, &mut tmp[..max_floats]);
    if n > 0 && env.set_float_array_region(&out, 0, &tmp[..n * 5]).is_err() {
        return 0;
    }
    n as jint
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLiveEventFlags(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    out: jni::objects::JByteArray<'_>,
) -> jboolean {
    if out.is_null() {
        return 0;
    }
    let Ok(out_len) = env.get_array_length(&out) else {
        return 0;
    };
    if (out_len as usize) < pokexy_live::EVENT_FLAGS_LEN {
        return 0;
    }
    let mut buf = [0u8; pokexy_live::EVENT_FLAGS_LEN];
    if !pokexy_live::live_event_flags_fast(&mut buf) {
        return 0;
    }
    let signed: [i8; pokexy_live::EVENT_FLAGS_LEN] = std::array::from_fn(|i| buf[i] as i8);
    if env.set_byte_array_region(&out, 0, &signed).is_err() {
        return 0;
    }
    1
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeMoveEffectiveness(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    move_type: jint,
    def_type1: jint,
    def_type2: jint,
    def_ability: jint,
    inverse: jboolean,
) -> jfloat {
    let atk = u8::try_from(move_type).unwrap_or(0);
    let d1 = u8::try_from(def_type1).unwrap_or(0);
    let d2 = u8::try_from(def_type2)
        .ok()
        .filter(|&v| (v as usize) < pokexy_types::TYPE_COUNT);
    let abl = u16::try_from(def_ability).unwrap_or(0);
    pokexy_types::defensive_multiplier(atk, d1, d2, abl, inverse != 0)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeMoveEffectivenessEx(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    move_type: jint,
    move_id: jint,
    atk_ability: jint,
    def_type1: jint,
    def_type2: jint,
    def_type3: jint,
    def_ability: jint,
    inverse: jboolean,
) -> jfloat {
    let atk = u8::try_from(move_type).unwrap_or(0);
    let mid = u16::try_from(move_id).unwrap_or(0);
    let a_abl = u16::try_from(atk_ability).unwrap_or(0);
    let d1 = u8::try_from(def_type1).unwrap_or(0);
    let d2 = u8::try_from(def_type2)
        .ok()
        .filter(|&v| (v as usize) < pokexy_types::TYPE_COUNT);
    let d3 = u8::try_from(def_type3)
        .ok()
        .filter(|&v| (v as usize) < pokexy_types::TYPE_COUNT);
    let d_abl = u16::try_from(def_ability).unwrap_or(0);
    pokexy_types::defensive_multiplier_ex(atk, mid, a_abl, d1, d2, d3, d_abl, inverse != 0)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeTypeMatchupJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    type1: jint,
    type2: jint,
    ability_id: jint,
    inverse: jboolean,
) -> jstring {
    let t1 = u8::try_from(type1).unwrap_or(0);
    let abl = u16::try_from(ability_id).unwrap_or(0);
    let json = pokexy_types::type_matchup_json(t1, type2, abl, inverse != 0);
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeInspectSaveJson(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    main_path: JString<'_>,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&main_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let raw = match fs::read(&path_str) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let json = match pokexy_save::inspect_save(&raw) {
        Ok(sum) => serde_json::to_string(&sum).unwrap_or_else(|e| error_json(&e.to_string())),
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

fn mutate_save(
    mut env: JNIEnv<'_>,
    main_path: JString<'_>,
    mode: jint,
    op: fn(&mut [u8], u8) -> Result<pokexy_save::SortReport, String>,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&main_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let path = Path::new(&path_str);
    let mut raw = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let m = u8::try_from(mode).unwrap_or(0);
    let json = match op(&mut raw, m) {
        Ok(report) => match write_atomic(path, &raw) {
            Ok(()) => serde_json::to_string(&report).unwrap_or_else(|e| error_json(&e.to_string())),
            Err(e) => error_json(&e),
        },
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSortBoxes(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    main_path: JString<'_>,
    mode: jint,
) -> jstring {
    mutate_save(env, main_path, mode, pokexy_save::sort_pc_boxes)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSortBag(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    main_path: JString<'_>,
    mode: jint,
) -> jstring {
    mutate_save(env, main_path, mode, pokexy_save::sort_bag)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeApplyRepel(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    item_id: jint,
) {
    if let Ok(id) = u16::try_from(item_id) {
        pokexy_live::request_apply_repel(id);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeDismissRepelPrompt(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_live::dismiss_repel_prompt();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeZoneMapJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_map::zone_map_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeRequestZoneMap(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    zone_id: jint,
) {
    pokexy_map::request_zone_map(zone_id);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeZoneMapImageArgb(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    expected_zone: jint,
    expected_ox: jint,
    expected_oy: jint,
) -> jintArray {
    let Some(img) = crate::pokexy_map_render::get_live_map_image() else {
        return std::ptr::null_mut();
    };
    if img.zone_id as jint != expected_zone
        || img.origin_x as jint != expected_ox
        || img.origin_y as jint != expected_oy
    {
        return std::ptr::null_mut();
    }
    let mut packed = Vec::with_capacity(2 + img.argb.len());
    packed.push(img.px_w as jint);
    packed.push(img.px_h as jint);
    for &px in img.argb.iter() {
        packed.push(px as jint);
    }
    let Ok(arr) = env.new_int_array(packed.len() as jint) else {
        return std::ptr::null_mut();
    };
    if env.set_int_array_region(&arr, 0, &packed).is_err() {
        return std::ptr::null_mut();
    }
    arr.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeNpcHeadIconArgb(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    model_id: jint,
) -> jintArray {
    let Some((w, h, px)) = crate::pokexy_npc_icons::get_npc_head_icon_argb(model_id) else {
        return std::ptr::null_mut();
    };
    let mut packed = Vec::with_capacity(2 + px.len());
    packed.push(w as jint);
    packed.push(h as jint);
    for p in px {
        packed.push(p as jint);
    }
    let Ok(arr) = env.new_int_array(packed.len() as jint) else {
        return std::ptr::null_mut();
    };
    if env.set_int_array_region(&arr, 0, &packed).is_err() {
        return std::ptr::null_mut();
    }
    arr.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLivePcBoxJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_pc::live_pc_box_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeRequestPcBox(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    box_index: jint,
) {
    if let Ok(idx) = usize::try_from(box_index) {
        pokexy_pc::request_box(idx);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePcSwapParty(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    party_slot: jint,
    box_index: jint,
    box_slot: jint,
) {
    if let (Ok(ps), Ok(bi), Ok(bs)) = (
        usize::try_from(party_slot),
        usize::try_from(box_index),
        usize::try_from(box_slot),
    ) {
        pokexy_pc::request_swap_party(ps, bi, bs);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePcMoveSlot(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    src_box: jint,
    src_slot: jint,
    dst_box: jint,
    dst_slot: jint,
) {
    if let (Ok(sb), Ok(ss), Ok(db), Ok(ds)) = (
        usize::try_from(src_box),
        usize::try_from(src_slot),
        usize::try_from(dst_box),
        usize::try_from(dst_slot),
    ) {
        pokexy_pc::request_move_slot(sb, ss, db, ds);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePcReleaseBoxSlot(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    box_index: jint,
    box_slot: jint,
) {
    if let (Ok(bi), Ok(bs)) = (usize::try_from(box_index), usize::try_from(box_slot)) {
        pokexy_pc::request_release_box_slot(bi, bs);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePcReleasePartySlot(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    party_slot: jint,
    active_box: jint,
) {
    if let (Ok(ps), Ok(ab)) = (usize::try_from(party_slot), usize::try_from(active_box)) {
        pokexy_pc::request_release_party_slot(ps, ab);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePcSort(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    scope_box: jint,
    active_box: jint,
    mode: jint,
) {
    let scope = if scope_box < 0 {
        None
    } else {
        Some(scope_box as usize)
    };
    pokexy_pc::request_sort_pc(
        scope,
        active_box.max(0) as usize,
        (mode.max(0).min(3)) as u8,
    );
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeUseFieldMove(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    move_id: jint,
) {
    if let Ok(id) = u16::try_from(move_id) {
        pokexy_field::request_field_move(id);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeRestoreFieldMove(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_field::request_restore_field_move();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeTeachTmHm(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    party_slot: jint,
    item_id: jint,
    replace_slot: jint,
) {
    if let (Ok(slot), Ok(id)) = (usize::try_from(party_slot), u16::try_from(item_id)) {
        pokexy_live::request_teach_tmhm(slot, id, replace_slot as i8);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeQuickThrowBall(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    item_id: jint,
) {
    if let Ok(id) = u16::try_from(item_id) {
        pokexy_field::request_throw_pokeball(id);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeRequestBattleItem(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    item_id: jint,
    target_slot: jint,
    move_slot: jint,
) {
    if let (Ok(id), Ok(t), Ok(m)) = (
        u16::try_from(item_id),
        u8::try_from(target_slot),
        u8::try_from(move_slot),
    ) {
        pokexy_field::request_battle_item(id, t, m);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeRequestBattleMoveTarget(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    slot: jint,
    want_mega: jboolean,
    target_pos: jint,
) {
    if let (Ok(s), Ok(p)) = (u8::try_from(slot), u8::try_from(target_pos)) {
        pokexy_field::request_battle_move_target(s, want_mega != 0, p);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeUiStateBits(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) -> jint {
    crate::one_screen::ui_state_bits() as jint
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSetRawBottomScreen(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    show: jboolean,
) {
    crate::one_screen::request_raw_bottom(show != 0);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeUiAction(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    action_code: jint,
) {
    if let Ok(code) = u32::try_from(action_code) {
        pokexy_field::request_ui_action(code);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeTownMapState(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jintArray {
    let st = crate::one_screen::town_map_state();
    let Ok(arr) = env.new_int_array(st.len() as jint) else {
        return std::ptr::null_mut();
    };
    if env.set_int_array_region(&arr, 0, &st).is_err() {
        return std::ptr::null_mut();
    }
    arr.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeBottomTouchTap(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    x: jint,
    y: jint,
) {
    if let (Ok(tx), Ok(ty)) = (u16::try_from(x), u16::try_from(y)) {
        if tx < 320 && ty < 240 {
            pokexy_field::request_bottom_touch_tap(tx, ty);
        }
    }
}

fn return_sprite_argb(
    env: JNIEnv<'_>,
    decoded: Option<(u32, u32, Vec<u32>)>,
) -> jintArray {
    let Some((w, h, pixels)) = decoded else {
        return std::ptr::null_mut();
    };
    let mut packed = Vec::with_capacity(2 + pixels.len());
    packed.push(w as jint);
    packed.push(h as jint);
    for px in pixels {
        packed.push(px as jint);
    }
    let Ok(arr) = env.new_int_array(packed.len() as jint) else {
        return std::ptr::null_mut();
    };
    if env.set_int_array_region(&arr, 0, &packed).is_err() {
        return std::ptr::null_mut();
    }
    arr.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePokemonSpriteArgb(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    species_id: jint,
) -> jintArray {
    let decoded = u16::try_from(species_id)
        .ok()
        .and_then(pokexy_sprites::decode_pokemon_icon_argb);
    return_sprite_argb(env, decoded)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePokemonModelArgb(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    species_id: jint,
    form: jint,
    female: jboolean,
    shiny: jboolean,
    size_px: jint,
    yaw_deg: jint,
    anim_tick: jint,
) -> jintArray {
    let decoded = u16::try_from(species_id).ok().and_then(|sp| {
        let f = u8::try_from(form.max(0)).unwrap_or(0);
        let sz = u32::try_from(size_px.max(32)).unwrap_or(160);
        let tick = u32::try_from(anim_tick.max(0)).unwrap_or(0);
        crate::pokexy_model_render::render_pokemon_model_argb_with_gender(
            sp,
            f,
            female != 0,
            shiny != 0,
            sz,
            yaw_deg as f32,
            tick,
        )
    });
    return_sprite_argb(env, decoded)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeTrainerPortraitArgb(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    fashion_json: JString<'_>,
    width_px: jint,
    height_px: jint,
    yaw_deg: jint,
) -> jintArray {
    let raw_json: String = env.get_string(&fashion_json).map(Into::into).unwrap_or_default();
    let trimmed = raw_json.trim();
    let fields = if !trimmed.is_empty() && trimmed != "{}" {
        serde_json::from_str::<pokexy_fashion::FashionFields>(trimmed)
            .ok()
            .or_else(pokexy_fashion::live_fields)
            .unwrap_or_default()
    } else {
        pokexy_fashion::live_fields().unwrap_or_default()
    };
    let w = u32::try_from(width_px.max(48)).unwrap_or(220);
    let h = u32::try_from(height_px.max(48)).unwrap_or(260);
    let decoded = crate::pokexy_trainer_render::render_trainer_portrait_argb(
        &fields,
        w,
        h,
        yaw_deg as f32,
    );
    return_sprite_argb(env, decoded)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePokemonCryWav(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    species_id: jint,
    form: jint,
) -> jbyteArray {
    let decoded = u16::try_from(species_id).ok().and_then(|sp| {
        let f = u8::try_from(form.max(0)).unwrap_or(0);
        pokexy_cry::decode_pokemon_cry_wav(sp, f)
    });
    match decoded {
        Some(wav) => env
            .byte_array_from_slice(&wav)
            .map_or(std::ptr::null_mut(), |a| a.into_raw()),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeItemSpriteArgb(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    item_id: jint,
) -> jintArray {
    let decoded = u16::try_from(item_id)
        .ok()
        .and_then(pokexy_sprites::decode_item_icon_argb);
    return_sprite_argb(env, decoded)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLiveBagJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_live::live_bag_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeRequestLiveBag(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_live::request_live_bag();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSwapPartySlots(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    slot_a: jint,
    slot_b: jint,
) {
    if let (Ok(a), Ok(b)) = (usize::try_from(slot_a), usize::try_from(slot_b)) {
        pokexy_live::request_swap_party(a, b);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeQuickHealParty(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    party_slot: jint,
) {
    if let Ok(slot) = usize::try_from(party_slot) {
        pokexy_live::request_quick_heal(slot);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeUseBagItem(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    pouch_idx: jint,
    item_id: jint,
    party_slot: jint,
) {
    if let (Ok(p), Ok(id), Ok(slot)) = (
        u8::try_from(pouch_idx),
        u16::try_from(item_id),
        usize::try_from(party_slot),
    ) {
        pokexy_live::request_use_bag_item(p, id, slot);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSetPartyHeldItem(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    party_slot: jint,
    item_id: jint,
) {
    if let (Ok(slot), Ok(id)) = (usize::try_from(party_slot), u16::try_from(item_id)) {
        pokexy_live::request_set_held_item(slot, id);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativePinBagItem(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    pouch_idx: jint,
    item_id: jint,
) {
    if let (Ok(p), Ok(id)) = (u8::try_from(pouch_idx), u16::try_from(item_id)) {
        pokexy_live::request_pin_bag_item(p, id);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSetKeyItemRegistered(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    item_id: jint,
    register: jboolean,
) {
    if let Ok(id) = u16::try_from(item_id) {
        if id > 0 {
            pokexy_live::request_set_registered_key_item(id, register != 0);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeUseKeyItem(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    item_id: jint,
) {
    if let Ok(id) = u16::try_from(item_id) {
        if id > 0 {
            pokexy_field::request_use_key_item(id);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSortBagPouch(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    pouch_idx: jint,
) {
    if let Ok(p) = u8::try_from(pouch_idx) {
        pokexy_live::request_sort_bag_pouch(p);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSetLiveGameConfig(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    raw_bits: jint,
) {
    pokexy_live::request_set_game_config(raw_bits as u32);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSetLiveAudioMute(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    muted: jboolean,
) {
    pokexy_live::set_live_audio_mute(muted != 0);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeLiveFashionJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_fashion::live_fashion_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeRequestLiveFashion(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_fashion::request_live_fashion();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeApplyLiveFashion(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    fields_json: JString<'_>,
) {
    if let Ok(raw_json) = env.get_string(&fields_json).map(String::from) {
        if let Ok(fields) = serde_json::from_str::<pokexy_fashion::FashionFields>(&raw_json) {
            pokexy_fashion::request_apply_live_fashion(fields);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeInspectSaveFashion(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    main_path: JString<'_>,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&main_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let raw = match fs::read(&path_str) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let json = match pokexy_fashion::inspect_save_fashion(&raw) {
        Ok(snap) => serde_json::to_string(&snap).unwrap_or_else(|e| error_json(&e.to_string())),
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeApplySaveFashion(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    main_path: JString<'_>,
    fields_json: JString<'_>,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&main_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let Ok(json_str): Result<String, _> = env.get_string(&fields_json).map(Into::into) else {
        return return_json(env, &error_json("invalid outfit payload"));
    };
    let fields: pokexy_fashion::FashionFields = match serde_json::from_str(&json_str) {
        Ok(f) => f,
        Err(e) => return return_json(env, &error_json(&format!("Invalid outfit JSON: {e}"))),
    };
    let path = Path::new(&path_str);
    let mut raw = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let json = match pokexy_fashion::apply_save_fashion(&mut raw, &fields) {
        Ok(()) => match write_atomic(path, &raw) {
            Ok(()) => serde_json::json!({ "ok": true, "message": "Saved custom outfit cleanly!" })
                .to_string(),
            Err(e) => error_json(&e),
        },
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeUnlockBoutiqueClothes(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    main_path: JString<'_>,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&main_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let path = Path::new(&path_str);
    let mut raw = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let json = match pokexy_fashion::unlock_all_boutique_clothes(&mut raw) {
        Ok(()) => match write_atomic(path, &raw) {
            Ok(()) => serde_json::json!({
                "ok": true,
                "message": "Unlocked all Kalos Boutique clothing & accessories!"
            })
            .to_string(),
            Err(e) => error_json(&e),
        },
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeCustomAssetsStatusJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_custom_boy::status_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeGrantSkateboardLive(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_live::request_grant_skateboard();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeImportSmWalkPackFd(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    fd: jint,
    files_dir: JString<'_>,
) -> jstring {
    let Ok(dir_str): Result<String, _> = env.get_string(&files_dir).map(Into::into) else {
        return return_json(env, &error_json("invalid filesDir path"));
    };
    let cache_path = pokexy_sm_anim::default_cache_path(Path::new(&dir_str));
    let json = match pokexy_sm_anim::import_sm_walk_pack_from_fd(fd, &cache_path) {
        Ok(sum) => serde_json::to_string(&sum).unwrap_or_else(|e| error_json(&e.to_string())),
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZFashionDialog_nativeSmWalkPackStatusJson(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    files_dir: JString<'_>,
) -> jstring {
    let Ok(dir_str): Result<String, _> = env.get_string(&files_dir).map(Into::into) else {
        return return_json(env, &error_json("invalid filesDir path"));
    };
    let cache_path = pokexy_sm_anim::default_cache_path(Path::new(&dir_str));
    return_json(env, &pokexy_sm_anim::status_json(&cache_path))
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeStrInputStateJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_strinput_hook::strinput_state_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeStrInputConfirm(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    text: JString<'_>,
) {
    let val: String = env.get_string(&text).map(Into::into).unwrap_or_default();
    pokexy_strinput_hook::request_strinput_confirm(val);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeStrInputCancel(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_strinput_hook::request_strinput_cancel();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeIntroStateJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_intro_hook::intro_state_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeLangSelectConfirm(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    lang_id: jint,
) {
    pokexy_intro_hook::request_lang_select(lang_id.max(0) as u32);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeIntroGender(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    gender: jint,
    confirm: jboolean,
) {
    pokexy_intro_hook::request_intro_gender(gender.max(0) as u32, confirm != 0);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeIntroSkin(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    skin: jint,
    confirm: jboolean,
) {
    pokexy_intro_hook::request_intro_skin(skin.max(0) as u32, confirm != 0);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeIntroBack(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_intro_hook::request_intro_back();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeStarterSelectConfirm(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    idx: jint,
) {
    pokexy_intro_hook::request_starter_select(idx.max(0) as u32);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeFacilityStateJson(
    env: JNIEnv<'_>,
    _: JObject<'_>,
) -> jstring {
    return_json(env, &pokexy_facility_hook::facility_state_json())
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeWazaOboeForget(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    slot: jint,
) {
    pokexy_facility_hook::request_waza_oboe_forget(slot.max(0) as u32);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeWazaOboeCancel(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_facility_hook::request_waza_oboe_cancel();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeWazaOmoidashiSelect(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    move_id: jint,
) {
    pokexy_facility_hook::request_waza_omoidashi_select(move_id.max(0) as u32);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeWazaOmoidashiCancel(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_facility_hook::request_waza_omoidashi_cancel();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeBattlePartySelect(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    choice: jint,
) {
    pokexy_facility_hook::request_battle_party_select(choice.max(0) as u32);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeGrantMegaStonesLive(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    mode: jint,
) {
    pokexy_live::request_grant_mega_stones(mode.clamp(1, 2) as u8);
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeGrantMegaStonesSave(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    save_path: JString<'_>,
    include_all: jni::sys::jboolean,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&save_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let path = Path::new(&path_str);
    let mut raw = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let json = match pokexy_save::grant_mega_stones_in_save(&mut raw, None, include_all != 0) {
        Ok(added) => match write_atomic(path, &raw) {
            Ok(()) => serde_json::json!({
                "ok": true,
                "added": added,
                "message": if added > 0 {
                    format!("Added {added} missing Mega Stone(s) to your main save!")
                } else {
                    "All requested Mega Stones are already in your Bag!".to_owned()
                }
            })
            .to_string(),
            Err(e) => error_json(&e),
        },
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeUnlockFriendSafariSave(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    save_path: JString<'_>,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&save_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let path = Path::new(&path_str);
    let mut raw = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let json = match pokexy_save::unlock_friend_safari_slots_in_save(&mut raw) {
        Ok(updated) => match write_atomic(path, &raw) {
            Ok(()) => serde_json::json!({
                "ok": true,
                "updated": updated,
                "message": if updated > 0 {
                    format!("Unlocked {updated} offline Friend Safari slots (with 3rd slots active)!")
                } else {
                    "All 18+ Friend Safari slots are already unlocked!".to_owned()
                }
            })
            .to_string(),
            Err(e) => error_json(&e),
        },
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSyncPcToPokedexLive(
    _: JNIEnv<'_>,
    _: JObject<'_>,
) {
    pokexy_live::request_sync_pokedex_from_pc();
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeSyncPcToPokedexSave(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    save_path: JString<'_>,
) -> jstring {
    let Ok(path_str): Result<String, _> = env.get_string(&save_path).map(Into::into) else {
        return return_json(env, &error_json("invalid save path"));
    };
    let path = Path::new(&path_str);
    let mut raw = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return return_json(env, &error_json(&format!("Cannot read main save: {e}"))),
    };
    let json = match pokexy_save::sync_pc_and_party_to_zukan(&mut raw) {
        Ok(added) => match write_atomic(path, &raw) {
            Ok(()) => serde_json::json!({
                "ok": true,
                "added": added,
                "message": if added > 0 {
                    format!("Registered {added} PC/Party Pokémon as Caught in native Pokédex!")
                } else {
                    "All PC Box & Party Pokémon are already marked Caught in your save.".to_owned()
                }
            })
            .to_string(),
            Err(e) => error_json(&e),
        },
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeHookTrackerJson(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    files_dir: JString<'_>,
) -> jstring {
    let Ok(dir_str): Result<String, _> = env.get_string(&files_dir).map(Into::into) else {
        return return_json(env, &error_json("invalid filesDir path"));
    };
    return_json(env, &pokexy_hook_verify::load_tracker_json(Path::new(&dir_str)))
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeHookTrackerMarkdown(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    files_dir: JString<'_>,
) -> jstring {
    let Ok(dir_str): Result<String, _> = env.get_string(&files_dir).map(Into::into) else {
        return return_json(env, "# Pokémon Z — Hook Input Verification Report\n\n_Error: invalid filesDir path._\n");
    };
    return_json(
        env,
        &pokexy_hook_verify::render_tracker_markdown(Path::new(&dir_str)),
    )
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_PokeZCompanion_nativeResetHookTracker(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    files_dir: JString<'_>,
) -> jstring {
    let Ok(dir_str): Result<String, _> = env.get_string(&files_dir).map(Into::into) else {
        return return_json(env, &error_json("invalid filesDir path"));
    };
    let json = match pokexy_hook_verify::reset_persisted_tracker(Path::new(&dir_str)) {
        Ok(()) => serde_json::json!({ "ok": true }).to_string(),
        Err(e) => error_json(&e),
    };
    return_json(env, &json)
}
