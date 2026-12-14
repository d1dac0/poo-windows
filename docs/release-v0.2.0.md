Portable, unsigned Windows 11 x64 build. Download **Poo-v0.2.0-windows-x64.exe** and **SHA256SUMS.txt**. No installer or Rust toolchain required.

### What’s new

- Browse groups storage by category and shows paths, file counts, eligibility, and cleanup consequences in a details panel.
- The cleanup preview groups files by what you’ll need to rebuild or download. A progress screen and results show what changed.
- Select **Browse → Worktrees → Codex worktrees** to see recognized Cargo and Android Gradle build output per linked checkout. These logical sizes are already included in the worktrees total. The breakdown is read-only and isn’t a cleanup recommendation or a check that a worktree is unused.

### Verify the download

Run this in PowerShell from the download folder:

```powershell
(Get-FileHash .\Poo-v0.2.0-windows-x64.exe -Algorithm SHA256).Hash -eq ((Get-Content .\SHA256SUMS.txt -First 1) -split ' ')[0]
```

Cleanup bypasses the Recycle Bin. **Remove** is a separate whole-folder action. Review the plan and back up important files before deleting anything.

Based on [Poo](https://github.com/morajabi/poo) by Mo Rajabi. See the attached MIT license.
