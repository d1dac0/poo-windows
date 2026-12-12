use std::{
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub fn usage() -> String {
    match query() {
        Ok(s) => s,
        Err(_) => "Docker Desktop unavailable. Start the Linux engine and try again.".into(),
    }
}
fn query() -> std::io::Result<String> {
    let mut child = Command::new(r"C:\Program Files\Docker\Docker\resources\bin\docker.exe")
        .args([
            "--host",
            "npipe:////./pipe/dockerDesktopLinuxEngine",
            "system",
            "df",
            "--format",
            "{{.Type}}   {{.Size}}   ({{.Reclaimable}} reclaimable)",
        ])
        .env_remove("DOCKER_CONTEXT")
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_TLS_VERIFY")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()?;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(90) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok("Docker query timed out. Try again later.".into());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let output = child.wait_with_output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || text.trim().is_empty() {
        return Err(std::io::Error::other("Docker unavailable"));
    }
    Ok(format!(
        "{}\nDocker estimates overlap. Unused volumes can contain databases.",
        text.trim()
    ))
}
