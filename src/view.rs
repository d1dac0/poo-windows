//! Layout rules for the Overview and Browse screens, kept apart from rendering so they can be tested.
use crate::scan::Item;
#[cfg(test)]
use std::time::Duration;
use std::time::SystemTime;

/// Overview sections, named by what cleaning costs you, in display order.
pub const CONSEQUENCES: [&str; 3] = [
    "Nothing to redo",
    "Rebuilds next time you build",
    "Downloads again when needed",
];
/// Index into CONSEQUENCES for a bucket, or None when Poo never cleans it on its own.
pub fn consequence(group: usize) -> Option<usize> {
    match group {
        0 | 8 => Some(0),
        1 => Some(1),
        4 | 6 => Some(2),
        _ => None,
    }
}
/// What happens after cleaning, shown under "When cleaned" in the Browse details.
pub fn when_cleaned(group: usize) -> &'static str {
    match consequence(group) {
        Some(0) => "Deleted permanently. Nothing needs to be rebuilt or downloaded.",
        Some(1) => "Deleted permanently. The next build recreates these files.",
        Some(2) => "Deleted permanently. Package managers download these again when needed.",
        _ => {
            "Poo never cleans this on its own. Remove it only after reviewing it, where Poo offers that."
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Eligible,
    Kept,
    Review,
    Partial,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Eligible => "Eligible",
            Self::Kept => "Kept",
            Self::Review => "Needs a look",
            Self::Partial => "Partial scan",
        }
    }
    /// Text and background colors for the status pill.
    pub fn colors(self) -> (u32, u32) {
        match self {
            Self::Eligible => (0x00818c, 0xdcf5f6),
            Self::Kept => (0x5d5d63, 0xebebed),
            Self::Review => (0x8a5300, 0xfdefd9),
            Self::Partial => (0xa8322d, 0xfbe3e1),
        }
    }
    pub fn explain(self) -> &'static str {
        match self {
            Self::Eligible => {
                "Holds generated files older than the minimum age. Clean removes only those files."
            }
            Self::Kept => "Nothing here qualifies for cleanup, so Poo keeps it.",
            Self::Review => {
                "Poo removes this only after you confirm, or it needs your judgment first."
            }
            Self::Partial => "Part of this folder could not be read, so Poo will not clean it.",
        }
    }
}
pub fn status(i: &Item) -> Status {
    if i.incomplete {
        Status::Partial
    } else if i.eligible() > 0 {
        Status::Eligible
    } else if crate::remove::kind(&i.title).is_some()
        || !i.review_entries.is_empty()
        || i.group == 3
    {
        Status::Review
    } else {
        Status::Kept
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Eligible,
    Kept,
    Review,
}
impl Filter {
    pub const ALL: [Filter; 4] = [Self::All, Self::Eligible, Self::Kept, Self::Review];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Eligible => "Eligible",
            Self::Kept => "Kept",
            Self::Review => "Needs a look",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Self::All => "\u{e8fd}",
            Self::Eligible => "\u{e74d}",
            Self::Kept => "\u{e72e}",
            Self::Review => "\u{e7b3}",
        }
    }
    pub fn matches(self, status: Status) -> bool {
        match self {
            Self::All => true,
            Self::Eligible => status == Status::Eligible,
            Self::Kept => status == Status::Kept,
            Self::Review => matches!(status, Status::Review | Status::Partial),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry {
    Header(usize),
    Row(usize),
}
/// Browse rows grouped by bucket, largest bucket first, then largest item first.
pub fn groups(items: &[Item], filter: Filter) -> Vec<(usize, Vec<usize>)> {
    let mut groups: Vec<(usize, Vec<usize>)> = vec![];
    for (k, i) in items.iter().enumerate() {
        if !filter.matches(status(i)) {
            continue;
        }
        match groups.iter_mut().find(|(g, _)| *g == i.group) {
            Some((_, keys)) => keys.push(k),
            None => groups.push((i.group, vec![k])),
        }
    }
    let total = |keys: &[usize]| keys.iter().map(|&k| items[k].size).sum::<u64>();
    for (_, keys) in &mut groups {
        keys.sort_by_key(|&k| std::cmp::Reverse(items[k].size));
    }
    groups.sort_by_key(|(g, keys)| (std::cmp::Reverse(total(keys)), *g));
    groups
}
/// The Browse list as drawn, one entry per child of the scrolling list.
pub fn layout(items: &[Item], filter: Filter, collapsed: &[bool; 9]) -> Vec<Entry> {
    let mut out = vec![];
    for (g, keys) in groups(items, filter) {
        out.push(Entry::Header(g));
        if !collapsed[g] {
            out.extend(keys.into_iter().map(Entry::Row))
        }
    }
    out
}
/// Moves the Browse selection for Up, Down, Home and End. Returns the item and its list position.
pub fn step(entries: &[Entry], current: Option<usize>, key: &str) -> Option<(usize, usize)> {
    let rows: Vec<(usize, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(ix, e)| match e {
            Entry::Row(k) => Some((*k, ix)),
            Entry::Header(_) => None,
        })
        .collect();
    let at = current.and_then(|c| rows.iter().position(|(k, _)| *k == c));
    let next = match (key, at) {
        ("home", _) | ("down", None) => 0,
        ("end", _) | ("up", None) => rows.len().checked_sub(1)?,
        ("down", Some(p)) => (p + 1).min(rows.len() - 1),
        ("up", Some(p)) => p.saturating_sub(1),
        _ => return None,
    };
    rows.get(next).copied()
}

/// Compact age like "2d ago", following the macOS design.
pub fn ago(t: Option<SystemTime>) -> String {
    let Some(t) = t else {
        return "unknown".into();
    };
    let Ok(d) = t.elapsed() else {
        return "just now".into();
    };
    let s = d.as_secs();
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{}m ago", s / 60),
        3600..86400 => format!("{}h ago", s / 3600),
        86400..1_209_600 => format!("{}d ago", s / 86400),
        1_209_600..5_184_000 => format!("{}w ago", s / 604_800),
        5_184_000..31_536_000 => format!("{}mo ago", s / 2_592_000),
        _ => format!("{}y ago", s / 31_536_000),
    }
}
/// Share of a total: one decimal below 10%, whole numbers above.
pub fn percent(part: u64, whole: u64) -> String {
    if whole == 0 || part == 0 {
        return String::new();
    }
    let p = part as f64 * 100. / whole as f64;
    if p < 0.1 {
        "<0.1%".into()
    } else if p < 10. {
        format!("{:.1}%", p)
    } else {
        format!("{}%", p.round() as u64)
    }
}
#[cfg(test)]
fn item(title: &str, group: usize, size: u64) -> Item {
    Item {
        title: title.into(),
        group,
        size,
        ..Default::default()
    }
}

#[test]
fn consequences_follow_cleanup_cost() {
    assert_eq!(consequence(8), Some(0));
    assert_eq!(consequence(1), Some(1));
    assert_eq!(consequence(4), Some(2));
    assert_eq!(consequence(6), Some(2));
    for kept in [2, 3, 5, 7] {
        assert_eq!(consequence(kept), None);
        assert!(when_cleaned(kept).starts_with("Poo never cleans"));
    }
}
#[test]
fn statuses_and_filters() {
    let mut partial = item("Downloads", 5, 10);
    partial.incomplete = true;
    let items = [
        item("Downloads", 5, 10),
        item("Temporary files", 8, 30),
        item("Docker Desktop", 3, 20),
        partial,
    ];
    let found: Vec<_> = items.iter().map(status).collect();
    assert_eq!(
        found,
        [
            Status::Kept,
            Status::Review,
            Status::Review,
            Status::Partial
        ]
    );
    assert!(Filter::Review.matches(Status::Partial));
    assert!(!Filter::Kept.matches(Status::Review));
    assert!(Filter::ALL.iter().all(|f| !f.label().is_empty()));
}
#[test]
fn browse_layout_and_keyboard() {
    let items = [
        item("a", 5, 10),
        item("b", 8, 30),
        item("c", 5, 25),
        item("d", 7, 1),
    ];
    let mut collapsed = [false; 9];
    let entries = layout(&items, Filter::All, &collapsed);
    use Entry::*;
    assert_eq!(
        entries,
        [
            Header(5),
            Row(2),
            Row(0),
            Header(8),
            Row(1),
            Header(7),
            Row(3)
        ]
    );
    assert_eq!(step(&entries, None, "down"), Some((2, 1)));
    assert_eq!(step(&entries, Some(0), "down"), Some((1, 4)));
    assert_eq!(step(&entries, Some(2), "up"), Some((2, 1)));
    assert_eq!(step(&entries, Some(1), "end"), Some((3, 6)));
    assert_eq!(step(&entries, Some(3), "down"), Some((3, 6)));
    assert_eq!(step(&entries, None, "home"), Some((2, 1)));
    assert_eq!(step(&entries, Some(1), "left"), None);
    collapsed[5] = true;
    let entries = layout(&items, Filter::All, &collapsed);
    assert_eq!(entries[..2], [Header(5), Header(8)]);
    assert_eq!(step(&entries, Some(0), "down"), Some((1, 2)));
    assert_eq!(step(&[], None, "down"), None);
    assert_eq!(step(&[Header(1)], None, "end"), None);
}
#[test]
fn ages_and_percentages() {
    let at = |secs| ago(Some(SystemTime::now() - Duration::from_secs(secs)));
    assert_eq!(ago(None), "unknown");
    assert_eq!(at(5), "just now");
    assert_eq!(at(29 * 60), "29m ago");
    assert_eq!(at(5 * 3600), "5h ago");
    assert_eq!(at(2 * 86400), "2d ago");
    assert_eq!(at(17 * 86400), "2w ago");
    assert_eq!(at(70 * 86400), "2mo ago");
    assert_eq!(at(800 * 86400), "2y ago");
    assert_eq!(percent(420, 28_360), "1.5%");
    assert_eq!(percent(8_400, 28_360), "30%");
    assert_eq!(percent(1, 100_000), "<0.1%");
    assert_eq!(percent(0, 10), "");
    assert_eq!(percent(5, 0), "");
}
