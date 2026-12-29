# STATUS — SigmaOS-SigmaOS-uclampset

- **Status**: Implemented (Beta)
- **Upstream**: util-linux 2.41.3 `schedutils/uclampset.c` port
- **Engine**: `sched_getattr`/`sched_setattr` wrappers over the
  56-byte `struct sched_attr`; `SCHED_FLAG_*` semantics;
  `/proc/sys/kernel/sched_util_clamp_{min,max}` sysctl read/write
  (`fscanf("%u")` / bare-decimal write); `/proc/<pid>/comm` reader
  with `read_procfs_file` semantics (NUL→space, drop last byte);
  `/proc/<pid>/task` tid iteration in readdir order;
  `strtos32_or_err`-faithful parser (`ul_strtos64` + i32 range →
  EINVAL errx vs ERANGE err split); non-permuting (`+`) getopt_long
  with unique-prefix abbreviation.
- **Oracle parity**: 105/105 differential invocations byte-identical
  (stdout+stderr+rc) vs util-linux 2.41.3 — all modes, error paths,
  getopt diagnostics, live `-a` thread iteration, exec-mode
  buffering quirk.
- **Limits**: privileged paths (`-p` other users, `-s` writes) return
  kernel errno faithfully but succeed only with CAP_SYS_NICE; the
  dead-tid race inside `-a` iteration can reorder buffered stdout vs
  stderr in the reference (not reproducible deterministically).
