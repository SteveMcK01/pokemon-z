//! Native POSIX signal + Rust panic crash logger for Android arm64-v8a.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

use jni::objects::{JClass, JString};
use jni::JNIEnv;

const ALT_STACK_SIZE: usize = 64 * 1024;
const MAX_PATH_BYTES: usize = 512;

static INSTALLED: Once = Once::new();
static CRASHING: AtomicBool = AtomicBool::new(false);

static mut INTERNAL_LOG_PATH: [u8; MAX_PATH_BYTES] = [0; MAX_PATH_BYTES];
static mut INTERNAL_LOG_LEN: usize = 0;
static mut EXTERNAL_LOG_PATH: [u8; MAX_PATH_BYTES] = [0; MAX_PATH_BYTES];
static mut EXTERNAL_LOG_LEN: usize = 0;

unsafe fn store_path(buf: *mut u8, len_out: *mut usize, value: &str) {
    let bytes = value.as_bytes();
    let len = bytes.len().min(MAX_PATH_BYTES - 1);
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, len);
    *buf.add(len) = 0;
    *len_out = len;
}

unsafe fn write_fd_all(fd: libc::c_int, data: &[u8]) {
    let mut off = 0;
    while off < data.len() {
        let written = libc::write(fd, data.as_ptr().add(off).cast(), data.len() - off);
        if written <= 0 {
            break;
        }
        off += written as usize;
    }
}

struct StackBuf {
    data: [u8; 2048],
    len: usize,
}

impl StackBuf {
    const fn new() -> Self {
        Self {
            data: [0; 2048],
            len: 0,
        }
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        let avail = self.data.len().saturating_sub(self.len);
        let copy = bytes.len().min(avail);
        self.data[self.len..self.len + copy].copy_from_slice(&bytes[..copy]);
        self.len += copy;
    }

    fn push_str(&mut self, s: &str) {
        self.push_bytes(s.as_bytes());
    }

    fn push_u64_dec(&mut self, mut v: u64) {
        let mut tmp = [0u8; 20];
        let mut i = tmp.len();
        if v == 0 {
            self.push_bytes(b"0");
            return;
        }
        while v > 0 {
            i -= 1;
            tmp[i] = b'0' + (v % 10) as u8;
            v /= 10;
        }
        self.push_bytes(&tmp[i..]);
    }

    fn push_hex64(&mut self, v: u64) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        self.push_bytes(b"0x");
        let mut out = [0u8; 16];
        for i in 0..16 {
            let nibble = ((v >> ((15 - i) * 4)) & 0xf) as usize;
            out[i] = HEX[nibble];
        }
        self.push_bytes(&out);
    }
}

unsafe fn append_signal_log(path_ptr: *const u8, path_len: usize, msg: &[u8]) {
    if path_len == 0 {
        return;
    }
    let fd = libc::open(
        path_ptr.cast(),
        libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_CLOEXEC,
        0o644,
    );
    if fd >= 0 {
        write_fd_all(fd, msg);
        libc::close(fd);
    }
}

fn signal_name(sig: libc::c_int) -> &'static str {
    match sig {
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGBUS => "SIGBUS",
        libc::SIGABRT => "SIGABRT",
        libc::SIGILL => "SIGILL",
        libc::SIGFPE => "SIGFPE",
        _ => "SIGNAL",
    }
}

extern "C" fn signal_handler(
    sig: libc::c_int,
    info: *mut libc::siginfo_t,
    ctx: *mut libc::c_void,
) {
    if !CRASHING.swap(true, Ordering::SeqCst) {
        let mut buf = StackBuf::new();
        buf.push_str("\n=== NATIVE SIGNAL CRASH ===\nsignal=");
        buf.push_str(signal_name(sig));
        buf.push_str(" (");
        buf.push_u64_dec(sig as u64);
        buf.push_str(") pid=");
        unsafe {
            buf.push_u64_dec(libc::getpid() as u64);
            buf.push_str(" tid=");
            buf.push_u64_dec(libc::gettid() as u64);
            if !info.is_null() {
                buf.push_str(" si_code=");
                buf.push_u64_dec((*info).si_code as u64);
                buf.push_str(" si_addr=");
                buf.push_hex64((*info).si_addr() as usize as u64);
            }
            if !ctx.is_null() {
                let uc = &*(ctx as *const libc::ucontext_t);
                buf.push_str("\npc=");
                buf.push_hex64(uc.uc_mcontext.pc);
                buf.push_str(" sp=");
                buf.push_hex64(uc.uc_mcontext.sp);
                buf.push_str(" lr=");
                buf.push_hex64(uc.uc_mcontext.regs[30]);
                buf.push_str(" fault=");
                buf.push_hex64(uc.uc_mcontext.fault_address);
                buf.push_str(" pstate=");
                buf.push_hex64(uc.uc_mcontext.pstate);
            }
            buf.push_str("\n");
            let slice = &buf.data[..buf.len];
            append_signal_log(
                std::ptr::addr_of!(EXTERNAL_LOG_PATH).cast(),
                EXTERNAL_LOG_LEN,
                slice,
            );
            append_signal_log(
                std::ptr::addr_of!(INTERNAL_LOG_PATH).cast(),
                INTERNAL_LOG_LEN,
                slice,
            );
        }
    }
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

pub fn ensure_altstack() {
    unsafe {
        let mut current: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut current) == 0
            && (current.ss_flags & libc::SS_DISABLE) == 0
        {
            return;
        }
        let ptr = libc::mmap(
            std::ptr::null_mut(),
            ALT_STACK_SIZE,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if ptr == libc::MAP_FAILED {
            return;
        }
        let stack = libc::stack_t {
            ss_sp: ptr,
            ss_flags: 0,
            ss_size: ALT_STACK_SIZE,
        };
        let _ = libc::sigaltstack(&stack, std::ptr::null_mut());
    }
}

fn append_panic_log(path: &str, text: &str) {
    if path.is_empty() {
        return;
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(text.as_bytes());
    }
}

pub fn install() {
    ensure_altstack();
    INSTALLED.call_once(|| {
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = signal_handler as usize;
            action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESETHAND;
            libc::sigemptyset(&mut action.sa_mask);
            for sig in [
                libc::SIGSEGV,
                libc::SIGBUS,
                libc::SIGABRT,
                libc::SIGILL,
                libc::SIGFPE,
            ] {
                libc::sigaction(sig, &action, std::ptr::null_mut());
            }
        }
        std::panic::set_hook(Box::new(|info| {
            log::error!("{info}");
            let bt = std::backtrace::Backtrace::force_capture();
            let text = format!("\n=== NATIVE RUST PANIC ===\n{info}\n{bt}\n");
            unsafe {
                let ext = std::str::from_utf8(&EXTERNAL_LOG_PATH[..EXTERNAL_LOG_LEN]).unwrap_or("");
                let int = std::str::from_utf8(&INTERNAL_LOG_PATH[..INTERNAL_LOG_LEN]).unwrap_or("");
                append_panic_log(ext, &text);
                append_panic_log(int, &text);
            }
        }));
    });
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Diagnostics_nativeInitCrashLog(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    internal_path: JString<'_>,
    external_path: JString<'_>,
) {
    if let Ok(path) = env.get_string(&internal_path).map(String::from) {
        unsafe {
            store_path(
                std::ptr::addr_of_mut!(INTERNAL_LOG_PATH).cast(),
                std::ptr::addr_of_mut!(INTERNAL_LOG_LEN),
                &path,
            );
        }
    }
    if !external_path.is_null() {
        if let Ok(path) = env.get_string(&external_path).map(String::from) {
            unsafe {
                store_path(
                    std::ptr::addr_of_mut!(EXTERNAL_LOG_PATH).cast(),
                    std::ptr::addr_of_mut!(EXTERNAL_LOG_LEN),
                    &path,
                );
            }
        }
    }
    install();
}
