// SPDX-License-Identifier: GPL-3.0-or-later
//! uclampset — show or change utilization clamping attributes.
//! Port of util-linux `schedutils/uclampset.c`.

#![forbid(unsafe_code)]

use sigmaos_uclampset::*;
use std::env;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::process::exit;
use std::sync::OnceLock;

static ARGV0: OnceLock<String> = OnceLock::new();
static PROG: OnceLock<String> = OnceLock::new();

fn argv0_raw() -> &'static str {
    ARGV0.get().map(String::as_str).unwrap_or("uclampset")
}
fn prog() -> &'static str {
    PROG.get().map(String::as_str).unwrap_or("uclampset")
}

const USAGE: &str = "\
\nUsage:
 uclampset [options]
 uclampset [options] --pid <pid> | --system | <command> <arg>...

Show or change the utilization clamping attributes.

Options:
 -m <value>           util_min value to set
 -M <value>           util_max value to set
 -a, --all-tasks      operate on all the tasks (threads) for a given pid
 -p, --pid <pid>      operate on existing given pid
 -s, --system         operate on system
 -R, --reset-on-fork  set reset-on-fork flag
 -v, --verbose        display status information
 -h, --help           display this help
 -V, --version        display version

Utilization value range is [0:1024]. Use special -1 value to reset to system's default.

For more details see uclampset(1).
";

fn usage() -> ! {
    print!("{USAGE}");
    let _ = std::io::stdout().flush();
    exit(0);
}

fn version() -> ! {
    println!("uclampset from util-linux 2.41.3");
    exit(0);
}

/// util-linux `errtryhelp`: Try-help line only, no prog prefix.
fn tryhelp() -> ! {
    eprintln!("Try '{} --help' for more information.", prog());
    exit(1);
}

/// getopt diagnostic already printed by the getopt replica with raw
/// argv[0]; only the Try-help line follows.
fn getopt_fail() -> ! {
    tryhelp();
}

/// `err(EXIT_FAILURE, fmt, ...)` — prog prefix + strerror(errno).
fn err_fail(msg: &str, e: i32) -> ! {
    eprintln!("{}: {}: {}", prog(), msg, errno_str(e));
    exit(1);
}

/// `errx(EXIT_FAILURE, fmt, ...)` — prog prefix, no errno.
fn errx_fail(msg: &str) -> ! {
    eprintln!("{}: {}", prog(), msg);
    exit(1);
}

const PATH_UCLAMP_MIN: &str = "/proc/sys/kernel/sched_util_clamp_min";
const PATH_UCLAMP_MAX: &str = "/proc/sys/kernel/sched_util_clamp_max";
const NOT_SET: u32 = 0xdeadbeef;

#[derive(Default)]
struct Ctl {
    util_min: u32,
    util_max: u32,
    pid: i32,
    all_tasks: bool,
    system: bool,
    util_min_set: bool,
    util_max_set: bool,
    reset_on_fork: bool,
    verbose: bool,
    cmd: Option<Vec<Vec<u8>>>,
}

impl Ctl {
    fn new() -> Self {
        Self {
            util_min: NOT_SET,
            util_max: NOT_SET,
            pid: -1,
            ..Self::default()
        }
    }
}

fn pid_info_line(pid: i32, cmd: Option<&[u8]>) -> String {
    // don't display "pid 0" as that is confusing
    let pid = if pid == 0 { self_pid() } else { pid };
    let sa = match sched_getattr(pid) {
        Ok(s) => s,
        Err(e) => err_fail(&format!("failed to get pid {pid}'s uclamp values"), e),
    };
    let comm_owned;
    let comm: std::borrow::Cow<'_, str> = match cmd {
        Some(c) => String::from_utf8_lossy(c),
        None => {
            comm_owned = read_comm(pid);
            match &comm_owned {
                Some(s) => std::borrow::Cow::Borrowed(s.as_str()),
                None => std::borrow::Cow::Borrowed("unknown"),
            }
        }
    };
    format!(
        "{} ({}) util_clamp: min: {} max: {}\n",
        comm, pid, sa.sched_util_min as i32, sa.sched_util_max as i32
    )
}

fn show_uclamp_pid_info(pid: i32, cmd: Option<&[u8]>) {
    print!("{}", pid_info_line(pid, cmd));
    let _ = std::io::stdout().flush();
}

fn read_uclamp_sysfs(path: &str) -> u32 {
    match read_u32_sysfs(path) {
        Ok(v) => v,
        Err(e) => err_fail(&format!("cannot read {path}"), e),
    }
}

fn write_uclamp_sysfs(path: &str, val: u64) {
    if let Err(e) = write_u64_sysfs(path, val) {
        err_fail(&format!("cannot write {path}"), e);
    }
}

fn system_info_line() -> String {
    let min = read_uclamp_sysfs(PATH_UCLAMP_MIN);
    let max = read_uclamp_sysfs(PATH_UCLAMP_MAX);
    format!("System util_clamp: min: {min} max: {max}\n")
}

fn show_uclamp_system_info() {
    print!("{}", system_info_line());
    let _ = std::io::stdout().flush();
}

/// Render the same text `show_uclamp_info` would print, into a
/// buffer. Used for the exec path where C's buffered stdout is lost
/// on successful execvp and flushed (after the stderr diagnostic) on
/// failure.
fn render_show_info(ctl: &Ctl) -> String {
    let mut s = String::new();
    if ctl.system {
        s.push_str(&system_info_line());
    } else if ctl.all_tasks {
        match proc_dir_errno(ctl.pid) {
            Ok(()) => {
                if let Ok(tids) = list_tids(ctl.pid) {
                    for tid in tids {
                        s.push_str(&pid_info_line(tid, None));
                    }
                }
            }
            Err(e) => err_fail("cannot obtain the list of tasks", e),
        }
    } else {
        let cmd = ctl.cmd.as_ref().and_then(|c| c.first());
        s.push_str(&pid_info_line(ctl.pid, cmd.map(|v| v.as_slice())));
    }
    s
}

fn show_uclamp_info(ctl: &Ctl) {
    if ctl.system {
        show_uclamp_system_info();
    } else if ctl.all_tasks {
        // ul_new_procfs_path fails when /proc/<pid> cannot be opened;
        // a failure opening "task" inside merely ends the iteration.
        match proc_dir_errno(ctl.pid) {
            Ok(()) => {
                if let Ok(tids) = list_tids(ctl.pid) {
                    for tid in tids {
                        show_uclamp_pid_info(tid, None);
                    }
                }
            }
            Err(e) => err_fail("cannot obtain the list of tasks", e),
        }
    } else {
        let cmd = ctl.cmd.as_ref().and_then(|c| c.first());
        show_uclamp_pid_info(ctl.pid, cmd.map(|v| v.as_slice()));
    }
}

/// `ul_new_procfs_path` equivalent: `/proc/<pid>` must be openable as
/// a directory. Returns Ok or the errno.
fn proc_dir_errno(pid: i32) -> Result<(), i32> {
    match std::fs::read_dir(format!("/proc/{pid}")) {
        Ok(_) => Ok(()),
        Err(e) => Err(e.raw_os_error().unwrap_or(0)),
    }
}

fn set_uclamp_pid(ctl: &Ctl) {
    if ctl.all_tasks {
        match proc_dir_errno(ctl.pid) {
            Ok(()) => {
                if let Ok(tids) = list_tids(ctl.pid) {
                    for tid in tids {
                        // tid-level setattr failure reports the tid
                        if let Err(e) = try_set_uclamp_one(ctl, tid) {
                            err_fail(&format!("failed to set tid {tid}'s uclamp values"), e);
                        }
                    }
                }
            }
            Err(e) => err_fail("cannot obtain the list of tasks", e),
        }
    } else {
        // non-tid path: getattr errors say "get", setattr "set"
        let mut sa = match sched_getattr(ctl.pid) {
            Ok(s) => s,
            Err(e) => err_fail(&format!("failed to get pid {}'s uclamp values", ctl.pid), e),
        };
        apply_clamp_fields(ctl, &mut sa);
        if let Err(e) = sched_setattr(ctl.pid, &sa) {
            err_fail(&format!("failed to set pid {}'s uclamp values", ctl.pid), e);
        }
    }
}

fn apply_clamp_fields(ctl: &Ctl, sa: &mut SchedAttr) {
    if ctl.util_min_set {
        sa.sched_util_min = ctl.util_min;
    }
    if ctl.util_max_set {
        sa.sched_util_max = ctl.util_max;
    }
    sa.sched_flags = sched_flag::KEEP_POLICY
        | sched_flag::KEEP_PARAMS
        | sched_flag::UTIL_CLAMP_MIN
        | sched_flag::UTIL_CLAMP_MAX;
    if ctl.reset_on_fork {
        sa.sched_flags |= sched_flag::RESET_ON_FORK;
    }
}

/// set_uclamp_one for the all-tasks loop: getattr failure exits with
/// the "get" message; only setattr failure returns Err.
fn try_set_uclamp_one(ctl: &Ctl, tid: i32) -> Result<(), i32> {
    let mut sa = match sched_getattr(tid) {
        Ok(s) => s,
        Err(e) => err_fail(&format!("failed to get pid {tid}'s uclamp values"), e),
    };
    apply_clamp_fields(ctl, &mut sa);
    sched_setattr(tid, &sa)
}

fn set_uclamp_system(ctl: &mut Ctl) {
    if !ctl.util_min_set {
        ctl.util_min = read_uclamp_sysfs(PATH_UCLAMP_MIN);
    }
    if !ctl.util_max_set {
        ctl.util_max = read_uclamp_sysfs(PATH_UCLAMP_MAX);
    }
    if ctl.util_min > ctl.util_max {
        err_fail("util_min must be <= util_max", libc::EINVAL);
    }
    write_uclamp_sysfs(PATH_UCLAMP_MIN, ctl.util_min as u64);
    write_uclamp_sysfs(PATH_UCLAMP_MAX, ctl.util_max as u64);
}

const LONGOPTS: &[(&str, u8, bool)] = &[
    ("all-tasks", b'a', false),
    ("pid", b'p', true),
    ("system", b's', false),
    ("reset-on-fork", b'R', false),
    ("help", b'h', false),
    ("verbose", b'v', false),
    ("version", b'V', false),
];

fn main() {
    let args_os: Vec<Vec<u8>> = env::args_os()
        .map(|a| a.as_os_str().as_bytes().to_vec())
        .collect();
    if !args_os.is_empty() {
        let _ = ARGV0.set(String::from_utf8_lossy(&args_os[0]).into_owned());
        let base = args_os[0]
            .iter()
            .rposition(|&b| b == b'/')
            .map(|i| &args_os[0][i + 1..])
            .unwrap_or(&args_os[0]);
        let _ = PROG.set(String::from_utf8_lossy(base).into_owned());
    }

    let mut ctl = Ctl::new();
    let argc = args_os.len();

    // getopt_long with leading '+' — POSIX mode: stop at the first
    // non-option operand; everything after is an operand.
    let mut optind = 1usize;
    while optind < argc {
        let arg = &args_os[optind];
        if arg.is_empty() || arg[0] != b'-' || arg.len() == 1 {
            break;
        }
        if arg == b"--" {
            optind += 1;
            break;
        }
        if arg.starts_with(b"--") {
            let body = &arg[2..];
            let (name, eq) = match body.iter().position(|&b| b == b'=') {
                Some(p) => (&body[..p], Some(&body[p + 1..])),
                None => (body, None),
            };
            let name_s = String::from_utf8_lossy(name).into_owned();
            let exact = LONGOPTS.iter().position(|(n, _, _)| *n == name_s);
            let matches: Vec<usize> = match exact {
                Some(e) => vec![e],
                None => LONGOPTS
                    .iter()
                    .enumerate()
                    .filter(|(_, (n, _, _))| n.starts_with(name_s.as_str()))
                    .map(|(i, _)| i)
                    .collect(),
            };
            if matches.len() != 1 {
                let body_s = String::from_utf8_lossy(body).into_owned();
                if matches.is_empty() {
                    eprintln!("{}: unrecognized option '--{}'", argv0_raw(), body_s);
                } else {
                    let list: Vec<String> = matches
                        .iter()
                        .map(|&j| format!("'--{}'", LONGOPTS[j].0))
                        .collect();
                    eprintln!(
                        "{}: option '--{}' is ambiguous; possibilities: {}",
                        argv0_raw(),
                        body_s,
                        list.join(" ")
                    );
                }
                getopt_fail();
            }
            let (_, c, has_arg) = LONGOPTS[matches[0]];
            let optarg: Option<Vec<u8>> = if has_arg {
                if let Some(v) = eq {
                    Some(v.to_vec())
                } else {
                    optind += 1;
                    if optind >= argc {
                        // glibc prints the *canonical* long option name
                        eprintln!(
                            "{}: option '--{}' requires an argument",
                            argv0_raw(),
                            LONGOPTS[matches[0]].0
                        );
                        getopt_fail();
                    }
                    Some(args_os[optind].clone())
                }
            } else {
                if eq.is_some() {
                    eprintln!(
                        "{}: option '--{}' doesn't allow an argument",
                        argv0_raw(),
                        LONGOPTS[matches[0]].0
                    );
                    getopt_fail();
                }
                None
            };
            apply_opt(&mut ctl, c, optarg.as_deref());
            optind += 1;
            continue;
        }
        // short option cluster
        let mut j = 1usize;
        while j < arg.len() {
            let c = arg[j];
            match c {
                b'a' | b's' | b'R' | b'v' => {
                    apply_flag(&mut ctl, c);
                    j += 1;
                }
                b'h' => usage(),
                b'V' => version(),
                b'p' | b'm' | b'M' => {
                    let rest = &arg[j + 1..];
                    let val: Vec<u8> = if !rest.is_empty() {
                        rest.to_vec()
                    } else {
                        optind += 1;
                        if optind >= argc {
                            eprintln!(
                                "{}: option requires an argument -- '{}'",
                                argv0_raw(),
                                c as char
                            );
                            getopt_fail();
                        }
                        args_os[optind].clone()
                    };
                    apply_arg(&mut ctl, c, &val);
                    j = arg.len();
                }
                _ => {
                    eprintln!("{}: invalid option -- '{}'", argv0_raw(), c as char);
                    getopt_fail();
                }
            }
        }
        optind += 1;
    }
    let _ = &mut ctl;
    let _ = &mut optind;

    if argc == 1 {
        usage();
    }

    // all_tasks implies --pid
    if ctl.all_tasks && ctl.pid == -1 {
        err_fail("missing -p option", libc::EINVAL);
    }

    if !ctl.util_min_set && !ctl.util_max_set {
        // -p or -s must be passed
        if !ctl.system && ctl.pid == -1 {
            usage();
        }
        show_uclamp_info(&ctl);
        return;
    }

    // ensure there's a command to execute if no -s or -p
    if !ctl.system && ctl.pid == -1 {
        if argc <= optind {
            err_fail("no cmd to execute", libc::EINVAL);
        }
        ctl.cmd = Some(args_os[optind..].to_vec());
    }

    if ctl.pid == -1 {
        ctl.pid = 0;
    }

    if ctl.system {
        set_uclamp_system(&mut ctl);
    } else {
        set_uclamp_pid(&ctl);
    }

    // C prints the verbose info before execvp; stdio buffering means
    // it is lost on successful exec and flushed after the stderr
    // diagnostic on failure. Defer it into a string to match.
    let show_text = if ctl.verbose {
        Some(render_show_info(&ctl))
    } else {
        None
    };

    if let Some(cmd) = &ctl.cmd {
        let rc = exec_command(cmd);
        let name = String::from_utf8_lossy(&cmd[0]).into_owned();
        eprintln!("{}: failed to execute {}: {}", prog(), name, errno_str(rc));
        if let Some(t) = show_text {
            print!("{t}");
            let _ = std::io::stdout().flush();
        }
        exit(exec_errno(rc));
    }

    if let Some(t) = show_text {
        print!("{t}");
        let _ = std::io::stdout().flush();
    }
}

fn apply_flag(ctl: &mut Ctl, c: u8) {
    match c {
        b'a' => ctl.all_tasks = true,
        b's' => ctl.system = true,
        b'R' => ctl.reset_on_fork = true,
        b'v' => ctl.verbose = true,
        _ => unreachable!(),
    }
}

fn apply_arg(ctl: &mut Ctl, c: u8, val: &[u8]) {
    match c {
        b'p' => {
            let s = String::from_utf8_lossy(val).into_owned();
            match parse_s32_or_err(&s) {
                ParseNum::Ok(v) => ctl.pid = v,
                ParseNum::Invalid => errx_fail(&format!("invalid PID argument: '{s}'")),
                ParseNum::Range => err_fail(&format!("invalid PID argument: '{s}'"), libc::ERANGE),
            }
        }
        b'm' => {
            let s = String::from_utf8_lossy(val).into_owned();
            match parse_s32_or_err(&s) {
                ParseNum::Ok(v) => {
                    ctl.util_min = v as u32;
                    ctl.util_min_set = true;
                }
                ParseNum::Invalid => errx_fail(&format!("invalid util_min argument: '{s}'")),
                ParseNum::Range => {
                    err_fail(&format!("invalid util_min argument: '{s}'"), libc::ERANGE)
                }
            }
        }
        b'M' => {
            let s = String::from_utf8_lossy(val).into_owned();
            match parse_s32_or_err(&s) {
                ParseNum::Ok(v) => {
                    ctl.util_max = v as u32;
                    ctl.util_max_set = true;
                }
                ParseNum::Invalid => errx_fail(&format!("invalid util_max argument: '{s}'")),
                ParseNum::Range => {
                    err_fail(&format!("invalid util_max argument: '{s}'"), libc::ERANGE)
                }
            }
        }
        _ => unreachable!(),
    }
}

fn apply_opt(ctl: &mut Ctl, c: u8, optarg: Option<&[u8]>) {
    match c {
        b'a' | b's' | b'R' | b'v' => apply_flag(ctl, c),
        b'p' | b'm' | b'M' => apply_arg(ctl, c, optarg.unwrap()),
        b'h' => usage(),
        b'V' => version(),
        _ => unreachable!(),
    }
}
