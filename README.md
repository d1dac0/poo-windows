# Poo for Windows

A standalone Rust and [GPUI](https://github.com/zed-industries/gpui) prototype based on the [Poo Overview](https://github.com/morajabi/poo/blob/main/docs/images/overview.png). Original design by Mo Rajabi, MIT. This project uses a Windows scanner and a GPUI interface. It does not load macOS rules or require the Swift app.

## Run

Use Windows 11 with Rustup, Rust 1.100.0 MSVC and Visual Studio C++ build tools. Run `cargo run --locked` in this folder. Run `cargo test --locked` for the temporary-directory cleanup tests.

1. Wait for Scan complete. Click a row to inspect the folder in Explorer.
2. Choose Clean to review paths, counts and sizes. Use a category Clean button to limit the preview. Review shows retained and eligible amounts. More plans switches between 30 days (default) and 7 days, triggering a fresh scan.
3. Cancel to keep everything. Clean permanently bypasses the Recycle Bin. Close package managers first.

The preview lists every selected file, 20 per page. Eligible files include stale npm logs, pip HTTP entries and cached wheels, NuGet HTTP data, and recognized Rust scratch objects. Stop builds before cleaning. Only generated incremental compiler files in idle Cargo targets qualify. Poo checks Cargo locks and rechecks the age of the entire target before deletion. Custom files, build products outside incremental caches and active targets stay protected. Removed caches may need rebuilding or downloading. The completion report shows the observed free-space change on the profile volume, which can include concurrent writes. Incomplete scans of a folder exclude it from cleanup. Last modified is the newest file modification in the folder. Last use is unknown because Windows access times cannot establish actual use. The blue segment has a three-pixel minimum for visibility. The numeric label is the eligible logical size. A cleanup rechecks paths, lengths and timestamps. Age is a heuristic and does not establish that a file is idle. The scanner skips reparse points. No automatic cleaning, network requests or background service. Ask copies a question locally when requested.

## Remove whole folders

Choose Review on a category, then Remove on a row. Poo shows one confirmation for that folder and empties it in place, keeping the folder itself. Files in use are skipped and counted. Links and junctions are removed as links and never followed. Removal only runs on these fixed locations and refuses if the folder moved or is redirected.

| Folder | What you lose |
| --- | --- |
| uv cache, pnpm store, Gradle caches, Cargo registry, NuGet packages | Nothing permanent. The next install or build downloads again and needs a network connection. Packages from a private feed need access to that feed. |
| Temporary files | Everything in Temp, including files other apps wrote recently. |
| Codex worktrees | Files that Git ignores, such as `.env`. Poo runs Git in every worktree first and removes nothing unless all of them have no uncommitted changes and no commits missing from a remote. It then runs `git worktree prune` in the main repositories. |
| Device backups | Every Apple device backup in the folder. This cannot be restored. |

Inspect Docker also offers unused images, unnamed volumes and all unused volumes, each with its own confirmation. Volume removal has no age filter because Docker has none. Compact disk stops Docker Desktop and every WSL distribution, asks Windows for administrator rights, runs diskpart `compact vdisk` on the Docker disk file, and starts Docker again if it was running. Compacting deletes nothing inside Docker. It returns space that earlier removals freed.

## Scope

The main window uses decimal GB and reports available space on the profile volume. Docker Desktop storage uses Windows allocated bytes, with logical size shown separately. Other folders use logical sizes. Hard links and redirected folders can distort the breakdown. Inspect Docker runs a read-only system df query against the local Docker Desktop Linux pipe. Docker estimates overlap and are excluded from the cleanup total. Other files is an estimate. A scan covers known default locations, including direct projects under source/repos, Codex worktrees and Apple/MobileSync/Backup. No container removal, backup restoration or tray integration is included. Browse and category views reuse the same list with full paths. Fonts and icons come from Windows.

## Isolated Windows UI test

Run `cargo build --locked` and then `./dev/window-test.ps1` in PowerShell. The script creates a disposable profile under `target/ui-tests`. It checks the child PID and HWND before sending messages, opens behind other apps without activation, and uses PrintWindow for each capture. It exercises Ask, More plans, the preview, Escape, scrolling, a two-file fixture cleanup, and cancelling then confirming removal of the fixture Temp folder. Screenshots stay in the ignored test directory and may include local paths.

## Development workflow

Use [GitHub Issues](https://github.com/d1dac0/poo-windows/issues) for stories and acceptance criteria. Plan two-week iterations in [Milestones](https://github.com/d1dac0/poo-windows/milestones).

1. Select stories from [backlog](https://github.com/d1dac0/poo-windows/issues?q=is%3Aopen+label%3Abacklog), assign the sprint milestone and change the label to **ready**.
2. Move a story to **in progress** when work starts. Open a linked pull request and move it to **review**.
3. Close the story after merge when its acceptance criteria pass, the Windows build and tests succeed, and UI changes include screenshots. Test deletion only with disposable fixtures.

At sprint end, review completed stories, record blockers and return unfinished work to the backlog for prioritization.

The Windows icon packages [the original artwork](https://github.com/morajabi/poo/blob/main/docs/images/icon.png) by Mo Rajabi under the MIT license.
