#![windows_subsystem = "windows"]
mod scan;
use gpui::{prelude::*, *};
use scan::{GROUPS, Item};
const BLUE: u32 = 0x007aff;
const GRAY: u32 = 0x808083;
const CARD: u32 = 0xf7f7f8;
fn row() -> Div {
    div().flex().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn label(t: impl Into<SharedString>, s: f32, c: u32) -> Div {
    div()
        .line_height(px(s + 3.))
        .text_size(px(s + 0.5))
        .text_color(rgb(c))
        .child(t.into())
}
fn bold(t: impl Into<SharedString>, s: f32) -> Div {
    label(t, s, 0x262626).font_weight(FontWeight::BOLD)
}
fn icon(t: &'static str, c: u32) -> Div {
    label(t, 17., c)
        .font_family("Segoe Fluent Icons")
        .w(px(26.))
}
fn fmt(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2} GB", n as f64 / 1e9)
    } else if n > 0 && n < 1_000_000 {
        format!("{} KB", n.div_ceil(1000))
    } else if n == 0 {
        "0 B".into()
    } else {
        format!("{:.1} MB", n as f64 / 1e6)
    }
}
fn button(id: usize, t: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    row()
        .id(("btn", id))
        .cursor_pointer()
        .rounded(px(6.))
        .h(px(24.))
        .px(px(11.))
        .bg(rgb(if primary { BLUE } else { 0xe9e9ea }))
        .hover(|s| s.opacity(0.75))
        .child(label(t, 13., if primary { 0xffffff } else { 0x252525 }))
}
#[derive(Default)]
struct Poo {
    items: Vec<Item>,
    page: usize,
    busy: bool,
    ask: bool,
    plans: bool,
    hidden: bool,
    review: Option<Vec<usize>>,
    status: String,
    free: u64,
    total: u64,
}
impl Poo {
    fn refresh(&mut self, delete: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let mut plan = vec![];
        if delete && let Some(ids) = self.review.take() {
            for id in ids {
                let i = &mut self.items[id];
                plan.push((i.path.clone(), std::mem::take(&mut i.files)))
            }
        }
        self.review = None;
        self.busy = true;
        self.status = if delete {
            "Cleaning…"
        } else {
            "Scanning… "
        }
        .into();
        cx.notify();
        self.items.clear();
        let drive = std::env::var_os("USERPROFILE").unwrap_or_default();
        self.free = fs2::available_space(&drive).unwrap_or(0);
        self.total = fs2::total_space(&drive).unwrap_or(0);
        let (tx, rx) = async_channel::unbounded();
        let task = cx.background_executor().spawn(async move {
            let skipped = scan::clean(plan);
            scan::scan(|i| {
                let _ = tx.try_send(i);
            });
            drop(tx);
            let drive = std::env::var_os("USERPROFILE").unwrap_or_default();
            (
                skipped,
                fs2::available_space(&drive).unwrap_or(0),
                fs2::total_space(&drive).unwrap_or(0),
            )
        });
        cx.spawn(async move |this, cx| {
            while let Ok(i) = rx.recv().await {
                if this
                    .update(cx, |s, cx| {
                        s.items.push(i);
                        s.status = "Scanning…".into();
                        cx.notify()
                    })
                    .is_err()
                {
                    return;
                }
            }
            let (skipped, free, total) = task.await;
            let _ = this.update(cx, |s, cx| {
                s.items.sort_by_key(|i| std::cmp::Reverse(i.size));
                s.free = free;
                s.total = total;
                s.busy = false;
                s.status = if delete {
                    format!("Cleanup finished · {skipped} skipped")
                } else {
                    "Scan complete".into()
                };
                cx.notify()
            });
        })
        .detach();
    }
}
impl Render for Poo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut links = vec![
            ("Overview", "\u{ec4a}", BLUE),
            ("Browse", "\u{e8fd}", BLUE),
            ("Projects", "\u{e8b7}", BLUE),
            ("Worktrees", "\u{e8ab}", BLUE),
            ("Elsewhere", "\u{e770}", BLUE),
            ("Backups", "\u{e7b8}", BLUE),
        ];
        links.extend(GROUPS);
        let mut side = col()
            .w(px(270.))
            .flex_shrink_0()
            .bg(rgb(0xedecec))
            .border_r_1()
            .border_color(rgb(0xd5d5d5))
            .px(px(10.));
        let mut lights = row().gap(px(9.)).pl(px(9.));
        for (k, c) in [0xff6058, 0xffbd2e, 0x28c840].into_iter().enumerate() {
            lights = lights.child(
                div()
                    .id(("light", k))
                    .size(px(14.))
                    .bg(rgb(c))
                    .rounded_full()
                    .cursor_pointer()
                    .on_click(move |_, w, cx| match k {
                        0 => cx.quit(),
                        1 => w.minimize_window(),
                        _ => w.zoom_window(),
                    }),
            )
        }
        let toggle = row()
            .id("sidebar")
            .size(px(36.))
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(0xd4d4d4))
            .bg(rgb(0xfafafa))
            .cursor_pointer()
            .child(icon("\u{e8a1}", 0x222222).w_auto())
            .on_click(cx.listener(|s, _, _, cx| {
                s.hidden = !s.hidden;
                cx.notify()
            }));
        let mut top = row()
            .h(px(52.))
            .flex_shrink_0()
            .justify_between()
            .child(lights)
            .child(toggle);
        if !self.hidden {
            side = side.child(top);
            top = row()
        }
        let visible = |p: usize, i: &Item| match p {
            0 | 1 => true,
            2 => i
                .path
                .parent()
                .and_then(|a| a.parent())
                .is_some_and(|a| a.ends_with("repos")),
            3 => i.group == 7,
            4 => matches!(i.group, 2 | 3) || i.title == "Downloads",
            5 => i.title == "Device backups",
            _ => i.group == p - 6,
        };
        let mut nav = col().id("navigation").overflow_y_scroll();
        for (k, &(name, glyph, color)) in links.iter().enumerate() {
            if k == 6 {
                nav = nav.child(
                    bold("Buckets", 12.)
                        .text_color(rgb(0xa1a1a1))
                        .mt(px(15.))
                        .mb(px(6.))
                        .pl(px(4.)),
                )
            }
            let amount = self
                .items
                .iter()
                .filter(|i| visible(k, i))
                .map(|i| i.size)
                .sum();
            nav = nav.child(
                row()
                    .id(("nav", k))
                    .flex_shrink_0()
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(k == self.page, |d| {
                        d.bg(rgb(0xd9d8d8)).font_weight(FontWeight::BOLD)
                    })
                    .hover(|d| d.bg(rgb(0xdedede)))
                    .child(icon(glyph, color))
                    .child(label(name, 13.5, 0x111111).flex_1())
                    .when((k == 4 || k >= 6) && amount > 0, |d| {
                        d.child(label(fmt(amount), 10.5, GRAY))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.page = k;
                        s.review = None;
                        cx.notify()
                    })),
            )
        }
        side = side.child(nav);
        let ids: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| visible(self.page, i))
            .map(|(k, _)| k)
            .collect();
        let eligible: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&k| self.items[k].eligible() > 0)
            .collect();
        let sum = |keys: &[usize]| keys.iter().map(|&k| self.items[k].eligible()).sum::<u64>();
        let ready = sum(&eligible);
        let held = self.items.iter().map(|i| i.size).sum::<u64>();
        let all = self.items.iter().map(Item::eligible).sum::<u64>();
        let other = self.total.saturating_sub(self.free + held);
        let mut bar = row()
            .w_full()
            .h(px(11.))
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(0xeeeeee));
        let mut legend = row().gap_x(px(22.)).gap_y(px(5.)).flex_wrap();
        for (name, n, color) in [
            ("Not in use", all, BLUE),
            ("Check first & kept", held - all, 0xb2b2b2),
            ("Other files", other, 0xe5e5e5),
            ("Free", self.free, 0xeeeeee),
        ] {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative(n as f32 / self.total.max(1) as f32))
                    .bg(rgb(color))
                    .when(name == "Other files", |d| {
                        d.child(div().size_full().bg(pattern_slash(rgb(0xb6b6b6), 1., 4.)))
                    }),
            );
            legend = legend.child(
                row()
                    .gap(px(5.))
                    .child(
                        div()
                            .size(px(10.))
                            .rounded(px(2.))
                            .bg(rgb(color))
                            .when(name == "Other files", |d| {
                                d.child(div().size_full().bg(pattern_slash(rgb(0xb6b6b6), 1., 4.)))
                            }),
                    )
                    .child(label(name, 12.5, GRAY))
                    .child(bold(fmt(n), 12.5)),
            )
        }
        let mut heading = row().h(px(52.)).px(px(19.)).flex_shrink_0().gap(px(10.));
        if self.hidden {
            heading = heading.child(top.gap(px(15.)))
        }
        heading = heading
            .child(
                col()
                    .flex_1()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move())
                    .child(bold(links[self.page].0, 14.))
                    .child(label(
                        format!("{} items · {}", ids.len(), self.status),
                        11.5,
                        GRAY,
                    )),
            )
            .child(
                row()
                    .id("refresh")
                    .cursor_pointer()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(0xe1e1e1))
                    .size(px(37.))
                    .justify_center()
                    .child(icon("\u{e72c}", 0x222222).w_auto())
                    .on_click(cx.listener(|s, _, _, cx| s.refresh(false, cx))),
            );
        heading = heading.child(
            row()
                .id("ask")
                .rounded_full()
                .h(px(37.))
                .px(px(10.))
                .border_1()
                .border_color(rgb(0xe1e1e1))
                .cursor_pointer()
                .child(label("✦  Ask ⌄", 13., 0x222222))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.ask = !s.ask;
                    cx.notify()
                })),
        );
        let mut body = col()
            .id((
                "body",
                self.page + if self.review.is_some() { 20 } else { 0 },
            ))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.))
            .pt(px(16.))
            .pb(px(25.))
            .gap(px(14.));
        if self.ask {
            let prompt = format!(
                "Which of these Windows storage categories should I review first? Explain risks before suggesting changes. Free space {}. {}",
                fmt(self.free),
                GROUPS
                    .iter()
                    .enumerate()
                    .map(|(g, (title, _, _))| format!(
                        "{title} {}",
                        fmt(self
                            .items
                            .iter()
                            .filter(|i| i.group == g)
                            .map(|i| i.size)
                            .sum())
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            body=body.child(col().gap_2().p_3().bg(rgb(CARD)).rounded_lg().child(label("Copy a question for your assistant with bucket totals only. No paths or files are shared.",12.,GRAY)).child(row().child(button(99,"Copy question",true).on_click(cx.listener(move|s,_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(prompt.clone()));s.ask=false;s.status="Question copied".into();cx.notify()})))));
        }
        if let Some(keys) = &self.review {
            body=body.child(bold(format!("Clean {} permanently?",sum(keys)),19.)).child(label("Only files older than 30 days. Close package managers first. This cannot be undone.",13.,GRAY))
 .child(row().gap(px(8.)).child(button(1,"Cancel",false).on_click(cx.listener(|s,_,_,cx|{s.review=None;cx.notify()}))).child(button(2,"Clean permanently",true).on_click(cx.listener(|s,_,_,cx|s.refresh(true,cx)))));
            for &k in keys {
                let i = &self.items[k];
                body = body.child(
                    col()
                        .bg(rgb(CARD))
                        .p_3()
                        .rounded_lg()
                        .child(bold(
                            format!(
                                "{} · {} files · {}",
                                i.title,
                                i.files.len(),
                                fmt(i.eligible())
                            ),
                            14.,
                        ))
                        .child(label(i.path.display().to_string(), 12., GRAY)),
                )
            }
        } else {
            if self.page == 0 {
                let head = row()
                    .gap(px(7.))
                    .child(bold(format!("{} free", fmt(self.free)), 17.))
                    .child(label(format!("of {}", fmt(self.total)), 12., GRAY).flex_1())
                    .child(button(0, "More plans    ⌄", false).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.plans = !s.plans;
                            cx.notify()
                        },
                    )))
                    .child(
                        button(1, format!("Clean {}…", fmt(ready)), true)
                            .when(ready == 0 || self.busy, |d| d.opacity(0.45))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if ready > 0 && !s.busy {
                                    s.review = Some(eligible.clone());
                                    cx.notify()
                                }
                            })),
                    );
                body = body.child(
                    col()
                        .flex_shrink_0()
                        .bg(rgb(CARD))
                        .rounded(px(12.))
                        .gap(px(8.))
                        .p(px(12.))
                        .child(head)
                        .child(bar)
                        .child(legend),
                );
            }
            if self.page == 0 {
                if self.plans {
                    body = body.child(
                        row()
                            .gap_2()
                            .child(button(90, "Logs only", false).on_click(cx.listener(
                                |s, _, _, cx| {
                                    s.page = 14;
                                    s.plans = false;
                                    cx.notify()
                                },
                            )))
                            .child(button(91, "Package caches", false).on_click(cx.listener(
                                |s, _, _, cx| {
                                    s.page = 10;
                                    s.plans = false;
                                    cx.notify()
                                },
                            ))),
                    )
                }
                body = body.child(
                    row()
                        .justify_between()
                        .child(bold(format!("Not in use · {}", fmt(ready)), 14.))
                        .child(
                            label("Browse all", 13., BLUE)
                                .id("browse")
                                .cursor_pointer()
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.page = 1;
                                    cx.notify()
                                })),
                        ),
                );
                if ready == 0 && !self.busy {
                    body = body.child(label(
                        "No npm logs or pip downloads older than 30 days.",
                        12.,
                        GRAY,
                    ))
                }
            }
            if ids.is_empty() {
                body = body.child(label(
                    if self.busy {
                        "Scanning local folders…"
                    } else {
                        "No matching folders found."
                    },
                    14.,
                    GRAY,
                ))
            }
            for (part, title) in [
                "Nothing to redo",
                "Downloads again when needed",
                "Check first & kept",
            ]
            .iter()
            .enumerate()
            {
                let keys: Vec<_> = ids
                    .iter()
                    .copied()
                    .filter(|&k| {
                        let i = &self.items[k];
                        part == if i.eligible() == 0 {
                            2
                        } else if i.group == 8 {
                            0
                        } else {
                            1
                        }
                    })
                    .collect();
                if keys.is_empty() {
                    continue;
                }
                let mut list = col()
                    .flex_shrink_0()
                    .rounded(px(12.))
                    .bg(rgb(CARD))
                    .overflow_hidden();
                for &k in &keys {
                    let i = &self.items[k];
                    let (_, glyph, color) = GROUPS[i.group];
                    let path = i.path.clone();
                    let detail = if self.page != 0 {
                        i.path.display().to_string()
                    } else if i.incomplete {
                        "Partial scan · click to open folder".into()
                    } else if part < 2 {
                        format!("{} files older than 30 days", i.files.len())
                    } else {
                        format!(
                            "{} files · {}",
                            i.count,
                            match i.group {
                                1 => "Rebuildable output",
                                2 => "Local models",
                                3 => "Virtual disk · logical size",
                                4 => "Package cache",
                                6 => "Installed dependencies",
                                7 => "Local checkouts",
                                _ => "View only",
                            }
                        )
                    };
                    list = list.child(
                        row()
                            .id(("file", k))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(0xeeeeef)))
                            .px(px(10.))
                            .gap(px(10.))
                            .child(
                                row()
                                    .size(px(26.))
                                    .justify_center()
                                    .bg(rgb(color))
                                    .rounded(px(6.))
                                    .child(icon(glyph, 0xffffff).w_auto().text_size(px(14.))),
                            )
                            .child(
                                row()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(46.))
                                    .when(k != keys[0], |d| {
                                        d.border_t_1().border_color(rgb(0xddddde))
                                    })
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .child(label(i.title.clone(), 13., 0x222222).truncate())
                                            .child(label(detail, 11., GRAY).truncate()),
                                    )
                                    .child(label(
                                        fmt(if part < 2 { i.eligible() } else { i.size }),
                                        13.,
                                        GRAY,
                                    ))
                                    .child(
                                        icon("\u{e946}", GRAY)
                                            .ml(px(10.))
                                            .w_auto()
                                            .text_size(px(12.)),
                                    ),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if !path.is_dir()
                                    || std::process::Command::new("explorer.exe")
                                        .arg(&path)
                                        .spawn()
                                        .is_err()
                                {
                                    s.status = "Cannot open folder. Refresh and try again.".into();
                                    cx.notify();
                                }
                            })),
                    )
                }
                let mut section = row()
                    .justify_between()
                    .h(px(21.))
                    .child(bold(*title, if part == 2 { 14. } else { 12. }));
                if part < 2 {
                    section = section.child(
                        button(10 + part, format!("Clean {}…", fmt(sum(&keys))), false).on_click(
                            cx.listener(move |s, _, _, cx| {
                                if !s.busy {
                                    s.review = Some(keys.clone());
                                    cx.notify()
                                }
                            }),
                        ),
                    )
                }
                body = body.child(col().flex_shrink_0().gap(px(6.)).child(section).child(list))
            }
        }
        row()
            .size_full()
            .font_family("Segoe UI")
            .bg(rgb(0xffffff))
            .when(!self.hidden, |d| d.child(side.h_full()))
            .child(col().flex_1().min_w_0().h_full().child(heading).child(body))
    }
}
fn main() {
    gpui_platform::application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(960.), px(640.)), cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Poo".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_min_size: Some(size(px(850.), px(480.))),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| {
                    let mut s = Poo::default();
                    s.refresh(false, cx);
                    s
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
