# SigmaOS-uclampset

uclampset — show or change CPU utilization clamping attributes (util-linux port)

**Status:** Beta · GPL-3.0-or-later

## Component Contract

- **Provides:** `uclampset`, `utilization-clamping`
- **Depends on:** none declared
- **Test evidence:** `cargo test: 8 lib + 17 CLI tests green; 105-invocation differential vs util-linux 2.41.3 byte-identical`
- **Next milestone:** publish to GitHub; registry + wiki sync

## Overview

Show or change the utilization clamping attributes of a task or the
system — a faithful Rust port of util-linux 2.41.3 `uclampset(1)`.

## Usage

```
uclampset [options]
uclampset [options] --pid <pid> | --system | <command> <arg>...
```

- `-m <value>` / `-M <value>` — set `util_min` / `util_max`
  (range `[0:1024]`; `-1` resets to the system default)
- `-p, --pid <pid>` — operate on an existing pid (`0` = self)
- `-s, --system` — operate on the system-wide sysctls
- `-a, --all-tasks` — all threads of the pid (requires `-p`)
- `-R, --reset-on-fork` — set the reset-on-fork sched flag
- `-v, --verbose` — display status information after a change
- no `-m`/`-M` → show current clamp values

Per-pid changes go through `sched_getattr`/`sched_setattr` with
`SCHED_FLAG_KEEP_POLICY | KEEP_PARAMS | UTIL_CLAMP_MIN |
UTIL_CLAMP_MAX`; system changes read/write
`/proc/sys/kernel/sched_util_clamp_{min,max}`. Exec mode sets the
clamp on self then `execvp`s; `execvp` failure exits 127 (ENOENT) or
126. The `+`-prefixed getopt stops at the first operand, matching the
reference.

## Verification

- `cargo test` — 8 lib + 17 CLI tests
- `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`
- Differential harness vs `/usr/bin/uclampset` (util-linux 2.41.3):
  105 invocations byte-identical on stdout+stderr+exit code,
  including getopt diagnostics, `strtos32` error taxonomy, the
  exec-mode stdio-buffering quirk (verbose output lost on successful
  `execvp`, flushed after the diagnostic on failure), and live
  multi-threaded `-a` iteration.

## See Also

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-uclampset)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
