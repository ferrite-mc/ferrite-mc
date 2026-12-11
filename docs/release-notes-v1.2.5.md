# Ferrite 1.2.5

> A packaging and benchmark-UI release. The data fetcher and the converters are now
> subcommands of `ferrite-server`, and the desktop benchmark fills its comparison panel again.
> No performance changes; benchmarks were not re-run for this version.

## Changed

- **One server binary.** `ferrite-fetch`, `ferrite-convert` and `ferrite-plugin-convert` are no
  longer shipped as separate files:

  | Before | Now |
  |---|---|
  | `ferrite-fetch` | `ferrite-server fetch` |
  | `ferrite-convert <mode> ...` | `ferrite-server convert <mode> ...` |
  | `ferrite-plugin-convert <mode> ...` | `ferrite-server plugin-convert <mode> ...` |

  Scripts that call the old names need updating. The desktop launcher's Tools section and the
  Docker image already use the new form. `ferrite-bench` is still a separate binary.
- On Windows, `ferrite-server.exe` is a GUI-subsystem program, so PowerShell does not wait for a
  subcommand typed directly. Append `| Out-Host` to wait for it. Redirected output works as usual.

## Fixed

- The benchmark app left "My PC" empty in the official-record comparison, the KPI cards and the
  run history because it could not read the harness summary line.
