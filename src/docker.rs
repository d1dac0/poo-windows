use std::{
    io::{self, BufRead, BufReader},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Inspect,
    BuildCache,
    DanglingImages,
    UnusedImages,
    AnonymousVolumes,
    UnusedVolumes,
    Compact,
}
impl Action {
    pub fn label(self, days: u64) -> String {
        match self {
            Self::Inspect => "Inspect Docker".into(),
            Self::BuildCache => format!("Build cache · {days}+ days…"),
            Self::DanglingImages => format!("Dangling images · {days}+ days…"),
            Self::UnusedImages => format!("Unused images · {days}+ days…"),
            Self::AnonymousVolumes => "Unnamed volumes…".into(),
            Self::UnusedVolumes => "All unused volumes…".into(),
            Self::Compact => "Compact disk…".into(),
        }
    }
    pub fn caution(self) -> &'static str {
        match self {
            Self::UnusedImages => {
                "Docker chooses matching items at execution. This cannot be undone. Images used by a container, containers and volumes are excluded."
            }
            Self::AnonymousVolumes => {
                "Docker chooses matching items at execution. This cannot be undone. Named volumes and volumes attached to a container are excluded."
            }
            Self::UnusedVolumes => {
                "Docker chooses matching items at execution. This cannot be undone. Only volumes attached to a container, running or stopped, are excluded. Named volumes often hold databases."
            }
            Self::Compact => {
                "Nothing inside Docker is deleted. Save your work in WSL first. Windows asks for administrator approval, and a console window shows progress for several minutes."
            }
            _ => {
                "Docker chooses matching items at execution. This cannot be undone. Tagged images, containers and volumes are excluded."
            }
        }
    }
    fn args(self, days: u64) -> Vec<&'static str> {
        let age = if days == 7 {
            "until=168h"
        } else {
            "until=720h"
        };
        match self {
            Self::Inspect => vec![
                "system",
                "df",
                "--format",
                "{{.Type}}   {{.Size}}   ({{.Reclaimable}} reclaimable)",
            ],
            Self::BuildCache => vec![
                "buildx",
                "prune",
                "--builder",
                "default",
                "--filter",
                age,
                "--force",
            ],
            Self::DanglingImages => vec!["image", "prune", "--filter", age, "--force"],
            Self::UnusedImages => vec!["image", "prune", "--all", "--filter", age, "--force"],
            // Docker has no age filter for volumes.
            Self::AnonymousVolumes => vec!["volume", "prune", "--force"],
            Self::UnusedVolumes => vec!["volume", "prune", "--all", "--force"],
            Self::Compact => vec![],
        }
    }
    pub fn description(self, days: u64) -> String {
        match self {
            Self::BuildCache => format!(
                "Remove build cache unused for {days} days on Docker Desktop’s default builder? Future builds may take longer."
            ),
            Self::DanglingImages => format!(
                "Remove untagged, unused images created over {days} days ago? Local images may be impossible to recover."
            ),
            Self::UnusedImages => format!(
                "Remove every image that no container uses and that was created over {days} days ago? Pull or rebuild them when you need them again."
            ),
            Self::AnonymousVolumes => {
                "Remove unnamed volumes that no container uses? Data stored in them is lost for good.".into()
            }
            Self::UnusedVolumes => {
                "Remove ALL volumes that no container uses, including named ones? Databases stored in them are lost for good.".into()
            }
            Self::Compact => {
                "Compact the Docker Desktop disk file? Poo stops Docker Desktop and every WSL distribution, so running containers stop. Docker starts again afterwards if it was running.".into()
            }
            Self::Inspect => "Read Docker Desktop usage".into(),
        }
    }
}
const DOCKER: &str = r"C:\Program Files\Docker\Docker\resources\bin\docker.exe";
const DESKTOP: &str = r"C:\Program Files\Docker\Docker\Docker Desktop.exe";
pub fn run(action: Action, days: u64) -> Result<String, String> {
    if std::env::var_os("POO_WINDOW_TEST").is_some() {
        return Err("Docker is disabled in UI tests.".into());
    }
    if action == Action::Compact {
        return compact();
    }
    query(action, days).map_err(|_| {
        if action == Action::Inspect {
            "Could not read Docker Desktop. Check that the Linux engine is running.".into()
        } else {
            "Cleanup could not be verified. Inspect Docker again before retrying.".into()
        }
    })
}
fn query(action: Action, days: u64) -> io::Result<String> {
    let mut child = Command::new(DOCKER)
        .args(["--host", "npipe:////./pipe/dockerDesktopLinuxEngine"])
        .args(action.args(days))
        .env_remove("DOCKER_CONTEXT")
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_TLS_VERIFY")
        .env_remove("BUILDX_BUILDER")
        .env_remove("BUILDKIT_HOST")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()?;
    // Drain output while the process runs. Prune can emit thousands of layer IDs.
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut output = String::new();
        for line in BufReader::new(stdout).lines() {
            let line = line?;
            if action == Action::Inspect {
                if output.len() < 4096 {
                    output.push_str(&line);
                    output.push('\n')
                }
            } else if line.starts_with("Total:") || line.starts_with("Total reclaimed space:") {
                output = line
            }
        }
        Ok::<_, io::Error>(output)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        // Removing many images or volumes takes far longer than a usage query.
        let limit = if action == Action::Inspect { 120 } else { 900 };
        if start.elapsed() > Duration::from_secs(limit) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    let text = reader
        .join()
        .map_err(|_| io::Error::other("Docker output failed"))??;
    if !status.success() {
        return Err(io::Error::other("Docker command failed"));
    }
    if action == Action::Inspect {
        if text.trim().is_empty() {
            return Err(io::Error::other("No Docker usage data"));
        }
        Ok(format!(
            "{}Docker estimates overlap. Unused volumes may contain databases.",
            text
        ))
    } else {
        Ok(format!(
            "Docker cleanup finished. {} Windows free space may change later. Refresh to measure.",
            text.trim()
        ))
    }
}

fn quiet(program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000);
    command
}
/// Runs a helper to completion, or kills it after `seconds`.
fn finish(mut command: Command, seconds: u64) -> bool {
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(seconds) => {
                std::thread::sleep(Duration::from_millis(150))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}
fn disk() -> Option<std::path::PathBuf> {
    let local = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    [
        "Docker/wsl/disk/docker_data.vhdx",
        "Docker/wsl/data/ext4.vhdx",
    ]
    .iter()
    .map(|p| local.join(p).components().collect::<std::path::PathBuf>())
    .find(|p| p.is_file())
}
/// The elevated step. Commands go to diskpart on standard input, so no script file exists
/// that another process could swap before it runs as administrator.
fn compact_script(disk: &str) -> Option<String> {
    if disk.contains(['"', '\'', '`', '$', '\r', '\n']) {
        return None;
    }
    Some(format!(
        "$f='{disk}'\r\n\
         \"select vdisk file=`\"$f`\"\",'attach vdisk readonly','compact vdisk','detach vdisk' | diskpart.exe\r\n\
         $code=$LASTEXITCODE\r\n\
         if($code -ne 0){{\"select vdisk file=`\"$f`\"\",'detach vdisk' | diskpart.exe | Out-Null}}\r\n\
         exit $code\r\n"
    ))
}
/// Base64 of UTF-16LE text, the form PowerShell expects for -EncodedCommand.
fn encoded(text: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                TABLE[(n >> (18 - 6 * i)) as usize & 63] as char
            } else {
                '='
            })
        }
    }
    out
}
fn gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1e9)
}
fn compact() -> Result<String, String> {
    use std::os::windows::fs::OpenOptionsExt;
    let path = disk().ok_or("Docker Desktop disk file not found.")?;
    let size = || std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let script = path
        .to_str()
        .and_then(compact_script)
        .ok_or("The disk file path has characters Poo cannot pass to diskpart safely.")?;
    let before = size();
    let was_running = Command::new("tasklist.exe")
        .args(["/FI", "IMAGENAME eq Docker Desktop.exe", "/NH"])
        .creation_flags(0x08000000)
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Docker Desktop.exe"));
    // Ask Docker Desktop to stop, then end whatever is left so the disk file is released.
    finish(quiet(DOCKER, &["desktop", "stop"]), 90);
    for image in [
        "Docker Desktop.exe",
        "com.docker.backend.exe",
        "com.docker.build.exe",
    ] {
        finish(quiet("taskkill.exe", &["/F", "/IM", image]), 20);
    }
    finish(quiet("wsl.exe", &["--shutdown"]), 60);
    let restart = || {
        if was_running {
            let _ = quiet(DESKTOP, &[]).spawn();
        }
    };
    let start = Instant::now();
    while std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&path)
        .is_err()
    {
        if start.elapsed() > Duration::from_secs(90) {
            restart();
            return Err(
                "The Docker disk file is still in use. Close anything using Docker or WSL and try again."
                    .into(),
            );
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let elevate = format!(
        "$p=Start-Process powershell.exe -Verb RunAs -Wait -PassThru -ArgumentList '-NoProfile','-EncodedCommand','{}'; exit $p.ExitCode",
        encoded(&script)
    );
    let done = quiet(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &elevate],
    )
    .status()
    .is_ok_and(|s| s.success());
    restart();
    let after = size();
    if !done && after >= before {
        return Err(format!(
            "Compaction was declined or failed. The disk file is still {}.",
            gb(after)
        ));
    }
    Ok(format!(
        "Docker disk compacted. {} before, {} now. Refresh to measure.",
        gb(before),
        gb(after)
    ))
}

#[test]
fn compact_commands_are_fixed() {
    assert_eq!(encoded("hi"), "aABpAA==");
    assert_eq!(encoded("a"), "YQA=");
    assert_eq!(encoded("abc"), "YQBiAGMA");
    let script =
        compact_script(r"C:\Users\Example\AppData\Local\Docker\wsl\disk\docker_data.vhdx").unwrap();
    assert!(
        script.starts_with(r"$f='C:\Users\Example\AppData\Local\Docker\wsl\disk\docker_data.vhdx'")
    );
    assert!(
        script.contains("'attach vdisk readonly','compact vdisk','detach vdisk' | diskpart.exe")
    );
    for word in ["delete", "clean", "format", "expand", "merge"] {
        assert!(!script.to_lowercase().contains(word));
    }
    for bad in [
        r"C:\a'b.vhdx",
        "C:\\a\"b.vhdx",
        r"C:\$(calc).vhdx",
        "C:\\a\nb.vhdx",
    ] {
        assert!(compact_script(bad).is_none());
    }
}
#[test]
fn volume_and_image_prunes_are_explicit() {
    use Action::*;
    assert_eq!(
        UnusedImages.args(30),
        [
            "image",
            "prune",
            "--all",
            "--filter",
            "until=720h",
            "--force"
        ]
    );
    assert_eq!(AnonymousVolumes.args(7), ["volume", "prune", "--force"]);
    assert_eq!(
        UnusedVolumes.args(7),
        ["volume", "prune", "--all", "--force"]
    );
    assert!(Compact.args(30).is_empty());
    for a in [UnusedImages, AnonymousVolumes, UnusedVolumes] {
        assert!(
            !a.args(30)
                .iter()
                .any(|v| matches!(*v, "container" | "system"))
        );
    }
}
#[test]
fn restrict_prune_scope() {
    use Action::*;
    assert_eq!(
        BuildCache.args(7),
        [
            "buildx",
            "prune",
            "--builder",
            "default",
            "--filter",
            "until=168h",
            "--force"
        ]
    );
    assert_eq!(
        DanglingImages.args(30),
        ["image", "prune", "--filter", "until=720h", "--force"]
    );
    for a in [Inspect, BuildCache, DanglingImages] {
        assert!(
            !a.args(0)
                .iter()
                .any(|v| matches!(*v, "--all" | "volume" | "container" | "until=0h"))
        );
    }
    assert!(!Inspect.args(30).contains(&"prune"));
}
