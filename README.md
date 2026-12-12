# Poo for Windows

A standalone Rust and [GPUI](https://github.com/zed-industries/gpui) prototype based on the [Poo Overview](https://github.com/morajabi/poo/blob/main/docs/images/overview.png). Original design by Mo Rajabi, MIT. This project uses a Windows scanner and a GPUI interface. It does not load macOS rules or require the Swift app.

## Run

Use Windows 11 with Rustup, Rust 1.100.0 MSVC and Visual Studio C++ build tools. Run `cargo run --locked` in this folder. Run `cargo test --locked` for the temporary-directory cleanup tests.

1. Wait for Scan complete. Click a row to inspect the folder in Explorer.
2. Choose Clean to review paths, counts and sizes. Use a category Clean button to limit the preview. Review shows retained and eligible amounts. More plans switches between 30 days (default) and 7 days, triggering a fresh scan.
3. Cancel to keep everything. Clean permanently bypasses the Recycle Bin. Close package managers first.

Only npm .log files, pip HTTP cache keys and bodies, and NuGet HTTP .dat files older than the selected cutoff in their default LocalAppData folders can be offered. Incomplete scans of a folder exclude it from cleanup. Last modified is the newest file modification in the folder. Last use is unknown because Windows access times cannot establish actual use. The blue segment has a three-pixel minimum for visibility. The numeric label is the eligible logical size. A cleanup rechecks paths, lengths and timestamps. Age is a heuristic and does not establish that a file is idle. The scanner skips reparse points. No automatic cleaning, network requests or background service. Ask copies a question locally when requested.

## Scope

The main window uses decimal GB and reports available space on the profile volume. Folder totals are logical lengths, so sparse Docker disks, hard links and redirected folders can distort the breakdown. Other files is an estimate. A scan covers known default locations, including direct projects under source/repos, Codex worktrees and Apple/MobileSync/Backup. No Docker prune, worktree deletion, backup restoration or tray integration is included. Browse and category views reuse the same list with full paths. Fonts and icons come from Windows.

## Development workflow

Use [GitHub Issues](https://github.com/d1dac0/poo-windows/issues) for stories and acceptance criteria. Plan two-week iterations in [Milestones](https://github.com/d1dac0/poo-windows/milestones).

1. Select stories from [backlog](https://github.com/d1dac0/poo-windows/issues?q=is%3Aopen+label%3Abacklog), assign the sprint milestone and change the label to **ready**.
2. Move a story to **in progress** when work starts. Open a linked pull request and move it to **review**.
3. Close the story after merge when its acceptance criteria pass, the Windows build and tests succeed, and UI changes include screenshots. Test deletion only with disposable fixtures.

At sprint end, review completed stories, record blockers and return unfinished work to the backlog for prioritization.

The Windows icon packages [the original artwork](https://github.com/morajabi/poo/blob/main/docs/images/icon.png) by Mo Rajabi under the MIT license.
