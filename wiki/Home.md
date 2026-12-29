# SigmaOS-uclampset

Show or change CPU utilization clamping attributes: sched_getattr/sched_setattr per-pid/thread, system-wide sysctl mode, exec-mode clamp injection, strtos32-faithful parsing, non-permuting getopt_long (util-linux uclampset port)

## Overview

`SigmaOS-uclampset` — Show or change CPU utilization clamping attributes: sched_getattr/sched_setattr per-pid/thread, system-wide sysctl mode, exec-mode clamp injection, strtos32-faithful parsing, non-permuting getopt_long (util-linux uclampset port). It follows the fleet-wide
engineering principles: single responsibility, fail-fast errors, secure
defaults, AAA-tested code, and SigmaOS identity only.

## Component Contract

See `COMPONENT.toml` for the machine-readable contract (`provides`,
`depends_on`, maturity). See `AGENTS.md` for agent/contributor rules.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector and registry
