//! Read-only estimates, shown inside the existing Codex worktrees item.
//! Never contributes files to a cleanup plan or bytes to the scan total.
use std::{
    collections::HashSet,
    fs, io,
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const REPARSE_POINT: u32 = 0x400;

#[derive(Default)]
pub struct Breakdown {
    pub worktrees: Vec<Worktree>,
    pub partial: bool,
}

pub struct Worktree {
    pub path: PathBuf,
    pub outputs: Vec<OutputSize>,
    pub partial: bool,
}

pub struct OutputSize {
    pub relative_path: &'static str,
    pub bytes: u64,
}

fn plain_dir(meta: &fs::Metadata) -> bool {
    meta.is_dir() && meta.file_attributes() & REPARSE_POINT == 0
}

fn plain_file(worktree: &Path, relative: &str) -> bool {
    let path = worktree.join(relative);
    crate::scan::allowed(worktree, &path) && fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn git(worktree: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new("git")
        .arg("-C")
        .arg(worktree)
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .output()
}

// Only consider Git-ignored directories with no tracked entries beneath them.
// Failure to inspect the index or ignore rules is not an empty result.
fn ignored_untracked(worktree: &Path, path: &str) -> Result<bool, ()> {
    let dir = format!("{path}/");
    let ignored = git(worktree, &["check-ignore", "-q", "--", &dir]).map_err(|_| ())?;
    match ignored.status.code() {
        Some(1) => return Ok(false),
        Some(0) => {}
        _ => return Err(()),
    }
    let tracked = git(worktree, &["ls-files", "-z", "--", &dir]).map_err(|_| ())?;
    if !tracked.status.success() {
        return Err(());
    }
    Ok(tracked.stdout.is_empty())
}

/// Collect the actual checkout directories, not their Codex slot folders.
/// The depth limit matches the existing worktree review's layout; don't
/// descend into source once a Git marker is seen.
fn discover(path: &Path, depth: usize, result: &mut Breakdown) {
    if depth < 3 {
        match fs::symlink_metadata(path.join(".git")) {
            Ok(m) if m.is_file() && m.file_attributes() & REPARSE_POINT == 0 => {
                result.worktrees.push(measure(path));
                return;
            }
            Ok(_) => {
                result.partial = true;
                return;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                result.partial = true;
                return;
            }
        }
    }
    if depth == 0 {
        result.partial = true;
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        result.partial = true;
        return;
    };
    for entry in entries {
        match entry.and_then(|e| fs::symlink_metadata(e.path()).map(|m| (e.path(), m))) {
            Ok((p, m)) if plain_dir(&m) => discover(&p, depth - 1, result),
            Ok((_, m)) if m.file_attributes() & REPARSE_POINT != 0 => result.partial = true,
            Ok(_) => {}
            Err(_) => result.partial = true,
        }
    }
}

fn linked_checkout(worktree: &Path) -> bool {
    let Ok(output) = git(
        worktree,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
            "--show-prefix",
        ],
    ) else {
        return false;
    };
    // The prefix is empty only at the checkout root. A separate Git
    // directory (for example, a submodule) is not a linked worktree.
    let mut lines = output.stdout.split(|b| *b == b'\n');
    let trim_cr = |line: &[u8]| line.len() - usize::from(line.ends_with(b"\r"));
    let (Some(dir), Some(common), Some(prefix)) = (lines.next(), lines.next(), lines.next()) else {
        return false;
    };
    let dir = &dir[..trim_cr(dir)];
    let common = &common[..trim_cr(common)];
    output.status.success()
        && !dir.is_empty()
        && !common.is_empty()
        && dir != common
        && trim_cr(prefix) == 0
}

fn measure(worktree: &Path) -> Worktree {
    let mut result = Worktree {
        path: worktree.to_owned(),
        outputs: vec![],
        partial: false,
    };
    if !crate::scan::allowed(worktree, worktree) || !linked_checkout(worktree) {
        result.partial = true;
        return result;
    }

    let cargo = plain_file(worktree, "Cargo.toml");
    let android = (plain_file(worktree, "android/settings.gradle.kts")
        || plain_file(worktree, "android/settings.gradle"))
        && (plain_file(worktree, "android/app/build.gradle.kts")
            || plain_file(worktree, "android/app/build.gradle"));
    let mut seen = HashSet::new();
    for (recognized, relative_path) in [
        (cargo, "target"),
        (android, "android/.gradle"),
        (android, "android/app/build"),
    ] {
        if !recognized {
            continue;
        }
        let path = worktree.join(relative_path);
        match fs::symlink_metadata(&path) {
            Ok(m) if plain_dir(&m) && crate::scan::allowed(worktree, &path) => {}
            Ok(_) => {
                result.partial = true;
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                result.partial = true;
                continue;
            }
        }
        if relative_path == "target"
            && !(plain_file(worktree, "target/CACHEDIR.TAG")
                && plain_file(worktree, "target/.rustc_info.json"))
        {
            continue;
        }
        match ignored_untracked(worktree, relative_path) {
            Ok(true) => {
                let bytes = measure_output(worktree, &path, &mut seen, &mut result.partial);
                result.outputs.push(OutputSize {
                    relative_path,
                    bytes,
                });
            }
            Ok(false) => {}
            Err(()) => result.partial = true,
        }
    }
    result
}

fn measure_output(
    worktree: &Path,
    output: &Path,
    seen: &mut HashSet<crate::scan::Identity>,
    partial: &mut bool,
) -> u64 {
    let mut bytes: u64 = 0;
    let mut todo = vec![output.to_owned()];
    while let Some(path) = todo.pop() {
        if !crate::scan::allowed(worktree, &path) {
            *partial = true;
            continue;
        }
        let Ok(entries) = fs::read_dir(&path) else {
            *partial = true;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                *partial = true;
                continue;
            };
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                *partial = true;
                continue;
            };
            if meta.file_attributes() & REPARSE_POINT != 0 {
                *partial = true;
            } else if meta.is_dir() {
                todo.push(path);
            } else if meta.is_file() {
                // Exclude files with another hard link, including links outside
                // this worktree. Counting them can overstate reclaimable space.
                match crate::scan::single_link_file(&path) {
                    Some(Some((id, len))) if seen.insert(id) => bytes = bytes.saturating_add(len),
                    Some(_) => {}
                    None => *partial = true,
                }
            }
        }
    }
    bytes
}

pub fn inspect(root: &Path) -> Breakdown {
    let mut result = Breakdown::default();
    if fs::symlink_metadata(root).is_ok_and(|m| plain_dir(&m)) && crate::scan::allowed(root, root) {
        discover(root, 3, &mut result);
        result.worktrees.sort_by(|a, b| a.path.cmp(&b.path));
    } else {
        result.partial = true;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let name = format!(
                "poo-cache-preview-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let path = std::env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run_git(at: &Path, args: &[&str]) -> Vec<u8> {
        let o = git(at, args).unwrap();
        assert!(o.status.success(), "{args:?}: {}", o.status);
        o.stdout
    }

    fn write(root: &Path, path: &str, data: &[u8]) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    #[test]
    fn separates_two_linked_worktrees_and_leaves_files_and_index_untouched() {
        let fixture = Fixture::new();
        let base = fixture.0.join("source repository");
        let root = fixture.0.join("worktrees");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&root).unwrap();
        run_git(&base, &["init"]);
        run_git(&base, &["config", "user.name", "Poo test"]);
        run_git(&base, &["config", "user.email", "test@example.invalid"]);
        write(&base, "android/settings.gradle.kts", b"");
        write(&base, "android/app/build.gradle.kts", b"");
        write(&base, "Cargo.toml", b"");
        write(
            &base,
            ".gitignore",
            b"/target/\n/android/.gradle/\n/android/app/build/\n/android/local.properties\n/android/app/*.jks\n",
        );
        run_git(&base, &["add", "."]);
        run_git(&base, &["commit", "-m", "Initial fixture"]);

        for (slot, payload) in [("a", b"alpha".as_slice()), ("b", b"longer")] {
            let parent = root.join(slot);
            fs::create_dir(&parent).unwrap();
            let checkout = parent.join("checkout");
            run_git(
                &base,
                &["worktree", "add", "--detach", checkout.to_str().unwrap()],
            );
            write(&checkout, "android/app/build/proof.apk", payload);
            write(&checkout, "android/.gradle/state", b"123");
            write(&checkout, "android/local.properties", b"keep local");
            write(&checkout, "android/app/key.jks", b"keep signing");
            if slot == "a" {
                // A multiply linked file isn't separately reclaimable.
                fs::hard_link(
                    checkout.join("android/app/key.jks"),
                    checkout.join("android/app/build/linked.key"),
                )
                .unwrap();
                // An ignored target without Cargo's build markers isn't recognized.
                write(&checkout, "target/handwritten.txt", b"do not count");
            } else {
                // A tracked descendant excludes this entire candidate.
                run_git(&checkout, &["add", "-f", "android/.gradle/state"]);
                write(&checkout, "target/CACHEDIR.TAG", b"tag");
                write(&checkout, "target/.rustc_info.json", b"{}");
                write(&checkout, "target/debug/output", b"123456");
            }
        }
        let a = root.join("a/checkout");
        let b = root.join("b/checkout");
        let before_a = run_git(&a, &["status", "--porcelain", "-z"]);
        let before_b = run_git(&b, &["status", "--porcelain", "-z"]);
        let preview = inspect(&root);
        assert!(!preview.partial);
        assert_eq!(preview.worktrees.len(), 2);
        let scopes: Vec<_> = preview
            .worktrees
            .iter()
            .map(|w| {
                assert!(!w.partial);
                w.outputs
                    .iter()
                    .map(|output| (output.relative_path, output.bytes))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            scopes[0],
            [("android/.gradle", 3), ("android/app/build", 5)]
        );
        assert_eq!(scopes[1], [("target", 11), ("android/app/build", 6)]);
        assert_eq!(
            fs::read(a.join("android/app/build/proof.apk")).unwrap(),
            b"alpha"
        );
        assert_eq!(
            fs::read(a.join("android/app/key.jks")).unwrap(),
            b"keep signing"
        );
        assert_eq!(
            fs::read(b.join("android/local.properties")).unwrap(),
            b"keep local"
        );
        assert_eq!(
            fs::read(a.join("android/app/build/linked.key")).unwrap(),
            b"keep signing"
        );
        assert_eq!(run_git(&a, &["status", "--porcelain", "-z"]), before_a);
        assert_eq!(run_git(&b, &["status", "--porcelain", "-z"]), before_b);
    }

    #[test]
    fn unverifiable_git_marker_is_partial_instead_of_zero() {
        let fixture = Fixture::new();
        write(&fixture.0, "slot/repo/.git", b"not a valid git marker");
        let preview = inspect(&fixture.0);
        assert_eq!(preview.worktrees.len(), 1);
        assert!(preview.worktrees[0].partial);
        assert!(preview.worktrees[0].outputs.is_empty());
    }
}
