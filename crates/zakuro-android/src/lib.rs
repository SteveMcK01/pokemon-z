//! NativeActivity frontend. Java owns import and launch; this crate owns the runtime.
#[cfg(target_os = "android")]
mod audio;
// The desktop frontend's managed queue and time stretcher, shared by path (no cpal in it).
#[cfg(any(target_os = "android", test))]
#[allow(dead_code)] // hold and clear are the desktop's
#[path = "../../zakuro/src/audio/queue.rs"]
mod audio_queue;
#[cfg(target_os = "android")]
mod bridge;
#[cfg(target_os = "android")]
mod builder;
#[cfg(target_os = "android")]
mod companion_jni;
#[cfg(target_os = "android")]
mod crash;
#[cfg(any(target_os = "android", test))]
mod driver;
#[cfg(any(target_os = "android", test))]
mod garc;
#[cfg(any(target_os = "android", test))]
mod geometry;
#[cfg(any(target_os = "android", test))]
mod input;
#[cfg(any(target_os = "android", test))]
mod one_screen;
#[cfg(target_os = "android")]
mod platform;
#[cfg(any(target_os = "android", test))]
mod pokexy_anim;
#[cfg(any(target_os = "android", test))]
mod pokexy_battle_hook;
#[cfg(any(target_os = "android", test))]
mod pokexy_bch;
#[cfg(any(target_os = "android", test))]
mod pokexy_config;
#[cfg(any(target_os = "android", test))]
mod pokexy_cry;
#[cfg(any(target_os = "android", test))]
mod pokexy_custom_boy;
#[cfg(any(target_os = "android", test))]
mod pokexy_dex;
#[cfg(any(target_os = "android", test))]
mod pokexy_facility_hook;
#[cfg(any(target_os = "android", test))]
mod pokexy_fashion;
#[cfg(any(target_os = "android", test))]
mod pokexy_field_hook;
#[cfg(any(target_os = "android", test))]
mod pokexy_field;
#[cfg(any(target_os = "android", test))]
mod pokexy_follower;
#[cfg(any(target_os = "android", test))]
mod pokexy_hook_verify;
#[cfg(any(target_os = "android", test))]
mod pokexy_intro_hook;
#[cfg(any(target_os = "android", test))]
mod pokexy_live;
#[cfg(any(target_os = "android", test))]
mod pokexy_map;
#[cfg(any(target_os = "android", test))]
pub mod pokexy_map_render;
#[cfg(any(target_os = "android", test))]
mod pokexy_model_render;
#[cfg(any(target_os = "android", test))]
mod pokexy_models;
#[cfg(any(target_os = "android", test))]
mod pokexy_npc_icons;
#[cfg(any(target_os = "android", test))]
mod pokexy_patches;
#[cfg(any(target_os = "android", test))]
mod pokexy_pc;
#[cfg(any(target_os = "android", test))]
mod pokexy_qol;
#[cfg(any(target_os = "android", test))]
mod pokexy_save;
#[cfg(any(target_os = "android", test))]
mod pokexy_sfx;
#[cfg(any(target_os = "android", test))]
mod pokexy_sm_anim;
#[cfg(any(target_os = "android", test))]
mod pokexy_sprites;
#[cfg(any(target_os = "android", test))]
mod pokexy_strinput_hook;
#[cfg(any(target_os = "android", test))]
mod pokexy_text;
#[cfg(any(target_os = "android", test))]
pub mod pokexy_trainer_render;
#[cfg(any(target_os = "android", test))]
mod pokexy_types;
#[cfg(any(target_os = "android", test))]
mod pokexy_wild;
#[cfg(any(target_os = "android", test))]
mod pacing;
#[cfg(any(target_os = "android", test))]
mod presentation;
#[cfg(any(target_os = "android", test))]
mod addons;
#[cfg(any(target_os = "android", test))]
mod camera;
#[cfg(any(target_os = "android", test))]
mod room;
#[cfg(target_os = "android")]
mod runtime;
#[cfg(any(target_os = "android", test))]
mod shot;
#[cfg(target_os = "android")]
mod sensors;
pub mod settings;
#[cfg(any(target_os = "android", test))]
mod storage;
#[cfg(any(target_os = "android", test))]
mod touch_controls;
mod transform;

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: android_activity::AndroidApp) {
    platform::init_log();
    crash::install();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runtime::run(&app)));
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            if platform::report_error(&app, &error) {
                platform::wait_for_destroy(&app);
                return;
            }
        }
        Err(payload) => {
            let detail = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("unknown native panic");
            if platform::report_error(&app, &format!("The native runtime stopped: {detail}")) {
                platform::wait_for_destroy(&app);
                return;
            }
        }
    }
    platform::finish(&app);
}
