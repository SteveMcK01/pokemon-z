//! Java calls only enqueue commands and input. The emulator stays on android_main.
use android_activity::{AndroidApp, AndroidAppWaker};
use jni::{
    objects::{JObject, JString},
    sys::{jboolean, jfloat, jint, jstring},
    JNIEnv,
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

#[derive(Clone, Copy)]
pub enum Command {
    Pause,
    Resume,
    Restart,
    /// Slot 0 is the quick state; 1 to 9 are the numbered slots.
    Save(u8),
    Load(u8),
    Recalibrate,
    Swap,
    Exit,
    /// local wireless from the pause menu (nightly): leave the room, or join or host it again.
    LeaveRoom,
    JoinRoom,
    /// the cheat file changed from the in-game settings: read it again, as the desktop's Reload cheats.
    ReloadCheats,
    /// the Cycle layout hotkey: next screen layout for this session, not saved.
    CycleLayout,
    /// the Screenshot button: both screens as one picture, handed to Game to store.
    Screenshot,
    /// Soft pause for custom in-game overlays (Bag, Party, Companion, Wardrobe): keeps 1x BGM alive.
    SoftPause,
    /// Resume from SoftPause back to normal overworld/battle play.
    SoftResume,
}
use crate::input::VirtualInput;
struct State {
    commands: VecDeque<Command>,
    input: VirtualInput,
    waker: Option<AndroidAppWaker>,
    second_window: Option<ndk::native_window::NativeWindow>,
    second_changed: bool,
    second_touch: Option<(f32, f32, u32, u32)>,
    safe_insets: [i32; 4],
    /// the software keyboard's text and the button pressed, once typed.
    keyboard: Option<(String, usize)>,
}
static STATE: Mutex<State> = Mutex::new(State {
    commands: VecDeque::new(),
    input: VirtualInput {
        buttons: 0,
        touch: None,
        sticks: [None; 2],
        keys: std::collections::BTreeSet::new(),
    },
    waker: None,
    second_window: None,
    second_changed: false,
    second_touch: None,
    safe_insets: [0; 4],
    keyboard: None,
});

static SOFT_PAUSE_PENDING: AtomicBool = AtomicBool::new(false);

pub fn soft_pause_pending() -> bool {
    SOFT_PAUSE_PENDING.load(Ordering::Acquire)
}

fn enqueue_command(command: Command) {
    match command {
        Command::SoftPause => SOFT_PAUSE_PENDING.store(true, Ordering::Release),
        Command::SoftResume | Command::Pause | Command::Resume | Command::Exit => {
            SOFT_PAUSE_PENDING.store(false, Ordering::Release);
        }
        _ => {}
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.commands.len() >= 32 {
        state.commands.pop_front();
    }
    state.commands.push_back(command);
    if let Some(waker) = &state.waker {
        waker.wake();
    }
}

pub struct Session;
impl Session {
    pub fn start(app: &AndroidApp) -> Self {
        SOFT_PAUSE_PENDING.store(false, Ordering::Release);
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        state.commands.clear();
        state.input = VirtualInput::default();
        state.waker = Some(app.create_waker());
        state.keyboard = None;
        Self
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        SOFT_PAUSE_PENDING.store(false, Ordering::Release);
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        state.waker = None;
        state.second_window = None;
        state.second_changed = false;
        state.second_touch = None;
        state.input = VirtualInput::default();
        state.commands.clear();
    }
}
pub fn pending() -> Vec<Command> {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .commands
        .drain(..)
        .collect()
}
pub fn input() -> VirtualInput {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .input
        .clone()
}
pub fn clear_input() {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.input = VirtualInput::default();
    state.second_touch = None;
}

/// what the pause menu's room dialog shows, kept current by the runtime (room::status).
static ROOM_STATUS: Mutex<String> = Mutex::new(String::new());
pub fn set_room_status(text: String) {
    *ROOM_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = text;
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeRoomStatus(env: JNIEnv<'_>, _: JObject<'_>) -> jstring {
    let text = ROOM_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(text).map_or(std::ptr::null_mut(), |text| text.into_raw())
}
/// the software keyboard's answer, once the dialog closed.
pub fn keyboard_answer() -> Option<(String, usize)> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).keyboard.take()
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeKeyboard(
    mut env: JNIEnv<'_>,
    _: JObject<'_>,
    text: JString<'_>,
    button: jint,
) {
    let text: String = env.get_string(&text).map(Into::into).unwrap_or_default();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.keyboard = Some((text, button.max(0) as usize));
    if let Some(waker) = &state.waker {
        waker.wake();
    }
}

/// Low 4 bits are the command id, the rest is the save-state slot (0 for plain SAVE/LOAD).
fn decode(command: i32) -> Option<Command> {
    let slot = u8::try_from(command >> 4).ok().filter(|slot| *slot <= 9)?;
    Some(match command & 15 {
        0 => Command::Pause,
        1 => Command::Save(slot),
        2 => Command::Load(slot),
        3 => Command::Restart,
        4 => Command::Recalibrate,
        5 => Command::Swap,
        6 => Command::Resume,
        7 => Command::Exit,
        8 => Command::LeaveRoom,
        9 => Command::JoinRoom,
        10 => Command::ReloadCheats,
        11 => Command::CycleLayout,
        12 => Command::Screenshot,
        13 => Command::SoftPause,
        14 => Command::SoftResume,
        _ => return None,
    })
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeCommand(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    command: jint,
) {
    let Some(command) = decode(command) else {
        return;
    };
    enqueue_command(command);
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeTouch(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    mask: jint,
    x: jfloat,
    y: jfloat,
) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.input.buttons = mask as u32 & 0xCFFF;
    state.input.touch =
        (x.is_finite() && y.is_finite() && (0.0..320.0).contains(&x) && (0.0..240.0).contains(&y))
            .then_some((x as u16, y as u16));
    if let Some(waker) = &state.waker {
        waker.wake();
    }
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeStick(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    stick: jint,
    x: jfloat,
    y: jfloat,
) {
    if !(0..2).contains(&stick) {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.input.sticks[stick as usize] =
        (x.is_finite() && y.is_finite()).then_some([x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)]);
    if let Some(waker) = &state.waker {
        waker.wake();
    }
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeButton(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    code: jint,
    pressed: jboolean,
) {
    if !(0..=1024).contains(&code) {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if pressed != 0 {
        state.input.keys.insert(code);
    } else {
        state.input.keys.remove(&code);
    }
    if let Some(waker) = &state.waker {
        waker.wake();
    }
}

/// Replacing a surface retains an ANativeWindow reference until android_main consumes it.
pub fn second_surface() -> Option<Option<ndk::native_window::NativeWindow>> {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !state.second_changed {
        return None;
    }
    state.second_changed = false;
    Some(state.second_window.take())
}
pub fn second_touch() -> Option<(f32, f32, u32, u32)> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).second_touch
}
pub fn safe_rect(ww: f32, wh: f32) -> [f32; 4] {
    let [l, t, r, b] = STATE.lock().unwrap_or_else(|e| e.into_inner()).safe_insets;
    let sx = (l.max(0) as f32).min((ww - 1.0).max(0.0));
    let sy = (t.max(0) as f32).min((wh - 1.0).max(0.0));
    let sw = (ww - sx - r.max(0) as f32).max(1.0);
    let sh = (wh - sy - b.max(0) as f32).max(1.0);
    [sx, sy, sw, sh]
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeSafeInsets(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    left: jint,
    top: jint,
    right: jint,
    bottom: jint,
) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.safe_insets = [left.max(0), top.max(0), right.max(0), bottom.max(0)];
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeSecondSurface(
    env: JNIEnv<'_>,
    _: JObject<'_>,
    surface: JObject<'_>,
) {
    let window = if surface.is_null() {
        None
    } else {
        unsafe {
            ndk::native_window::NativeWindow::from_surface(
                env.get_native_interface().cast(),
                surface.as_raw().cast(),
            )
        }
    };
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.second_window = window;
    state.second_changed = true;
    state.second_touch = None;
    if let Some(waker) = &state.waker {
        waker.wake();
    }
}
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeSecondTouch(
    _: JNIEnv<'_>,
    _: JObject<'_>,
    pressed: jboolean,
    x: jfloat,
    y: jfloat,
    width: jint,
    height: jint,
) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.second_touch = (pressed != 0
        && x.is_finite()
        && y.is_finite()
        && width > 0
        && height > 0)
        .then_some((x, y, width.max(0) as u32, height.max(0) as u32));
    if let Some(waker) = &state.waker {
        waker.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_ids_carry_the_state_slot() {
        assert!(matches!(decode(1), Some(Command::Save(0))));
        assert!(matches!(decode(2), Some(Command::Load(0))));
        assert!(matches!(decode(1 | 3 << 4), Some(Command::Save(3))));
        assert!(matches!(decode(2 | 9 << 4), Some(Command::Load(9))));
        assert!(decode(1 | 10 << 4).is_none() && decode(15).is_none() && decode(-1).is_none());
        assert!(matches!(decode(11), Some(Command::CycleLayout)));
        assert!(matches!(decode(12), Some(Command::Screenshot)));
        assert!(matches!(decode(13), Some(Command::SoftPause)));
        assert!(matches!(decode(14), Some(Command::SoftResume)));
        assert!(matches!(decode(8), Some(Command::LeaveRoom)) && matches!(decode(9), Some(Command::JoinRoom)));
        assert!(matches!(decode(7), Some(Command::Exit)));
    }

    #[test]
    fn soft_pause_pending_tracks_queued_commands() {
        enqueue_command(Command::SoftPause);
        assert!(soft_pause_pending());
        enqueue_command(Command::SoftResume);
        assert!(!soft_pause_pending());
        enqueue_command(Command::SoftPause);
        assert!(soft_pause_pending());
        enqueue_command(Command::Pause);
        assert!(!soft_pause_pending());
        enqueue_command(Command::SoftPause);
        assert!(soft_pause_pending());
        enqueue_command(Command::Resume);
        assert!(!soft_pause_pending());
        enqueue_command(Command::SoftPause);
        assert!(soft_pause_pending());
        enqueue_command(Command::Exit);
        assert!(!soft_pause_pending());
        let _ = pending();
    }
}
