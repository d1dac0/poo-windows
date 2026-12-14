# Poo for Windows

Poo finds the folders that take disk space on a Windows developer machine and removes what you confirm. It is a standalone Rust and [GPUI](https://github.com/zed-industries/gpui) prototype based on the [Poo Overview](https://github.com/morajabi/poo/blob/main/docs/images/overview.png). Original design by Mo Rajabi, MIT. This project uses a Windows scanner and a GPUI interface. It does not load macOS rules or require the Swift app.

Poo offers three kinds of cleanup. Each one needs a confirmation, and each one bypasses the Recycle Bin.

| Action | What it removes |
| --- | --- |
| Clean | Old generated files inside a few caches and build folders. |
| Remove | Everything inside one known folder, such as a package cache, Temp or device backups. |
| Docker | Build cache, images and volumes that nothing uses. Compact disk then returns the space to Windows. |

Nothing runs on its own. Poo has no background service, no scheduled cleaning and no network requests.

## Download

Download the [Windows x64 executable and checksum](https://github.com/d1dac0/poo-windows/releases/latest). Run the executable on Windows 11. No installer or Rust toolchain is required. The binary is unsigned. Verify the SHA-256 digest with PowerShell before running it.

```powershell
Get-FileHash .\Poo-v0.2.0-windows-x64.exe -Algorithm SHA256
```

Start with **Clean** to review individual files. **Remove** applies to the entire selected folder, including recent files. Confirm only after reviewing its contents.

## Build from source

Use Windows 11 with Rustup, Rust 1.100.0 MSVC and Visual Studio C++ build tools.

1. Run `cargo run --locked` in this folder.
2. Wait for Scan complete. The scan walks up to four folders at once.
3. Click a row to open that folder in Explorer.

Run `cargo test --locked` for the tests. They use disposable folders under the system Temp folder.

## Clean old files

1. Choose Clean to review paths, counts and sizes. A category Clean button limits the preview to that category.
2. Check the preview. It lists every selected file, 20 per page.
3. Choose Clean permanently, or Cancel to keep everything.

More plans switches the minimum age between 30 days (default) and 7 days and starts a fresh scan. Review on a category shows retained and eligible amounts.

Eligible files:

- npm logs
- pip HTTP entries and cached wheels
- NuGet HTTP data
- Rust scratch objects in Temp
- Generated incremental compiler files in idle Cargo targets

Stop builds and close package managers first. Removed caches may need rebuilding or downloading.

Safeguards:

- Custom files, build products outside incremental caches and active targets stay protected.
- Poo checks Cargo locks and rechecks the age of the entire target before deletion.
- A cleanup rechecks each path, length and timestamp before deleting it.
- A folder with an incomplete scan is excluded from cleanup.
- The scanner skips reparse points.

Age is a heuristic and does not establish that a file is idle.

## Remove whole folders

1. Choose Review on a category.
2. Choose Remove on a row.
3. Read the confirmation for that folder, then choose Remove folder contents, or Cancel.

Poo empties the folder in place and keeps the folder itself. Files in use are skipped and counted. Links and junctions are removed as links and never followed. Removal only runs on these fixed locations and refuses if the folder moved or is redirected.

| Folder | What you lose |
| --- | --- |
| uv cache, pnpm store, Gradle caches, Cargo registry, NuGet packages | Nothing permanent. The next install or build downloads again and needs a network connection. Packages from a private feed need access to that feed. |
| Temporary files | Everything in Temp, including files other apps wrote recently. |
| Codex worktrees | Files that Git ignores, such as `.env`. Poo runs Git in every worktree first and removes nothing unless all of them have no uncommitted changes and no commits missing from a remote. It then runs `git worktree prune` in the main repositories. |
| Device backups | Every Apple device backup in the folder. This cannot be restored. |

## Docker

Choose Inspect Docker in Containers & VMs. It runs a read-only `system df` query against the local Docker Desktop Linux pipe. After a successful inspection Poo offers these removals, each with its own confirmation:

| Button | What Docker removes |
| --- | --- |
| Build cache | Build cache on the default builder that is older than the minimum age. |
| Dangling images | Untagged, unused images older than the minimum age. |
| Unused images | Every image that no container uses and that is older than the minimum age. |
| Unnamed volumes | Unnamed volumes that no container uses. |
| All unused volumes | Every volume that no container uses, named ones included. These often hold databases. |

Docker picks the matching items when the command runs, so Poo cannot list them first. Volume removal has no age filter because Docker has none. Poo never removes containers.

Removing data inside Docker does not shrink the Docker disk file on Windows. Compact disk does that:

1. It stops Docker Desktop and every WSL distribution, so running containers stop.
2. It asks Windows for administrator rights.
3. It runs diskpart `compact vdisk` on the Docker disk file. A console window shows progress for several minutes.
4. It starts Docker Desktop again if it was running.

Compacting deletes nothing inside Docker. It works with Docker stopped and does not need an inspection first.

## What the numbers mean

- The main window uses decimal GB and reports available space on the profile volume.
- Docker Desktop storage uses Windows allocated bytes, with logical size shown separately. Other folders use logical sizes.
- Hard links and redirected folders can distort the breakdown. Other files is an estimate.
- Docker estimates overlap and are excluded from the cleanup total.
- The blue segment has a three-pixel minimum for visibility. The numeric label is the eligible logical size.
- Last modified is the newest file modification in the folder. Last use is unknown because Windows access times cannot establish actual use.
- The completion report shows the observed free-space change on the profile volume, which can include concurrent writes.

## Scope

A scan covers known default locations, including direct projects under source/repos, Codex worktrees and Apple/MobileSync/Backup. Browse and category views reuse the same list with full paths. Ask copies a question with bucket totals to the clipboard when requested, with no paths or file names. Fonts and icons come from Windows.

In Browse, select **Codex worktrees** to see a read-only estimate of recognized
build output per linked checkout under the default Codex worktree location.
The estimate covers Git-ignored, untracked Cargo `target` and Android Gradle
`android/.gradle` and `android/app/build` folders with matching project markers.
It skips junctions, symbolic links, and multiply linked files. An incomplete
estimate is marked partial, not reported as zero. Sizes are logical bytes
already represented in the worktrees bucket; they are not eligible cleanup
sizes. Poo does not check active or pinned Codex chats for this preview.
The separate whole-folder **Remove** action is unchanged.


Backups lists individual device folders for review. Remove applies to all device backups together. History shows the last ten file cleanups from %LOCALAPPDATA%\Poo\cleanup.tsv. It stores timestamps, actions, counts and observed disk changes without file paths. Docker operations are excluded. Container removal, backup restoration and tray integration are unavailable.

## Isolated Windows UI test

Run `cargo build --locked` and then `./dev/window-test.ps1` in PowerShell. The script creates a disposable profile under `target/ui-tests`. It checks the child PID and HWND before sending messages, opens behind other apps without activation, and uses PrintWindow for each capture. It exercises Ask, More plans, the preview, Escape, scrolling, a two-file fixture cleanup, and cancelling then confirming removal of the fixture Temp folder. Pass -Portable after a release build to run a standalone copy with a system-only PATH. Screenshots stay in the ignored test directory and may include local paths.

## Development workflow

Use [GitHub Issues](https://github.com/d1dac0/poo-windows/issues) for stories and acceptance criteria. Plan two-week iterations in [Milestones](https://github.com/d1dac0/poo-windows/milestones).

1. Select stories from [backlog](https://github.com/d1dac0/poo-windows/issues?q=is%3Aopen+label%3Abacklog), assign the sprint milestone and change the label to **ready**.
2. Move a story to **in progress** when work starts. Open a linked pull request and move it to **review**.
3. Close the story after merge when its acceptance criteria pass, the Windows build and tests succeed, and UI changes include screenshots. Test deletion only with disposable fixtures.

At sprint end, review completed stories, record blockers and return unfinished work to the backlog for prioritization.

The Windows icon packages [the original artwork](https://github.com/morajabi/poo/blob/main/docs/images/icon.png) by Mo Rajabi under the MIT license.
