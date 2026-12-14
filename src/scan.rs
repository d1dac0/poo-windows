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
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub struct Identity(u32, u32, u32);
fn file_information(handle: &fs::File) -> Option<(Identity, u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // The file is open for this call. Windows fills every field on success.
    let data = unsafe {
        if GetFileInformationByHandle(handle.as_raw_handle(), info.as_mut_ptr()) == 0 {
            return None;
        }
        info.assume_init()
    };
    if data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return None;
    }
    Some((
        Identity(
            data.dwVolumeSerialNumber,
            data.nFileIndexHigh,
            data.nFileIndexLow,
        ),
        data.nNumberOfLinks,
        (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow),
    ))
}
fn identity(handle: &fs::File) -> Option<Identity> {
    file_information(handle).map(|(id, _, _)| id)
}
/// Open for metadata only, without following a reparse point.
pub(crate) fn single_link_file(path: &Path) -> Option<Option<(Identity, u64)>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let handle = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let (id, links, len) = file_information(&handle)?;
    Some((links == 1).then_some((id, len)))
}
fn snapshot(path: &Path) -> Option<Identity> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    identity(&file)
}
#[derive(Clone)]
pub struct File {
    id: Identity,
    pub path: PathBuf,
    modified: SystemTime,
    pub size: u64,
}
#[derive(Default)]
pub struct Item {
    pub root_id: Option<Identity>,
    pub review_entries: Vec<ReviewEntry>,
    pub worktree_cache: Option<crate::worktree_cache::Breakdown>,
    pub logical_disk: Option<u64>,
    pub title: String,
    pub group: usize,
    pub path: PathBuf,
    pub size: u64,
    pub files: Vec<File>,
    pub incomplete: bool,
    pub count: u64,
    pub modified: Option<SystemTime>,
}
pub struct ReviewEntry {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}
impl Item {
    pub fn original_folder(&self) -> bool {
        self.root_id.is_some()
            && allowed(&self.path, &self.path)
            && self.root_id == snapshot(&self.path)
    }
    pub fn stale_project(&self, days: u64) -> bool {
        !self.incomplete
            && matches!(self.group, 1 | 6)
            && self
                .path
                .parent()
                .and_then(Path::parent)
                .is_some_and(|dir| dir.ends_with("repos"))
            && self.modified.is_some_and(|t| older(t, days))
    }
    fn record_temp(&mut self, path: PathBuf, bytes: u64, modified: SystemTime) {
        let pos = self.review_entries.partition_point(|e| e.bytes >= bytes);
        if pos < 10 {
            self.review_entries.insert(
                pos,
                ReviewEntry {
                    path,
                    bytes,
                    modified: Some(modified),
                },
            );
            self.review_entries.truncate(10);
        }
    }

    pub fn eligible(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}
fn plain(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 0x400 == 0)
}
pub(crate) fn allowed(root: &Path, p: &Path) -> bool {
    p.starts_with(root) && p.ancestors().filter(|a| a.parent().is_some()).all(plain)
}
fn candidate(title: &str, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    match title {
        "npm logs" => name.ends_with(".log"),
        "NuGet HTTP cache" => name.ends_with(".dat"),
        "pip HTTP cache" | "Legacy pip HTTP cache" => {
            let key = name.strip_suffix(".body").unwrap_or(name);
            key.len() == 56 && key.bytes().all(|b| b.is_ascii_hexdigit())
        }
        _ => false,
    }
}

fn older(t: SystemTime, days: u64) -> bool {
    t.elapsed()
        .is_ok_and(|d| d > Duration::from_secs(days * 86400))
}
fn parts<'a>(root: &Path, path: &'a Path) -> Option<Vec<&'a str>> {
    path.strip_prefix(root)
        .ok()?
        .iter()
        .map(|s| s.to_str())
        .collect()
}
fn token(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_alphanumeric())
}
fn generated(i: &Item, path: &Path) -> bool {
    if !matches!(i.title.as_str(), "Temporary files" | "pip wheels") && i.group != 1 {
        return candidate(&i.title, path);
    }
    let Some(p) = parts(&i.path, path) else {
        return false;
    };
    match p.as_slice() {
        [profile, "incremental", krate, session, file] if i.group == 1 => {
            matches!(*profile, "debug" | "release")
                && krate
                    .rsplit_once('-')
                    .is_some_and(|(_, hash)| token(hash, 13))
                && session.starts_with("s-")
                && !session.ends_with("-working")
                && session.split('-').count() == 4
                && (matches!(
                    *file,
                    "dep-graph.bin" | "query-cache.bin" | "work-products.bin"
                ) || file.strip_suffix(".o").is_some_and(|stem| token(stem, 25)))
        }
        [dir, file] if i.title == "Temporary files" => {
            dir.strip_prefix("rustc").is_some_and(|id| token(id, 6)) && file.ends_with(".rcgu.o")
        }
        [a, b, c, d, file] if i.title == "pip wheels" => {
            [a, b, c]
                .iter()
                .all(|v| v.len() == 2 && v.bytes().all(|c| c.is_ascii_hexdigit()))
                && d.len() == 50
                && d.bytes().all(|c| c.is_ascii_hexdigit())
                && file.ends_with(".whl")
        }
        _ => false,
    }
}
fn cargo_guard(root: &Path) -> Option<Vec<fs::File>> {
    let manifest = root.parent()?.join("Cargo.toml");
    if !manifest.is_file()
        || !plain(&manifest)
        || !plain(&root.join("CACHEDIR.TAG"))
        || !root.join(".rustc_info.json").is_file()
    {
        return None;
    }
    if !allowed(root, root) {
        return None;
    }
    let mut guards = vec![];
    for profile in ["debug", "release"] {
        let folder = root.join(profile);
        if !folder.try_exists().ok()? {
            continue;
        }
        let lock = folder.join(".cargo-lock");
        if !allowed(root, &lock) {
            return None;
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(lock)
            .ok()?;
        fs2::FileExt::try_lock_exclusive(&file).ok()?;
        guards.push(file)
    }
    (!guards.is_empty()).then_some(guards)
}
fn allocated(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::{GetLastError, SetLastError},
        Storage::FileSystem::GetCompressedFileSizeW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut hi = 0;
    // The UTF-16 path is terminated and both buffers stay alive for the call.
    unsafe {
        SetLastError(0);
        let lo = GetCompressedFileSizeW(wide.as_ptr(), &mut hi);
        if lo == u32::MAX && GetLastError() != 0 {
            return None;
        }
        Some(((hi as u64) << 32) | lo as u64)
    }
}
fn walk(i: &mut Item, p: &Path, clean: bool, days: u64) {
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
            if i.title == "Device backups" && p == i.path {
                let mut backup = Item {
                    path: e.path(),
                    ..Default::default()
                };
                walk(&mut backup, &e.path(), false, days);
                i.size += backup.size;
                i.count += backup.count;
                i.modified = i.modified.max(backup.modified);
                i.incomplete |= backup.incomplete;
                i.review_entries.push(ReviewEntry {
                    path: e.path(),
                    bytes: backup.size,
                    modified: backup.modified,
                });
            } else {
                walk(i, &e.path(), clean, days)
            }
        } else if m.is_file() {
            i.count += 1;
            if i.group == 3 {
                *i.logical_disk.get_or_insert(0) += m.len();
                if let Some(bytes) = allocated(&e.path()) {
                    i.size += bytes
                } else {
                    i.incomplete = true
                }
            } else {
                i.size += m.len();
            }
            i.modified = i.modified.max(m.modified().ok());
            if i.title == "Temporary files"
                && m.len() >= 100_000_000
                && let Ok(t) = m.modified()
                && older(t, days)
            {
                i.record_temp(e.path(), m.len(), t)
            }
            if clean
                && (i.group != 1 || i.path.ends_with("target"))
                && m.len() > 0
                && let Ok(modified) = m.modified()
                && modified
                    .elapsed()
                    .is_ok_and(|d| d > Duration::from_secs(days * 86400))
            {
                if !generated(i, &e.path()) {
                    continue;
                }
                let Some(id) = snapshot(&e.path()) else {
                    continue;
                };
                i.files.push(File {
                    id,
                    path: e.path(),
                    modified,
                    size: m.len(),
                });
            }
        }
    }
}
pub fn clean(items: Vec<(PathBuf, Vec<File>)>, days: u64) -> usize {
    let mut skipped = 0;
    for (root, files) in items {
        let _guards = if root.ends_with("target") {
            let Some(guards) = cargo_guard(&root) else {
                skipped += files.len();
                continue;
            };
            let mut check = Item {
                path: root.clone(),
                group: 1,
                ..Default::default()
            };
            walk(&mut check, &root, false, days);
            if check.incomplete
                || !check.modified.is_some_and(|t| older(t, days))
                || files.iter().any(|f| !generated(&check, &f.path))
            {
                skipped += files.len();
                continue;
            }
            Some(guards)
        } else {
            None
        };
        for f in files {
            if !allowed(&root, &f.path)
                || !fs::symlink_metadata(&f.path).is_ok_and(|m| {
                    m.is_file() && m.len() == f.size && m.modified().ok() == Some(f.modified)
                })
                || !remove_unchanged(&f)
            {
                skipped += 1
            }
        }
    }
    skipped
}
fn remove_unchanged(f: &File) -> bool {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let Ok(handle) = fs::OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&f.path)
    else {
        return false;
    };
    let Ok(m) = handle.metadata() else {
        return false;
    };
    if identity(&handle) != Some(f.id)
        || !m.is_file()
        || m.file_attributes() & 0x400 != 0
        || m.len() != f.size
        || m.modified().ok() != Some(f.modified)
    {
        return false;
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // Delete through the validated exclusive handle. No second path lookup.
    unsafe {
        SetFileInformationByHandle(
            handle.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        ) != 0
    }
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

pub fn scan(days: u64, emit: impl FnMut(Item)) {
    let workers = std::thread::available_parallelism()
        .map_or(2, usize::from)
        .min(4);
    scan_with_workers(days, workers, emit)
}
fn scan_with_workers(days: u64, workers: usize, mut emit: impl FnMut(Item)) {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return;
    };
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return;
    };
    let mut jobs = Vec::new();
    let mut add = |title: &str, group: usize, path: PathBuf, clean: bool| {
        jobs.push((title.to_owned(), group, path, clean))
    };
    for (name, g, p, c) in [
        ("npm logs", 8, "npm-cache/_logs", true),
        ("Crash dumps", 8, "CrashDumps", false),
        ("pip HTTP cache", 4, "pip/Cache/http-v2", true),
        ("Legacy pip HTTP cache", 4, "pip/Cache/http", true),
        ("pip wheels", 4, "pip/Cache/wheels", true),
        ("npm cache", 4, "npm-cache/_cacache", false),
        ("uv cache", 4, "uv/cache", false),
        ("NuGet HTTP cache", 4, "NuGet/v3-cache", true),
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
                sub == "target",
            )
        }
    }
    add("Temporary files", 8, local.join("Temp"), true);
    // Start the large Temp tree alongside other roots. Only the receiver updates the UI.
    jobs.rotate_right(1);
    let jobs = std::sync::Mutex::new(jobs.into_iter());
    let (tx, rx) = std::sync::mpsc::sync_channel(workers);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let jobs = &jobs;
            let tx = tx.clone();
            scope.spawn(move || {
                loop {
                    let job = jobs.lock().unwrap().next();
                    let Some((title, group, path, clean)) = job else {
                        break;
                    };
                    let path = windows_path(&path);
                    if !path.is_dir() || !allowed(&path, &path) {
                        continue;
                    }
                    let mut i = Item {
                        root_id: snapshot(&path),
                        title,
                        group,
                        path: path.clone(),
                        ..Default::default()
                    };
                    walk(&mut i, &path, clean, days);
                    if i.title == "Codex worktrees" {
                        i.worktree_cache = Some(crate::worktree_cache::inspect(&path));
                    }
                    i.review_entries.sort_by_key(|e| std::cmp::Reverse(e.bytes));
                    if i.incomplete
                        || (i.group == 1
                            && (!i.modified.is_some_and(|t| older(t, days))
                                || cargo_guard(&path).is_none()))
                    {
                        i.files.clear();
                    }
                    if i.size > 0 || i.incomplete {
                        if tx.send(i).is_err() {
                            break;
                        }
                    }
                }
            });
        }
        drop(tx);
        for item in rx {
            emit(item)
        }
    });
}
#[test]
fn guarded_cleanup() {
    let dir = std::env::temp_dir().join(format!("poo-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let p = dir.join("test.log");
    fs::write(&p, "old").unwrap();
    let mut i = Item {
        title: "npm logs".into(),
        ..Default::default()
    };
    walk(&mut i, &dir, true, 30);
    assert_eq!(i.eligible(), 0);
    let mut f = File {
        id: snapshot(&p).unwrap(),
        path: p.clone(),
        size: 3,
        modified: fs::metadata(&p).unwrap().modified().unwrap(),
    };
    assert!(!allowed(&dir, &std::env::temp_dir()));
    fs::write(&p, "changed").unwrap();
    assert_eq!(clean(vec![(dir.clone(), vec![f.clone()])], 30), 1);
    f.size = 7;
    f.modified = fs::metadata(&p).unwrap().modified().unwrap();
    assert_eq!(clean(vec![(dir.clone(), vec![f])], 30), 0);
    fs::remove_dir(dir).unwrap();
}

#[test]
fn cleanup_plan_respects_cutoff_and_scope() {
    let dir = std::env::temp_dir().join(format!("poo-plan-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let old = dir.join("old.log");
    let kept = dir.join("manual.txt");
    for path in [&old, &kept] {
        fs::write(path, b"data").unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(14 * 86400))
            .unwrap();
    }
    let mut item = Item {
        title: "npm logs".into(),
        ..Default::default()
    };
    walk(&mut item, &dir, true, 30);
    assert_eq!(item.eligible(), 0);
    assert!(item.modified.is_some());
    walk(&mut item, &dir, true, 7);
    assert_eq!(item.eligible(), 4);
    assert_eq!(clean(vec![(dir.clone(), item.files)], 7), 0);
    assert!(!old.exists());
    assert!(kept.exists());
    fs::remove_file(kept).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn cache_rules_exclude_unrelated_files() {
    for title in [
        "NuGet HTTP cache",
        "pip HTTP cache",
        "npm logs",
        "Downloads",
    ] {
        assert!(!candidate(title, Path::new("notes.txt")));
    }
    assert!(candidate(
        "pip HTTP cache",
        Path::new(&format!("{}.body", "a".repeat(56)))
    ));
    assert!(candidate("NuGet HTTP cache", Path::new("list.dat")));
}

#[test]
fn preview_and_cancel_preserve_files() {
    let mut app = crate::Poo::default();
    let dir = std::env::temp_dir().join(format!("poo-review-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for (name, title, group) in [
        ("example.log", "npm logs", 8),
        ("example.dat", "NuGet HTTP cache", 4),
        ("protected.txt", "Downloads", 5),
    ] {
        let path = dir.join(name);
        fs::write(&path, b"test").unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(45 * 86400))
            .unwrap();
        let mut item = Item {
            title: title.into(),
            group,
            path: dir.clone(),
            ..Default::default()
        };
        walk(&mut item, &dir, true, 30);
        app.items.push(item);
    }
    app.busy = true;
    app.preview(&[0]);
    assert!(app.review.is_none());
    app.busy = false;
    app.preview(&[2]);
    assert!(app.review.is_none());
    app.preview(&[0, 1, 2]);
    assert_eq!(app.review, Some(vec![0, 1]));
    app.cancel();
    assert!(app.review.is_none());
    app.preview(&[1]);
    assert_eq!(app.review, Some(vec![1]));
    assert_eq!(app.items.iter().map(Item::eligible).sum::<u64>(), 8);
    for name in ["example.log", "example.dat", "protected.txt"] {
        let path = dir.join(name);
        assert_eq!(fs::read(&path).unwrap(), b"test");
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn protect_builds_and_personal_files() {
    let project = std::env::temp_dir().join(format!("poo-build-{}", std::process::id()));
    fs::create_dir(&project).unwrap();
    let root = project.join("target");
    let cache = root.join(
        "debug/incremental/demo-1drtjgd9z36g8/s-hp02h9gflx-0hvlbu3-38zw4cltimrlzbl6p8vcpv4rv",
    );
    fs::create_dir_all(&cache).unwrap();
    let object = cache.join("2evxogtdku0sjl1x87wntphpf.o");
    let personal = root.join("keep.png");
    let old = SystemTime::now() - Duration::from_secs(45 * 86400);
    for path in [
        project.join("Cargo.toml"),
        root.join("CACHEDIR.TAG"),
        root.join(".rustc_info.json"),
        root.join("debug/.cargo-lock"),
        object.clone(),
        personal.clone(),
    ] {
        fs::write(&path, "data").unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let mut item = Item {
        group: 1,
        path: root.clone(),
        ..Default::default()
    };
    walk(&mut item, &root, true, 30);
    assert_eq!(item.eligible(), 4);
    let plan = || vec![(root.clone(), item.files.clone())];
    let guard = cargo_guard(&root).unwrap();
    assert_eq!(clean(plan(), 30), 1);
    drop(guard);
    fs::write(&personal, "recent").unwrap();
    assert_eq!(clean(plan(), 30), 1);
    fs::File::options()
        .write(true)
        .open(&personal)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert_eq!(clean(plan(), 30), 0);
    assert!(!object.exists());
    assert_eq!(fs::read(&personal).unwrap(), b"recent");
    fs::remove_dir_all(project).unwrap();
}
#[test]
fn narrow_temp_and_wheel_matching() {
    let mut i = Item {
        path: PathBuf::from("base"),
        title: "Temporary files".into(),
        group: 8,
        ..Default::default()
    };
    assert!(generated(&i, Path::new("base/rustcABC123/demo.rcgu.o")));
    assert!(!generated(&i, Path::new("base/rustcABC123/notes.txt")));
    assert!(!generated(&i, Path::new("base/user/demo.rcgu.o")));
    i.title = "pip wheels".into();
    assert!(generated(
        &i,
        Path::new(&format!("base/00/aa/ff/{}/pkg.whl", "a".repeat(50)))
    ));
    assert!(!generated(&i, Path::new("base/custom.whl")));
}
#[test]
fn measure_sparse_disk() {
    use std::os::windows::process::CommandExt;
    let p = std::env::temp_dir().join(format!("poo-sparse-{}.vhdx", std::process::id()));
    let file = fs::File::create_new(&p).unwrap();
    let sparse = std::process::Command::new("fsutil.exe")
        .args(["sparse", "setflag"])
        .arg(&p)
        .creation_flags(0x08000000)
        .output()
        .unwrap();
    assert!(sparse.status.success());
    file.set_len(16 * 1024 * 1024).unwrap();
    drop(file);
    assert!(allocated(&p).unwrap() < fs::metadata(&p).unwrap().len());
    fs::remove_file(p).unwrap();
}
#[test]
#[ignore = "read-only timing check on the current profile"]
fn benchmark_scan() {
    for n in [1, 4] {
        let start = std::time::Instant::now();
        let mut roots = std::collections::HashSet::new();
        let mut files = 0;
        scan_with_workers(30, n, |item| {
            assert!(roots.insert(item.path));
            files += item.count;
        });
        println!(
            "{n} workers: {} folders, {files} files, {:?}",
            roots.len(),
            start.elapsed()
        );
    }
}

#[test]
fn review_only_backup_breakdown() {
    let root = std::env::temp_dir().join(format!("poo-test-backups-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for name in ["first", "second"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("data"), b"test").unwrap();
    }
    let mut i = Item {
        path: root.clone(),
        title: "Device backups".into(),
        ..Default::default()
    };
    walk(&mut i, &root, false, 7);
    assert_eq!((i.size, i.count, i.eligible()), (8, 2, 0));
    assert_eq!(i.review_entries.len(), 2);
    assert!(
        i.review_entries
            .iter()
            .all(|r| r.bytes == 4 && r.modified.is_some())
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_the_ten_largest_old_temp_entries_are_listed() {
    let mut i = Item::default();
    for n in 0..16 {
        i.record_temp(PathBuf::from(format!("{n}")), n, SystemTime::now());
    }
    assert_eq!(i.review_entries.len(), 10);
    assert_eq!(i.review_entries[0].bytes, 15);
    assert_eq!(i.review_entries[9].bytes, 6);
    assert_eq!(i.eligible(), 0);
}

#[test]
fn old_build_output_does_not_prove_inactivity() {
    let mut i = Item {
        group: 6,
        path: PathBuf::from("source/repos/demo/node_modules"),
        modified: Some(SystemTime::now() - Duration::from_secs(15 * 86400)),
        ..Default::default()
    };
    assert!(i.stale_project(7));
    assert!(!i.stale_project(30));
    i.incomplete = true;
    assert!(!i.stale_project(7));
}

#[test]
fn replaced_folder_locked_file_and_junction_are_skipped() {
    use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
    let base = std::env::temp_dir().join(format!("poo-guard-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("cache");
    let outside = base.join("outside");
    fs::create_dir(&root).unwrap();
    let path = root.join("same.log");
    let write = || {
        fs::write(&path, "data").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
    };
    write();
    let mut item = Item {
        title: "npm logs".into(),
        path: root.clone(),
        root_id: snapshot(&root),
        ..Default::default()
    };
    walk(&mut item, &root, true, 30);
    assert_eq!(item.eligible(), 4);
    let attempt = || clean(vec![(root.clone(), item.files.clone())], 30);
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert_eq!(attempt(), 1);
    drop(lock);
    assert!(item.original_folder());
    fs::rename(&root, &outside).unwrap();
    fs::create_dir(&root).unwrap();
    write();
    assert!(!item.original_folder());
    assert_eq!(attempt(), 1);
    assert!(path.exists());
    fs::remove_file(&path).unwrap();
    fs::remove_dir(&root).unwrap();
    let result=std::process::Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command","New-Item -ItemType Junction -Path $env:POO_LINK -Target $env:POO_TARGET -ErrorAction Stop | Out-Null"]).env("POO_LINK",&root).env("POO_TARGET",&outside).creation_flags(0x08000000).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!item.original_folder());
    assert_eq!(attempt(), 1);
    assert_eq!(fs::read(outside.join("same.log")).unwrap(), b"data");
    fs::remove_dir(&root).unwrap();
    fs::remove_file(outside.join("same.log")).unwrap();
    fs::remove_dir(outside).unwrap();
    fs::remove_dir(base).unwrap();
}
