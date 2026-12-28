// SPDX-License-Identifier: GPL-3.0-or-later
//! CLI integration tests for sigmaos-uclampset.

use std::process::Command;

fn uc(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sigmaos-uclampset"))
        .args(args)
        .output()
        .unwrap()
}

fn stderr(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn stdout(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn version_string() {
    let o = uc(&["--version"]);
    assert!(o.status.success());
    assert_eq!(stdout(&o), "uclampset from util-linux 2.41.3\n");
}

#[test]
fn help_exits_zero() {
    let o = uc(&["--help"]);
    assert!(o.status.success());
    assert!(stdout(&o).contains("utilization clamping"));
}

#[test]
fn bare_usage_zero() {
    let o = uc(&[]);
    assert!(o.status.success());
    assert!(stdout(&o).starts_with("\nUsage:\n uclampset"));
}

#[test]
fn unrecognized_option() {
    let o = uc(&["--bogus"]);
    assert_eq!(o.status.code(), Some(1));
    let e = stderr(&o);
    assert!(e.contains("unrecognized option '--bogus'"), "{e}");
    assert!(e.contains("Try 'sigmaos-uclampset --help'"), "{e}");
}

#[test]
fn ambiguous_option() {
    let o = uc(&["--ver"]);
    assert_eq!(o.status.code(), Some(1));
    let e = stderr(&o);
    assert!(e.contains("is ambiguous"), "{e}");
    assert!(e.contains("'--verbose' '--version'"), "{e}");
}

#[test]
fn invalid_num_errx() {
    let o = uc(&["-m", "abc"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stderr(&o),
        "sigmaos-uclampset: invalid util_min argument: 'abc'\n"
    );
}

#[test]
fn num_range_err() {
    let o = uc(&["-m", "99999999999"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stderr(&o),
        "sigmaos-uclampset: invalid util_min argument: '99999999999': Numerical result out of range\n"
    );
}

#[test]
fn missing_cmd() {
    let o = uc(&["-m", "5"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stderr(&o),
        "sigmaos-uclampset: no cmd to execute: Invalid argument\n"
    );
}

#[test]
fn all_tasks_needs_pid() {
    let o = uc(&["-a"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stderr(&o),
        "sigmaos-uclampset: missing -p option: Invalid argument\n"
    );
}

#[test]
fn show_system() {
    let o = uc(&["-s"]);
    assert!(o.status.success());
    assert!(stdout(&o).starts_with("System util_clamp: min: "));
}

#[test]
fn show_pid1() {
    let o = uc(&["-p", "1"]);
    assert!(o.status.success());
    let s = stdout(&o);
    assert!(s.contains(" (1) util_clamp: min: "), "{s}");
}

#[test]
fn set_self_ok() {
    // -p 0 targets self via pid 0
    let o = uc(&["-m", "5", "-p", "0"]);
    assert!(o.status.success(), "{}", stderr(&o));
}

#[test]
fn set_kernel_range_fails() {
    let o = uc(&["-m", "2000", "-p", "0"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("failed to set pid 0's uclamp values"));
}

#[test]
fn exec_missing_127() {
    let o = uc(&["-m", "5", "/nonexistent-cmd-xyz"]);
    assert_eq!(o.status.code(), Some(127));
    assert!(stderr(&o).contains("failed to execute /nonexistent-cmd-xyz"));
}

#[test]
fn exec_success_discards_verbose() {
    // stdio-buffering quirk: verbose output is lost on exec success
    let o = uc(&["-v", "-m", "5", "/bin/true"]);
    assert!(o.status.success());
    assert_eq!(stdout(&o), "");
}

#[test]
fn exec_failure_shows_after_error() {
    let o = uc(&["-v", "-m", "5", "/nonexistent-cmd-xyz"]);
    assert_eq!(o.status.code(), Some(127));
    let s = stderr(&o);
    assert!(s.contains("failed to execute"), "{s}");
    // stdout carries the deferred verbose line
    assert!(stdout(&o).contains("util_clamp: min: 5"));
}

#[test]
fn operand_stops_options() {
    // '+' getopt: options after the first operand are not parsed
    let o = uc(&["foo", "-m", "5"]);
    assert!(o.status.success());
    assert!(stdout(&o).starts_with("\nUsage:"));
}
