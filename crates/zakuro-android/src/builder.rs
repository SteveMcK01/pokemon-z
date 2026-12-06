//! On-device AOT ROM builder targeting upstream fearkov/3dsrecomp ABI (no fastmem).

use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use jni::objects::{JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use recomp3ds::build::Event;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Tier {
    Blocked,
    Warned,
    Fine,
}

struct Verdict {
    tier: Tier,
    why: String,
    jobs: usize,
}

const CORES: &[(u32, u32, Tier, bool)] = &[
    // Arm: A35, A53, A55, A510, A520, A32, A34, A65, A57, A72, A73
    (0x41, 0xd04, Tier::Blocked, false),
    (0x41, 0xd03, Tier::Blocked, false),
    (0x41, 0xd05, Tier::Blocked, false),
    (0x41, 0xd46, Tier::Blocked, false),
    (0x41, 0xd80, Tier::Blocked, false),
    (0x41, 0xd01, Tier::Blocked, false),
    (0x41, 0xd02, Tier::Blocked, false),
    (0x41, 0xd06, Tier::Blocked, false),
    (0x41, 0xd07, Tier::Blocked, false),
    (0x41, 0xd08, Tier::Blocked, false),
    (0x41, 0xd09, Tier::Blocked, false),
    // A75, A76, A77, A76AE, Neoverse N1
    (0x41, 0xd0a, Tier::Warned, false),
    (0x41, 0xd0b, Tier::Warned, true),
    (0x41, 0xd0d, Tier::Warned, true),
    (0x41, 0xd0e, Tier::Warned, true),
    (0x41, 0xd0c, Tier::Warned, true),
    // A78+, X-series, Neoverse V/N2
    (0x41, 0xd41, Tier::Fine, true),
    (0x41, 0xd42, Tier::Fine, true),
    (0x41, 0xd4b, Tier::Fine, true),
    (0x41, 0xd44, Tier::Fine, true),
    (0x41, 0xd47, Tier::Fine, true),
    (0x41, 0xd48, Tier::Fine, true),
    (0x41, 0xd4d, Tier::Fine, true),
    (0x41, 0xd4e, Tier::Fine, true),
    (0x41, 0xd81, Tier::Fine, true),
    (0x41, 0xd82, Tier::Fine, true),
    (0x41, 0xd87, Tier::Fine, true),
    (0x41, 0xd85, Tier::Fine, true),
    (0x41, 0xd40, Tier::Fine, true),
    (0x41, 0xd49, Tier::Fine, true),
    (0x41, 0xd4f, Tier::Fine, true),
    (0x41, 0xd84, Tier::Fine, true),
    (0x41, 0xd88, Tier::Fine, true),
    (0x41, 0xd89, Tier::Fine, true),
    (0x41, 0xd8a, Tier::Fine, true),
    (0x41, 0xd8e, Tier::Fine, true),
    // Qualcomm Kryo & Oryon
    (0x51, 0x205, Tier::Blocked, false),
    (0x51, 0x211, Tier::Blocked, false),
    (0x51, 0x800, Tier::Blocked, false),
    (0x51, 0x801, Tier::Blocked, false),
    (0x51, 0x803, Tier::Blocked, false),
    (0x51, 0x805, Tier::Blocked, false),
    (0x51, 0x802, Tier::Warned, false),
    (0x51, 0x804, Tier::Warned, true),
    (0x51, 0x001, Tier::Fine, true),
    (0x51, 0x002, Tier::Fine, true),
    (0x51, 0x003, Tier::Fine, true),
    (0x51, 0x004, Tier::Fine, true),
    (0x51, 0x005, Tier::Fine, true),
    // Samsung M1-M4
    (0x53, 0x001, Tier::Blocked, false),
    (0x53, 0x002, Tier::Warned, false),
    (0x53, 0x003, Tier::Warned, true),
    (0x53, 0x004, Tier::Warned, true),
];

const GIB_KIB: u64 = 1024 * 1024;

fn judge_phone(cpuinfo: &str, meminfo: &str) -> Verdict {
    let field = |block: &str, name: &str| -> Option<u32> {
        block.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            let value = value.trim();
            (key.trim() == name)
                .then(|| u32::from_str_radix(value.trim_start_matches("0x"), 16).ok())
                .flatten()
        })
    };
    let cores: Vec<Option<(Tier, bool)>> = cpuinfo
        .split("\n\n")
        .filter(|block| block.contains("CPU part"))
        .map(|block| {
            let (implementer, part) = (field(block, "CPU implementer")?, field(block, "CPU part")?);
            CORES
                .iter()
                .find(|core| core.0 == implementer && core.1 == part)
                .map(|core| (core.2, core.3))
        })
        .collect();
    let known = cores.iter().flatten().map(|core| core.0).max();
    let unknown_count = cores.iter().filter(|core| core.is_none()).count();
    let unknown = cores.is_empty() || unknown_count > 0;
    let total_cores = cores.len().max(
        std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1),
    );
    let kib = meminfo
        .lines()
        .find_map(|line| {
            line.strip_prefix("MemTotal:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0);
    let memory = if kib * 10 < 33 * GIB_KIB {
        Tier::Blocked
    } else if kib * 10 < 65 * GIB_KIB {
        Tier::Warned
    } else {
        Tier::Fine
    };
    let cpu = match known {
        Some(Tier::Fine) => Tier::Fine,
        None if unknown_count > 0 && total_cores >= 6 && memory == Tier::Fine => Tier::Fine,
        _ if unknown => Tier::Warned,
        Some(tier) => tier,
        None => Tier::Warned,
    };
    let arm = !cpuinfo.contains("vendor_id");
    let tier = if arm { cpu.min(memory) } else { Tier::Blocked };
    let gb = kib as f64 / GIB_KIB as f64;
    let why = if !arm {
        "building games needs an ARM64 processor".to_owned()
    } else if memory == Tier::Blocked {
        format!("this device has {gb:.1} GB RAM, building a ROM needs at least 4 GB")
    } else if cpu == Tier::Blocked {
        "this device's processor is too slow to compile a 3DS ROM".to_owned()
    } else if tier == Tier::Warned && memory == Tier::Warned {
        format!("with {gb:.1} GB RAM a large ROM may run out of memory or take a while")
    } else if tier == Tier::Warned && unknown && known != Some(Tier::Fine) {
        "this processor isn't in the benchmark table; building may take a while".to_owned()
    } else if tier == Tier::Warned {
        "compiling a large 3DS ROM on this device may take 20–40 minutes".to_owned()
    } else {
        String::new()
    };
    let big = cores.iter().flatten().filter(|core| core.1).count();
    let little = cores.iter().flatten().filter(|core| !core.1).count();
    let core_jobs = if big + little > 0 {
        big + little / 2 + unknown_count
    } else {
        total_cores
    };
    let cap = if total_cores >= 8 {
        6
    } else {
        total_cores.saturating_sub(1).max(1)
    };
    let ram_jobs = (kib * 2 / (3 * GIB_KIB)) as usize;
    let jobs = core_jobs.min(cap).min(ram_jobs).max(1);
    Verdict { tier, why, jobs }
}

fn jstr(env: JNIEnv<'_>, text: &str) -> jstring {
    env.new_string(text).map_or(std::ptr::null_mut(), JString::into_raw)
}

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Builder_nativeJudge(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
) -> jstring {
    let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
    let verdict = judge_phone(&read("/proc/cpuinfo"), &read("/proc/meminfo"));
    let tier = match verdict.tier {
        Tier::Blocked => "blocked",
        Tier::Warned => "warned",
        Tier::Fine => "fine",
    };
    jstr(env, &format!("{tier}\n{}\n{}", verdict.jobs, verdict.why))
}

#[derive(Clone)]
enum ExecMode {
    Direct { llvm_bin: PathBuf },
    Linker64 { clang_link: PathBuf, lld_link: PathBuf },
}

impl ExecMode {
    fn clang(&self) -> Command {
        match self {
            ExecMode::Direct { llvm_bin } => {
                let mut cmd = Command::new(llvm_bin);
                cmd.arg0("clang");
                cmd
            }
            ExecMode::Linker64 { clang_link, .. } => {
                let mut cmd = Command::new("/system/bin/linker64");
                cmd.arg(clang_link);
                cmd
            }
        }
    }

    fn lld(&self) -> Command {
        match self {
            ExecMode::Direct { llvm_bin } => {
                let mut cmd = Command::new(llvm_bin);
                cmd.arg0("ld.lld");
                cmd
            }
            ExecMode::Linker64 { lld_link, .. } => {
                let mut cmd = Command::new("/system/bin/linker64");
                cmd.arg(lld_link);
                cmd
            }
        }
    }

    fn label(&self) -> &'static str {
        match self {
            ExecMode::Direct { .. } => "direct",
            ExecMode::Linker64 { .. } => "linker64",
        }
    }
}

fn probe_exec_mode(llvm_bin: &Path, work: &Path) -> Result<ExecMode, String> {
    let direct = ExecMode::Direct {
        llvm_bin: llvm_bin.to_path_buf(),
    };
    if direct
        .clang()
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Ok(direct);
    }

    let bin_dir = work.join("bin");
    fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("could not create {}: {e}", bin_dir.display()))?;
    let clang_link = bin_dir.join("clang");
    let lld_link = bin_dir.join("ld.lld");
    let _ = fs::remove_file(&clang_link);
    let _ = fs::remove_file(&lld_link);
    symlink(llvm_bin, &clang_link)
        .map_err(|e| format!("could not symlink clang: {e}"))?;
    symlink(llvm_bin, &lld_link)
        .map_err(|e| format!("could not symlink ld.lld: {e}"))?;

    let linker = ExecMode::Linker64 {
        clang_link,
        lld_link,
    };
    match linker.clang().arg("--version").output() {
        Ok(out) if out.status.success() => Ok(linker),
        Ok(out) => Err(format!(
            "clang failed to start (status {}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        Err(e) => Err(format!(
            "could not execute {} directly or via /system/bin/linker64: {e}",
            llvm_bin.display()
        )),
    }
}

fn write_freestanding_shims(shim_dir: &Path, gen_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(shim_dir)
        .map_err(|e| format!("could not create {}: {e}", shim_dir.display()))?;
    let math_h = r#"#ifndef _POKEMON_Z_SHIM_MATH_H
#define _POKEMON_Z_SHIM_MATH_H

static __inline__ double sqrt(double x) {
    double r;
    __asm__("fsqrt %d0, %d1" : "=w"(r) : "w"(x));
    return r;
}

static __inline__ float sqrtf(float x) {
    float r;
    __asm__("fsqrt %s0, %s1" : "=w"(r) : "w"(x));
    return r;
}

static __inline__ double fabs(double x) {
    double r;
    __asm__("fabs %d0, %d1" : "=w"(r) : "w"(x));
    return r;
}

static __inline__ float fabsf(float x) {
    float r;
    __asm__("fabs %s0, %s1" : "=w"(r) : "w"(x));
    return r;
}

#endif
"#;
    let string_h = r#"#ifndef _POKEMON_Z_SHIM_STRING_H
#define _POKEMON_Z_SHIM_STRING_H

#include <stddef.h>

void *memcpy(void *dst, const void *src, size_t n);
void *memset(void *dst, int c, size_t n);
void *memmove(void *dst, const void *src, size_t n);

#define memcpy __builtin_memcpy
#define memset __builtin_memset
#define memmove __builtin_memmove

#endif
"#;
    let rt_c = r#"#include <stddef.h>

__attribute__((visibility("hidden")))
void *memcpy(void *dst, const void *src, size_t n) {
    unsigned char *d = (unsigned char *)dst;
    const unsigned char *s = (const unsigned char *)src;
    while (n--) *d++ = *s++;
    return dst;
}

__attribute__((visibility("hidden")))
void *memset(void *dst, int c, size_t n) {
    unsigned char *d = (unsigned char *)dst;
    unsigned char v = (unsigned char)c;
    while (n--) *d++ = v;
    return dst;
}

__attribute__((visibility("hidden")))
void *memmove(void *dst, const void *src, size_t n) {
    unsigned char *d = (unsigned char *)dst;
    const unsigned char *s = (const unsigned char *)src;
    if (d < s) {
        while (n--) *d++ = *s++;
    } else if (d > s) {
        d += n;
        s += n;
        while (n--) *--d = *--s;
    }
    return dst;
}
"#;
    fs::write(shim_dir.join("math.h"), math_h)
        .map_err(|e| format!("could not write math.h shim: {e}"))?;
    fs::write(shim_dir.join("string.h"), string_h)
        .map_err(|e| format!("could not write string.h shim: {e}"))?;
    fs::write(gen_dir.join("_freestanding_rt.c"), rt_c)
        .map_err(|e| format!("could not write _freestanding_rt.c: {e}"))?;
    Ok(())
}

fn available_kib() -> Option<usize> {
    fs::read_to_string("/proc/meminfo").ok().and_then(|info| {
        info.lines()
            .find_map(|line| {
                line.strip_prefix("MemAvailable:")?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
    })
}

fn compile_all(
    mode: &ExecMode,
    gen_dir: &Path,
    shim_dir: &Path,
    include_dir: &Path,
    sources: &[String],
    max_jobs: usize,
    progress: &(dyn Fn(usize, usize) + Sync),
    tell: &(dyn Fn(String) + Sync),
) -> Result<Vec<PathBuf>, String> {
    const PER_FILE_KIB: usize = 512 * 1024;
    const SHORT_KIB: usize = 512 * 1024;

    // Compile largest files first so a single huge unit does not stall the tail.
    let mut order: Vec<usize> = (0..sources.len()).collect();
    let sizes: Vec<u64> = sources
        .iter()
        .map(|s| fs::metadata(gen_dir.join(s)).map_or(0, |m| m.len()))
        .collect();
    order.sort_by_key(|&i| std::cmp::Reverse(sizes[i]));

    let queue = Mutex::new((
        order.into_iter().collect::<VecDeque<usize>>(),
        max_jobs.max(1),
        0usize,
    ));
    let changed = Condvar::new();
    let done = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let failures = Mutex::new(Vec::<String>::new());
    let total = sources.len();

    std::thread::scope(|scope| {
        for _ in 0..max_jobs.max(1) {
            scope.spawn(|| loop {
                let idx = {
                    let mut guard = queue.lock().unwrap();
                    loop {
                        let (ref mut pending, limit, running) = *guard;
                        if stopped.load(Ordering::Relaxed) || pending.is_empty() {
                            break None;
                        }
                        if running == 0 {
                            let next = pending.pop_front().unwrap();
                            guard.2 += 1;
                            break Some(next);
                        }
                        let room = available_kib().map_or(limit, |kib| {
                            (kib.saturating_sub(SHORT_KIB) / PER_FILE_KIB).max(1)
                        });
                        if running < limit.min(room) {
                            let next = pending.pop_front().unwrap();
                            guard.2 += 1;
                            break Some(next);
                        }
                        guard = changed.wait(guard).unwrap();
                    }
                };

                let Some(idx) = idx else { break };
                let source = &sources[idx];
                let src_path = gen_dir.join(source);
                let obj_path = src_path.with_extension("o");

                let mut cmd = mode.clang();
                cmd.args([
                    "-O2",
                    "-ffp-contract=off",
                    "-fno-math-errno",
                    "-w",
                    "-fPIC",
                    "-fvisibility=hidden",
                    "-fno-stack-protector",
                    "-mno-outline-atomics",
                    "--target=aarch64-linux-gnu",
                    "-ffreestanding",
                    "-nostdlibinc",
                ])
                .arg("-isystem")
                .arg(shim_dir)
                .arg("-isystem")
                .arg(include_dir)
                .arg("-I")
                .arg(gen_dir)
                .arg("-c")
                .arg(&src_path)
                .arg("-o")
                .arg(&obj_path);

                let outcome = cmd.output();
                let ok = match &outcome {
                    Ok(out) if out.status.success() => true,
                    Ok(out) => {
                        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                        tell(format!("compile failed for {source}: {err}"));
                        false
                    }
                    Err(e) => {
                        tell(format!("could not spawn clang for {source}: {e}"));
                        false
                    }
                };

                {
                    let mut guard = queue.lock().unwrap();
                    guard.2 -= 1;
                    if !ok {
                        stopped.store(true, Ordering::Relaxed);
                        failures.lock().unwrap().push(source.clone());
                    }
                    changed.notify_all();
                }

                if ok {
                    let count = done.fetch_add(1, Ordering::Relaxed) + 1;
                    progress(count, total);
                }
            });
        }
    });

    let failed = failures.into_inner().unwrap();
    if !failed.is_empty() {
        return Err(format!("compilation failed on {}", failed[0]));
    }
    Ok(sources
        .iter()
        .map(|s| gen_dir.join(s).with_extension("o"))
        .collect())
}

fn link_shared(
    mode: &ExecMode,
    objects: &[PathBuf],
    work: &Path,
    out_so: &Path,
) -> Result<(), String> {
    let rsp_path = work.join("objects.rsp");
    {
        let mut rsp = fs::File::create(&rsp_path)
            .map_err(|e| format!("could not create {}: {e}", rsp_path.display()))?;
        for obj in objects {
            let escaped = obj
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"");
            writeln!(rsp, "\"{escaped}\"")
                .map_err(|e| format!("could not write objects.rsp: {e}"))?;
        }
    }
    let rsp_arg = format!("@{}", rsp_path.display());
    let output = mode
        .lld()
        .args(["-shared", "--no-undefined", "-z", "max-page-size=16384", "-o"])
        .arg(out_so)
        .arg(&rsp_arg)
        .output()
        .map_err(|e| format!("could not start ld.lld: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "linking failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Builds `paths[0]` (ROM) into `paths[1]` (output `title.so`) using working
/// folder `paths[2]`, LLVM binary `paths[3]` (`libzakuro_llvm.so`), and clang
/// freestanding headers `paths[4]`. Returns null on success or error message.
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Builder_nativeBuild<'a>(
    mut env: JNIEnv<'a>,
    _class: JClass<'a>,
    paths: JObjectArray<'a>,
    jobs: jint,
    listener: JObject<'a>,
) -> jstring {
    let outcome = (|| -> Result<(), String> {
        let mut path = |i| -> Result<String, String> {
            let item = env
                .get_object_array_element(&paths, i)
                .map_err(|e| e.to_string())?;
            env.get_string(&JString::from(item))
                .map(String::from)
                .map_err(|e| e.to_string())
        };
        let [rom, out_so, work, llvm_bin, include_dir] =
            [path(0)?, path(1)?, path(2)?, path(3)?, path(4)?];

        let work_path = Path::new(&work);
        let tmp_path = work_path.join("tmp");
        let gen_dir = work_path.join("gen");
        let shim_dir = work_path.join("shim_inc");
        fs::create_dir_all(&tmp_path)
            .map_err(|e| format!("could not create {}: {e}", tmp_path.display()))?;
        std::env::set_var("TMPDIR", &tmp_path);

        let vm = env.get_java_vm().map_err(|e| e.to_string())?;
        let listener = env.new_global_ref(&listener).map_err(|e| e.to_string())?;
        let tell = |line: String| {
            if let Ok(mut env) = vm.attach_current_thread() {
                if let Ok(line) = env.new_string(line) {
                    let _ = env.call_method(
                        listener.as_obj(),
                        "note",
                        "(Ljava/lang/String;)V",
                        &[JValue::Object(&line)],
                    );
                }
            }
        };
        let on_progress = |done: usize, total: usize| {
            if let Ok(mut env) = vm.attach_current_thread() {
                let _ = env.call_method(
                    listener.as_obj(),
                    "compiled",
                    "(II)V",
                    &[JValue::Int(done as i32), JValue::Int(total as i32)],
                );
            }
        };

        let events = |event: Event| match event {
            Event::Generated { files, bytes, .. } => {
                tell(format!("wrote {files} files, {} MiB of C", bytes >> 20))
            }
            Event::Note(note) => tell(note),
            Event::Compiled { done, total } => on_progress(done, total),
            Event::Built { took, .. } => tell(format!("compiled in {took:.0?}")),
            Event::Installed(_) => {}
        };

        tell("== generating C from ROM (upstream ABI, no fastmem)".to_owned());
        let generated = recomp3ds::build::generate(
            Path::new(&rom),
            |_| gen_dir.clone(),
            None,
            recomp3ds::Mods::default(),
            &events,
        )?;
        write_freestanding_shims(&shim_dir, &generated.dir)?;

        let mut sources = generated.sources;
        sources.push("_freestanding_rt.c".to_owned());

        let mode = probe_exec_mode(Path::new(&llvm_bin), work_path)?;
        tell(format!(
            "== compiling {} C files ({} mode, {} workers)",
            sources.len(),
            mode.label(),
            jobs.max(1)
        ));

        let objects = compile_all(
            &mode,
            &generated.dir,
            &shim_dir,
            Path::new(&include_dir),
            &sources,
            jobs.max(1) as usize,
            &on_progress,
            &tell,
        )?;

        tell("== linking title.so".to_owned());
        link_shared(&mode, &objects, work_path, Path::new(&out_so))?;
        tell("== build finished".to_owned());
        Ok(())
    })();

    match outcome {
        Ok(()) => std::ptr::null_mut(),
        Err(error) => jstr(env, &error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_flagship_arm64_cores_use_multi_core_workers() {
        let mut cpuinfo = String::new();
        for cpu in 0..8 {
            cpuinfo.push_str(&format!(
                "processor\t: {cpu}\nCPU implementer\t: 0x51\nCPU part\t: 0x999\n\n"
            ));
        }
        let meminfo = "MemTotal:       16000000 kB\n";
        let v = judge_phone(&cpuinfo, meminfo);
        assert_eq!(v.tier, Tier::Fine);
        assert_eq!(v.jobs, 6);
    }
}
