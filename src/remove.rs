//! Whole-folder removal. Each location is fixed, confirmed in the UI and emptied in place.
use crate::scan::allowed;
use std::{
    fs,
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Cache,
    Temp,
    Worktrees,
    Backups,
}
// Title, kind, under LOCALAPPDATA (else USERPROFILE), relative path. Must match scan.rs.
const ROOTS: [(&str, Kind, bool, &str); 8] = [
    ("uv cache", Kind::Cache, true, "uv/cache"),
    ("pnpm store", Kind::Cache, true, "pnpm/store"),
    ("Gradle caches", Kind::Cache, false, ".gradle/caches"),
    ("Cargo registry", Kind::Cache, false, ".cargo/registry"),
    ("NuGet packages", Kind::Cache, false, ".nuget/packages"),
    ("Temporary files", Kind::Temp, true, "Temp"),
    (
        "Codex worktrees",
        Kind::Worktrees,
        false,
        ".codex/worktrees",
    ),
    (
        "Device backups",
        Kind::Backups,
        false,
        "Apple/MobileSync/Backup",
    ),
];
pub fn kind(title: &str) -> Option<Kind> {
    ROOTS.iter().find(|r| r.0 == title).map(|r| r.1)
}
pub fn caution(kind: Kind) -> &'static str {
    match kind {
        Kind::Cache => {
            "The next install or build downloads these packages again and needs a network connection. Close IDEs and package managers first. Files in use are skipped. This bypasses the Recycle Bin."
        }
        Kind::Temp => {
            "Removes everything in Temp, including files other apps wrote recently. Files in use are skipped. This bypasses the Recycle Bin."
        }
        Kind::Worktrees => {
            "Poo first checks every worktree with Git and removes nothing if any has uncommitted changes or commits missing from its remote. Files that Git ignores, such as .env, are lost. This bypasses the Recycle Bin."
        }
        Kind::Backups => {
            "Deletes every device backup in this folder. If the device is lost, erased or replaced, this data cannot be restored. This bypasses the Recycle Bin."
        }
    }
}
/// Empties the known folder for `title`. Returns removed files and skipped entries.
pub fn run(title: &str, path: &Path) -> Result<(u64, u64), String> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let (Some(home), Some(local)) = (home, local) else {
        return Err("The profile folders are unavailable.".into());
    };
    run_in(title, path, &home, &local)
}
fn run_in(title: &str, path: &Path, home: &Path, local: &Path) -> Result<(u64, u64), String> {
    let Some(&(_, kind, in_local, relative)) = ROOTS.iter().find(|r| r.0 == title) else {
        return Err("This folder cannot be removed from Poo.".into());
    };
    let expected: PathBuf = if in_local { local } else { home }
        .join(relative)
        .components()
        .collect();
    if path != expected || !path.is_dir() || !allowed(path, path) {
        return Err("The folder moved or is redirected. Refresh and review it again.".into());
    }
    let mut repos = vec![];
    if kind == Kind::Worktrees {
        repos = worktree_check(path)?;
    }
    let mut n = (0, 0);
    remove_tree(path, &mut n);
    for common in repos {
        // Let the main repository forget the worktrees that no longer exist.
        let _ = git(None, &[&format!("--git-dir={common}"), "worktree", "prune"]);
    }
    Ok(n)
}
/// Deletes the contents of `dir` without following links. True when `dir` ends up empty.
fn remove_tree(dir: &Path, n: &mut (u64, u64)) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        n.1 += 1;
        return false;
    };
    let mut empty = true;
    for entry in entries {
        let meta = entry
            .as_ref()
            .ok()
            .and_then(|e| fs::symlink_metadata(e.path()).ok());
        let (Ok(entry), Some(meta)) = (entry, meta) else {
            n.1 += 1;
            empty = false;
            continue;
        };
        let path = entry.path();
        let attributes = meta.file_attributes();
        let (folder, link) = (attributes & 0x10 != 0, attributes & 0x400 != 0);
        let done = if folder && !link {
            // A folder that still holds skipped entries stays, and those were counted already.
            let emptied = remove_tree(&path, n);
            let removed = emptied && unlink(&path, true, attributes & 1 != 0);
            if emptied && !removed {
                n.1 += 1
            }
            removed
        } else {
            // Junctions and symlinks are removed as links. Their targets are never opened.
            let removed = unlink(&path, folder, attributes & 1 != 0 && !link);
            if removed {
                n.0 += 1
            } else {
                n.1 += 1
            }
            removed
        };
        empty &= done;
    }
    empty
}
fn unlink(path: &Path, folder: bool, read_only: bool) -> bool {
    let remove = || {
        if folder {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        }
    };
    if remove().is_ok() {
        return true;
    }
    // Cargo and Git mark cached sources read-only.
    if read_only && let Ok(meta) = fs::metadata(path) {
        let mut permissions = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        return fs::set_permissions(path, permissions).is_ok() && remove().is_ok();
    }
    false
}
fn git(dir: Option<&Path>, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    if let Some(dir) = dir {
        command.arg("-C").arg(dir);
    }
    let output = command
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
fn find_worktrees(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if dir.join(".git").exists() {
        found.push(dir.to_owned());
        return;
    }
    if depth == 0 {
        return;
    }
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry
            .metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
        {
            find_worktrees(&entry.path(), depth - 1, found)
        }
    }
}
/// Refuses unless every folder is a clean, fully pushed Git worktree. Returns their repositories.
fn worktree_check(root: &Path) -> Result<Vec<String>, String> {
    let mut repos = vec![];
    for entry in fs::read_dir(root).map_err(|_| "The worktree folder cannot be read.")? {
        let entry = entry.map_err(|_| "The worktree folder cannot be read.")?;
        if !entry.metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let mut found = vec![];
        find_worktrees(&entry.path(), 2, &mut found);
        if found.is_empty() {
            return Err(format!("{name} is not a recognized Git worktree."));
        }
        for tree in found {
            let Some(status) = git(Some(&tree), &["status", "--porcelain"]) else {
                return Err(format!("Git could not read {name}. Is Git installed?"));
            };
            if !status.is_empty() {
                return Err(format!("{name} has uncommitted changes."));
            }
            let ahead = git(
                Some(&tree),
                &["log", "--oneline", "-1", "HEAD", "--not", "--remotes"],
            );
            if ahead.is_none_or(|log| !log.is_empty()) {
                return Err(format!("{name} has commits that are not on a remote."));
            }
            if let Some(common) = git(
                Some(&tree),
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            ) && !repos.contains(&common)
            {
                repos.push(common)
            }
        }
    }
    Ok(repos)
}

#[cfg(test)]
fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("poo-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("AppData/Local")).unwrap();
    dir
}
#[test]
fn empties_only_the_known_folder() {
    let home = fixture("remove");
    let local = home.join("AppData/Local");
    let root: PathBuf = home.join(".cargo/registry").components().collect();
    fs::create_dir_all(root.join("src/crate")).unwrap();
    let locked = root.join("src/crate/lib.rs");
    fs::write(&locked, "data").unwrap();
    let mut permissions = fs::metadata(&locked).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&locked, permissions).unwrap();
    fs::write(root.join("index.bin"), "data").unwrap();
    // A junction inside the cache must not lead the removal to files outside it.
    let outside = home.join("personal");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep.txt"), "keep").unwrap();
    let junction = Command::new("cmd.exe")
        .args(["/c", "mklink", "/J"])
        .arg(root.join("link"))
        .arg(&outside)
        .creation_flags(0x08000000)
        .output()
        .unwrap();
    assert!(junction.status.success());

    assert_eq!(kind("Cargo registry"), Some(Kind::Cache));
    assert_eq!(kind("Downloads"), None);
    assert!(run_in("Downloads", &root, &home, &local).is_err());
    assert!(run_in("Cargo registry", &outside, &home, &local).is_err());
    assert!(run_in("uv cache", &root, &home, &local).is_err());
    assert!(locked.exists());

    assert_eq!(run_in("Cargo registry", &root, &home, &local), Ok((3, 0)));
    assert!(root.is_dir());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    assert_eq!(fs::read(outside.join("keep.txt")).unwrap(), b"keep");
    fs::remove_dir_all(home).unwrap();
}
#[test]
fn skips_files_in_use() {
    use std::os::windows::fs::OpenOptionsExt;
    let home = fixture("busy");
    let local = home.join("AppData/Local");
    let root: PathBuf = local.join("Temp").components().collect();
    fs::create_dir_all(root.join("app")).unwrap();
    fs::write(root.join("old.tmp"), "data").unwrap();
    let busy = root.join("app/open.tmp");
    fs::write(&busy, "data").unwrap();
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&busy)
        .unwrap();
    assert_eq!(run_in("Temporary files", &root, &home, &local), Ok((1, 1)));
    assert!(busy.exists());
    drop(handle);
    assert_eq!(run_in("Temporary files", &root, &home, &local), Ok((1, 0)));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    fs::remove_dir_all(home).unwrap();
}
#[test]
fn keeps_worktrees_with_unsaved_work() {
    let home = fixture("worktrees");
    let local = home.join("AppData/Local");
    let root: PathBuf = home.join(".codex/worktrees").components().collect();
    let tree = root.join("issue-1/demo");
    let remote = home.join("remote.git");
    let main = home.join("main");
    fs::create_dir_all(root.join("issue-1")).unwrap();
    let run = |dir: &Path, args: &[&str]| {
        let identity = [
            "-c",
            "user.name=Poo",
            "-c",
            "user.email=poo@example.invalid",
        ];
        assert!(
            git(Some(dir), &[&identity[..], args].concat()).is_some(),
            "git {args:?}"
        )
    };
    run(&home, &["init", "--bare", "-q", remote.to_str().unwrap()]);
    run(&home, &["init", "-q", main.to_str().unwrap()]);
    fs::write(main.join("a.txt"), "a").unwrap();
    run(&main, &["add", "a.txt"]);
    run(&main, &["commit", "-q", "-m", "first"]);
    run(
        &main,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    run(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "work",
            tree.to_str().unwrap(),
        ],
    );
    let remove = || run_in("Codex worktrees", &root, &home, &local);

    // Nothing is on the remote yet.
    assert!(remove().unwrap_err().contains("not on a remote"));
    run(&tree, &["push", "-q", "origin", "work"]);
    run(&tree, &["fetch", "-q", "origin"]);
    fs::write(tree.join("draft.txt"), "draft").unwrap();
    assert!(remove().unwrap_err().contains("uncommitted"));
    assert!(tree.join("a.txt").exists());
    fs::remove_file(tree.join("draft.txt")).unwrap();
    fs::create_dir(root.join("notes")).unwrap();
    assert!(remove().unwrap_err().contains("not a recognized"));
    fs::remove_dir(root.join("notes")).unwrap();

    let (removed, skipped) = remove().unwrap();
    assert!(removed >= 2);
    assert_eq!(skipped, 0);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    assert!(main.join("a.txt").exists());
    assert_eq!(
        git(Some(&main), &["worktree", "list"])
            .unwrap()
            .lines()
            .count(),
        1
    );
    fs::remove_dir_all(home).unwrap();
}
