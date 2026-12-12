use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

fn path() -> io::Result<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?);
    if !base.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = base.join("Poo");
    fs::create_dir_all(&dir)?;
    let file = dir.join("cleanup.tsv");
    if !crate::scan::allowed(&base, &dir)
        || (file.try_exists()? && !crate::scan::allowed(&dir, &file))
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(file)
}
fn record(kind: &str, removed: u64, skipped: u64, delta: Option<i128>) -> io::Result<()> {
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path()?)?;
    writeln!(
        log,
        "{}\t{}\t{}\t{}\t{}",
        chrono::Local::now().format("%Y-%m-%d %H:%M"),
        kind,
        removed,
        skipped,
        delta.map_or_else(|| "?".into(), |d| d.to_string())
    )
}
pub fn change(delta: Option<i128>) -> String {
    delta.map_or_else(
        || "unavailable".into(),
        |d| {
            format!(
                "{}{}",
                if d >= 0 { "+" } else { "−" },
                crate::fmt(d.unsigned_abs() as u64)
            )
        },
    )
}
fn render(text: &str) -> String {
    let mut rows = vec![];
    for line in text.lines().rev() {
        let fields: Vec<_> = line.split('\t').collect();
        if let [date, kind, removed, skipped, delta] = fields.as_slice() {
            if !matches!(*kind, "Clean" | "Remove") {
                continue;
            }
            let (Ok(done), Ok(missed)) = (removed.parse::<usize>(), skipped.parse::<usize>())
            else {
                continue;
            };
            rows.push(format!(
                "{date}   {kind}   ·   {done} removed   ·   {missed} skipped   ·   {}",
                change(delta.parse().ok())
            ));
            if rows.len() == 10 {
                break;
            }
        }
    }
    if rows.is_empty() {
        "No file cleanups recorded yet.".into()
    } else {
        rows.join("\n")
    }
}
pub fn recent() -> String {
    match path().and_then(fs::read_to_string) {
        Ok(text) => render(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => render(""),
        Err(_) => "Could not read local history.".into(),
    }
}
#[test]
fn shows_recent_changes() {
    let lines =
        render("bad row\n2026-01-01 00:00\tClean\t2\t1\t2000\n2026-01-02 00:00\tRemove\t1\t0\t-8");
    assert!(lines.starts_with("2026-01-02"));
    assert!(lines.contains("−8 B") && lines.contains("+2 KB"));
    assert_eq!(lines.lines().count(), 2);
}
pub fn report(kind: &str, removed: u64, skipped: u64, delta: Option<i128>) -> String {
    let mut message = format!(
        "{removed} removed · {skipped} skipped · Observed change in free space {}",
        change(delta)
    );
    if record(kind, removed, skipped, delta).is_err() {
        message.push_str(" · History unavailable");
    }
    message
}
