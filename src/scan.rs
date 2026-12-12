use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
pub const GROUPS: [(&str, &str, u32); 9] = [
    ("Windows & SDKs", "\u{e782}", 0x007aff),
    ("Build output", "\u{e90f}", 0xff8700),
    ("AI tools & models", "\u{e945}", 0xff3988),
    ("Containers & VMs", "\u{e7b8}", 0x00bdda),
    ("Package & tool caches", "\u{e7b8}", 0x00bbaa),
    ("Unclassified", "\u{e8b7}", 0x898990),
    ("Dependencies", "\u{e7b8}", 0x00c345),
    ("Worktrees", "\u{e8ab}", 0x9754ff),
    ("Logs, temp & trash", "\u{e74d}", 0xf6af00),
];
#[derive(Clone)]
pub struct File {
    path: PathBuf,
    modified: SystemTime,
    size: u64,
}
#[derive(Default)]
pub struct Item {
    pub title: String,
    pub group: usize,
    pub path: PathBuf,
    pub size: u64,
    pub files: Vec<File>,
    pub incomplete: bool,
    pub count: u64,
}
impl Item {
    pub fn eligible(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}
fn plain(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 0x400 == 0)
}
fn allowed(root: &Path, p: &Path) -> bool {
    p.starts_with(root) && p.ancestors().filter(|a| a.parent().is_some()).all(plain)
}
fn walk(i: &mut Item, p: &Path, clean: bool) {
    let Ok(dir) = fs::read_dir(p) else {
        i.incomplete = true;
        return;
    };
    for e in dir {
        let Ok(e) = e else {
            i.incomplete = true;
            continue;
        };
        let Ok(m) = e.metadata() else {
            i.incomplete = true;
            continue;
        };
        if m.file_attributes() & 0x400 != 0 {
            continue;
        }
        if m.is_dir() {
            walk(i, &e.path(), clean)
        } else if m.is_file() {
            i.count += 1;
            i.size += m.len();
            if clean
                && m.len() > 0
                && let Ok(modified) = m.modified()
                && modified
                    .elapsed()
                    .is_ok_and(|d| d > Duration::from_secs(30 * 86400))
            {
                i.files.push(File {
                    path: e.path(),
                    modified,
                    size: m.len(),
                });
            }
        }
    }
}
pub fn clean(items: Vec<(PathBuf, Vec<File>)>) -> usize {
    let mut skipped = 0;
    for (root, files) in items {
        for f in files {
            if !allowed(&root, &f.path)
                || !fs::symlink_metadata(&f.path).is_ok_and(|m| {
                    m.is_file() && m.len() == f.size && m.modified().ok() == Some(f.modified)
                })
                || fs::remove_file(&f.path).is_err()
            {
                skipped += 1
            }
        }
    }
    skipped
}
fn windows_path(path: &Path) -> PathBuf {
    path.components().collect()
}

#[test]
fn normalizes_explorer_paths() {
    for (mixed, expected) in [
        (
            r"C:\Users\Example\AppData\Local\Docker/wsl",
            r"C:\Users\Example\AppData\Local\Docker\wsl",
        ),
        (
            r"C:\Users\Example\source/repos\my project\target",
            r"C:\Users\Example\source\repos\my project\target",
        ),
        (r"\\server\share\a/b", r"\\server\share\a\b"),
    ] {
        assert_eq!(windows_path(Path::new(mixed)).as_os_str(), expected);
    }
}

pub fn scan(mut emit: impl FnMut(Item)) {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return;
    };
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return;
    };
    let mut add = |title: &str, group, path: PathBuf, clean| {
        let path = windows_path(&path);
        if !path.is_dir() || !allowed(&path, &path) {
            return;
        }
        let mut i = Item {
            title: title.into(),
            group,
            path: path.clone(),
            ..Default::default()
        };
        walk(&mut i, &path, clean);
        if i.size > 0 || i.incomplete {
            emit(i)
        }
    };
    for (name, g, p, c) in [
        ("npm logs", 8, "npm-cache/_logs", true),
        ("Crash dumps", 8, "CrashDumps", false),
        ("pip HTTP cache", 4, "pip/Cache/http-v2", true),
        ("Legacy pip HTTP cache", 4, "pip/Cache/http", true),
        ("npm cache", 4, "npm-cache/_cacache", false),
        ("uv cache", 4, "uv/cache", false),
        ("NuGet HTTP cache", 4, "NuGet/v3-cache", false),
        ("pnpm store", 4, "pnpm/store", false),
        ("Docker Desktop", 3, "Docker/wsl", false),
        ("Windows shader cache", 0, "D3DSCache", false),
    ] {
        add(name, g, local.join(p), c)
    }
    for (name, g, p) in [
        ("Ollama models", 2, ".ollama/models"),
        ("NuGet packages", 6, ".nuget/packages"),
        ("Gradle caches", 4, ".gradle/caches"),
        ("Cargo registry", 4, ".cargo/registry"),
        ("Downloads", 5, "Downloads"),
        ("Device backups", 5, "Apple/MobileSync/Backup"),
        ("Codex worktrees", 7, ".codex/worktrees"),
    ] {
        add(name, g, home.join(p), false)
    }
    for e in fs::read_dir(home.join("source/repos"))
        .into_iter()
        .flatten()
        .flatten()
    {
        for sub in ["target", ".next", "node_modules"] {
            add(
                &format!("{} / {}", e.file_name().to_string_lossy(), sub),
                if sub == "node_modules" { 6 } else { 1 },
                e.path().join(sub),
                false,
            )
        }
    }
    add("Temporary files", 8, local.join("Temp"), false);
}
#[test]
fn guarded_cleanup() {
    let dir = std::env::temp_dir().join(format!("poo-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let p = dir.join("test.log");
    fs::write(&p, "old").unwrap();
    let mut i = Item::default();
    walk(&mut i, &dir, true);
    assert_eq!(i.eligible(), 0);
    let mut f = File {
        path: p.clone(),
        size: 3,
        modified: fs::metadata(&p).unwrap().modified().unwrap(),
    };
    assert!(!allowed(&dir, &std::env::temp_dir()));
    fs::write(&p, "changed").unwrap();
    assert_eq!(clean(vec![(dir.clone(), vec![f.clone()])]), 1);
    f.size = 7;
    f.modified = fs::metadata(&p).unwrap().modified().unwrap();
    assert_eq!(clean(vec![(dir.clone(), vec![f])]), 0);
    fs::remove_dir(dir).unwrap();
}
