# Phase 6: crash hardening (branch `feat/p6-hardening`)

Planned by Opus on 2026-12-07. Sonnet builds one chunk per commit; Haiku checks each chunk.

## User decisions (2026-12-07)
- Logs never contain file names or paths, even with diagnostic logging on (log ZIP too).
- Scanning may run at Windows background priority (beta 3: background priority on Low only); report generation must not be slowed.
- Bundle OFL fallback fonts (Noto) so the PDF works without Segoe UI.
- Command ACL, Windows-version guard and third-party notices are part of Phase 6.
- 6.D virtual list dropped: results already page 100 groups at a time; C2 proves 200k files is fast.
- Generated `ui/app/vendor/tailwind.css` is committed.

## Chunks (in order)
| Id | Chunk | Check |
|---|---|---|
| C1 | Fatal start-up message box (`platform::fatal::show`) instead of `expect` | clippy clean; no `expect("error while building` |
| C2 | 200,000-file storage query timing test | `cargo test --release -p storage two_hundred` |
| C3 | IPC limits: ≤64 roots, path length cap, licence key/org length caps | unit tests in `clearvault-ca` |
| C4 | Panic hook + crash notes (version, time, thread, file:line, redacted; keep last 20) | redaction unit test |
| C5 | Diagnostic logging via `tracing` (daily files, keep 7, redacted, switch in Settings) | off → no log file; on → redacted file |
| C6 | Log ZIP export from Settings | zip entries contain no `:\` |
| C7 | Background scan pool: built once at start-up, background priority (beta 3: background priority on Low only), scan runs inside `install`; global pool stays normal (reports unaffected); Low = 1 thread | platform/core-engine tests |
| C8 | Deny `unwrap`/`expect` outside tests (workspace clippy lints) | `cargo clippy --workspace --all-targets -- -D warnings` |
| C17 | Bundled Noto fallback fonts for PDF (Latin, Indic, Arabic, Hebrew; < 4 MB) | `cargo test --release -p reporting fonts` |
| C9 | Compiled Tailwind CSS (3.4.17) replaces the Play script | no `tailwind.js` refs; rebuild gives no diff |
| C10 | Inline scripts → files | no inline `<script>` |
| C11 | Inline styles → files | no `<style` / `style="` |
| C12 | Inline handlers → `data-on-*` delegation in `app.js` | no `on(click|change|input)=`; action-name check script |
| C13 | Strict CSP in `tauri.conf.json` | release build ok; manual click-through |
| C14 | Command ACL (one `allow-*` per command) | release build ok |
| C15 | Windows version guard (app + MSI condition, build < 14393) | parser unit test |
| C16 | Notices: Tailwind, Material Symbols, Noto; bundle + About | notices grep |

## Manual checks (user)
- Before/after screenshots of the 10 main screens (C9–C12).
- CSP click-through of every screen (C13).
- 6.E load test on the Server 2016 box.
