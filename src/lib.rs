// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-uclampset engine — a faithful port of util-linux 2.41.3
//! `schedutils/uclampset.c`.
//!
//! Utilization clamping via `sched_getattr`/`sched_setattr` and the
//! `/proc/sys/kernel/sched_util_clamp_{min,max}` sysctls.
//!
//! `unsafe` is used for the sched_*attr(2) syscall wrappers and
//! `strerror(3)` — no safe-std equivalent exists.

use std::ffi::CStr;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// `struct sched_attr` (56 bytes on all current kernels).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SchedAttr {
    /// Structure size — must be `size_of::<SchedAttr>()`.
    pub size: u32,
    /// `SCHED_*` policy.
    pub sched_policy: u32,
    /// `SCHED_FLAG_*` bits.
    pub sched_flags: u64,
    /// Nice value.
    pub sched_nice: i32,
    /// Priority.
    pub sched_priority: u32,
    /// Runtime for SCHED_DEADLINE.
    pub sched_runtime: u64,
    /// Deadline for SCHED_DEADLINE.
    pub sched_deadline: u64,
    /// Period for SCHED_DEADLINE.
    pub sched_period: u64,
    /// Utilization clamp minimum (effective value reported by kernel).
    pub sched_util_min: u32,
    /// Utilization clamp maximum.
    pub sched_util_max: u32,
}

impl SchedAttr {
    /// A zeroed attribute block with the correct `size` field.
    pub fn new() -> Self {
        Self {
            size: std::mem::size_of::<Self>() as u32,
            ..Self::default()
        }
    }
}

/// `SCHED_FLAG_*` bits used by uclampset.
pub mod sched_flag {
    /// `SCHED_FLAG_RESET_ON_FORK`.
    pub const RESET_ON_FORK: u64 = 0x01;
    /// `SCHED_FLAG_KEEP_POLICY`.
    pub const KEEP_POLICY: u64 = 0x08;
    /// `SCHED_FLAG_KEEP_PARAMS`.
    pub const KEEP_PARAMS: u64 = 0x10;
    /// `SCHED_FLAG_UTIL_CLAMP_MIN`.
    pub const UTIL_CLAMP_MIN: u64 = 0x20;
    /// `SCHED_FLAG_UTIL_CLAMP_MAX`.
    pub const UTIL_CLAMP_MAX: u64 = 0x40;
}

const SYS_SCHED_SETATTR: libc::c_long = 314;
const SYS_SCHED_GETATTR: libc::c_long = 315;

/// `sched_getattr(2)` wrapper. Returns the raw errno on failure.
pub fn sched_getattr(pid: i32) -> Result<SchedAttr, i32> {
    let mut attr = SchedAttr::new();
    // SAFETY: `attr` is a valid, correctly-sized sched_attr.
    let rc = unsafe {
        libc::syscall(
            SYS_SCHED_GETATTR,
            pid,
            &mut attr as *mut SchedAttr,
            std::mem::size_of::<SchedAttr>(),
            0u32,
        )
    };
    if rc == 0 {
        Ok(attr)
    } else {
        Err(io_errno())
    }
}

/// `sched_setattr(2)` wrapper. Returns the raw errno on failure.
pub fn sched_setattr(pid: i32, attr: &SchedAttr) -> Result<(), i32> {
    // SAFETY: `attr` points to a valid sched_attr.
    let rc = unsafe { libc::syscall(SYS_SCHED_SETATTR, pid, attr as *const SchedAttr, 0u32) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io_errno())
    }
}

fn io_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// Bare `strerror(3)` text for an errno value (no "(os error N)"
/// suffix). errno 0 maps to "Success", matching `err(3)`.
pub fn errno_str(e: i32) -> String {
    // SAFETY: strerror returns a valid static C string for any int.
    unsafe {
        let p = libc::strerror(e);
        if p.is_null() {
            return format!("Unknown error {e}");
        }
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// `ul_strtos64` semantics: base-`base` `strtoimax`, whole-string,
/// leading whitespace and sign allowed. Returns the errno-style
/// failure (EINVAL for malformed, ERANGE for overflow) or the value.
fn strtoimax_full(s: &str, base: u32) -> Result<i64, i32> {
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    // strtoimax saturates at the i64 bound and sets ERANGE; the
    // magnitude limit depends on the sign.
    let limit: i128 = if neg {
        i64::MAX as i128 + 1
    } else {
        i64::MAX as i128
    };
    let mut val: i128 = 0;
    let mut any = false;
    while i < b.len() {
        let c = b[i];
        let d = match c {
            b'0'..=b'9' => (c - b'0') as i128,
            b'a'..=b'z' => (c - b'a' + 10) as i128,
            b'A'..=b'Z' => (c - b'A' + 10) as i128,
            _ => break,
        };
        if d >= base as i128 {
            break;
        }
        if val > (limit - d) / base as i128 {
            return Err(libc::ERANGE);
        }
        val = val * base as i128 + d;
        any = true;
        i += 1;
    }
    if !any {
        return Err(libc::EINVAL);
    }
    if i != b.len() {
        // ul_strtos64 requires the whole string to be consumed.
        return Err(libc::EINVAL);
    }
    if neg {
        val = -val;
    }
    Ok(val as i64)
}

/// `strtos32_or_err` result: Ok(value) or the errno to report
/// (EINVAL → errx without suffix, ERANGE → err with suffix).
pub enum ParseNum {
    /// Parsed value.
    Ok(i32),
    /// `errx`-style failure (no errno suffix).
    Invalid,
    /// `err`-style failure carrying ERANGE.
    Range,
}

/// `strtos32_or_err(s, msg)` — base 10, whole-string, i32 range.
pub fn parse_s32_or_err(s: &str) -> ParseNum {
    if s.is_empty() {
        return ParseNum::Invalid;
    }
    match strtoimax_full(s, 10) {
        Ok(v) if v >= i32::MIN as i64 && v <= i32::MAX as i64 => ParseNum::Ok(v as i32),
        Ok(_) => ParseNum::Range,
        Err(e) if e == libc::ERANGE => ParseNum::Range,
        Err(_) => ParseNum::Invalid,
    }
}

/// `ul_path_read_u32`: open + `fscanf("%u")` semantics. Returns the
/// raw errno on failure (0 when the parse failed with errno untouched).
pub fn read_u32_sysfs(path: &str) -> Result<u32, i32> {
    let mut f = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) => return Err(e.raw_os_error().unwrap_or(0)),
    };
    let mut buf = String::new();
    if f.read_to_string(&mut buf).is_err() {
        return Err(io_errno());
    }
    // fscanf %u: skip ws, optional sign, decimal digits.
    let b = buf.as_bytes();
    let mut i = 0usize;
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let start = i;
    let mut v: u64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        // strtoul saturates at ULONG_MAX on overflow.
        v = v.saturating_mul(10).saturating_add((b[i] - b'0') as u64);
        i += 1;
    }
    if i == start {
        // fscanf returned != 1; errno left untouched (0 after open).
        return Err(0);
    }
    // %u stores into unsigned int; a leading '-' negates the value.
    if neg {
        v = v.wrapping_neg();
    }
    Ok(v as u32)
}

/// `ul_path_write_u64`: O_WRONLY open, decimal digits, no newline.
pub fn write_u64_sysfs(path: &str, val: u64) -> Result<(), i32> {
    let mut f = match fs::OpenOptions::new().write(true).open(path) {
        Ok(f) => f,
        Err(e) => return Err(e.raw_os_error().unwrap_or(0)),
    };
    let s = val.to_string();
    match f.write_all(s.as_bytes()) {
        Ok(()) => Ok(()),
        Err(e) => Err(e.raw_os_error().unwrap_or(0)),
    }
}

/// `pid_get_cmdname`: `/proc/<pid>/comm` with NULs→spaces and the
/// last byte dropped (read_procfs_file semantics). None on failure.
pub fn read_comm(pid: i32) -> Option<String> {
    let path = format!("/proc/{pid}/comm");
    let mut buf = Vec::new();
    fs::File::open(&path).ok()?.read_to_end(&mut buf).ok()?;
    if buf.is_empty() {
        return None;
    }
    for b in buf.iter_mut() {
        if *b == 0 {
            *b = b' ';
        }
    }
    buf.pop();
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// `procfs_process_next_tid` equivalent: numeric entries under
/// `/proc/<pid>/task` in readdir order.
pub fn list_tids(pid: i32) -> std::io::Result<Vec<i32>> {
    let dir = format!("/proc/{pid}/task");
    let mut out = Vec::new();
    for ent in fs::read_dir(&dir)? {
        let ent = ent?;
        let name = ent.file_name();
        let nb = name.as_bytes();
        // procfs_dirent_is_process: d_type must be DT_DIR or
        // DT_UNKNOWN (unknown treated as candidate), first char digit.
        if !nb.is_empty() && nb[0].is_ascii_digit() {
            if let Ok(ft) = ent.file_type() {
                if !ft.is_dir() {
                    continue;
                }
            }
            // ul_strtou64 whole-name, base 10.
            if nb.iter().all(|c| c.is_ascii_digit()) {
                if let Ok(v) = std::str::from_utf8(nb).unwrap_or("").parse::<u64>() {
                    out.push(v as i32);
                }
            }
        }
    }
    Ok(out)
}

/// Current process id (`getpid(2)`).
pub fn self_pid() -> i32 {
    // SAFETY: getpid has no failure mode.
    unsafe { libc::getpid() }
}

/// `errexec`: ENOENT → 127, anything else → 126.
pub fn exec_errno(rc: i32) -> i32 {
    if rc == libc::ENOENT {
        127
    } else {
        126
    }
}

/// `execvp(3)` over a raw argv; returns the errno on failure.
pub fn exec_command(argv: &[Vec<u8>]) -> i32 {
    let mut cargv: Vec<*const libc::c_char> = Vec::with_capacity(argv.len() + 1);
    let mut held: Vec<Vec<u8>> = Vec::with_capacity(argv.len());
    for a in argv {
        let mut v = a.clone();
        v.push(0);
        held.push(v);
    }
    for v in &held {
        cargv.push(v.as_ptr() as *const libc::c_char);
    }
    cargv.push(std::ptr::null());
    // SAFETY: cargv is a valid NULL-terminated argv; execvp only
    // returns on failure.
    let rc = unsafe { libc::execvp(cargv[0], cargv.as_ptr()) };
    if rc == 0 {
        0
    } else {
        io_errno()
    }
}

/// `ul_path_open`-equivalent existence check used by procfs path
/// creation: `/proc/<pid>` must exist.
#[allow(dead_code)]
pub fn proc_pid_exists(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sched_attr_size_is_56() {
        assert_eq!(std::mem::size_of::<SchedAttr>(), 56);
    }

    #[test]
    fn sched_attr_default_size_field() {
        let a = SchedAttr::new();
        assert_eq!(a.size, 56);
        assert_eq!(a.sched_util_min, 0);
        assert_eq!(a.sched_util_max, 0);
    }

    #[test]
    fn getattr_self_works() {
        let a = sched_getattr(self_pid()).expect("sched_getattr self");
        assert_eq!(a.size as usize, std::mem::size_of::<SchedAttr>());
    }

    #[test]
    fn parse_basic() {
        assert!(matches!(parse_s32_or_err("5"), ParseNum::Ok(5)));
        assert!(matches!(parse_s32_or_err("-1"), ParseNum::Ok(-1)));
        assert!(matches!(parse_s32_or_err("+42"), ParseNum::Ok(42)));
        assert!(matches!(parse_s32_or_err("  7"), ParseNum::Ok(7)));
        assert!(matches!(parse_s32_or_err("010"), ParseNum::Ok(10)));
        assert!(matches!(parse_s32_or_err("0x10"), ParseNum::Invalid));
        assert!(matches!(parse_s32_or_err("5x"), ParseNum::Invalid));
        assert!(matches!(parse_s32_or_err(""), ParseNum::Invalid));
        assert!(matches!(parse_s32_or_err("abc"), ParseNum::Invalid));
        assert!(matches!(parse_s32_or_err("+"), ParseNum::Invalid));
        assert!(matches!(parse_s32_or_err("-"), ParseNum::Invalid));
        assert!(matches!(parse_s32_or_err("2147483648"), ParseNum::Range));
        assert!(matches!(parse_s32_or_err("-2147483649"), ParseNum::Range));
        assert!(matches!(parse_s32_or_err("99999999999"), ParseNum::Range));
        assert!(matches!(
            parse_s32_or_err("9223372036854775808"),
            ParseNum::Range
        ));
        assert!(matches!(
            parse_s32_or_err("-9223372036854775808"),
            ParseNum::Range
        ));
        assert!(matches!(parse_s32_or_err("  -12  "), ParseNum::Invalid));
    }

    #[test]
    fn errno_str_bare() {
        assert_eq!(errno_str(libc::EINVAL), "Invalid argument");
        assert_eq!(errno_str(libc::ENOENT), "No such file or directory");
        assert_eq!(errno_str(libc::EPERM), "Operation not permitted");
        assert_eq!(errno_str(0), "Success");
    }

    #[test]
    fn read_comm_self() {
        let c = read_comm(self_pid()).expect("comm");
        assert!(!c.is_empty());
        assert!(!c.ends_with('\n'));
    }

    #[test]
    fn list_tids_self() {
        let tids = list_tids(self_pid()).expect("tids");
        assert!(tids.contains(&self_pid()));
    }

    #[test]
    fn exec_errno_map() {
        assert_eq!(exec_errno(libc::ENOENT), 127);
        assert_eq!(exec_errno(libc::EACCES), 126);
        assert_eq!(exec_errno(0), 126);
    }
}
