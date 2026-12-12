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
fn chevron(open: bool) -> Div {
    row().justify_center().size(px(12.)).ml(px(7.)).child(
        div()
            .font_family("Segoe Fluent Icons")
            .text_size(px(10.))
            .line_height(px(10.))
            .child(if open { "\u{e70e}" } else { "\u{e70d}" }),
    )
}
#[derive(Default)]
struct Poo {
    items: Vec<Item>,
    page: usize,
    busy: bool,
    pressed: Option<(usize, std::time::Instant)>,
    week: bool,
    expanded: Option<usize>,
    ask: bool,
    plans: bool,
    hidden: bool,
    review: Option<Vec<usize>>,
    status: String,
    free: u64,
    total: u64,
}
impl Poo {
    fn feedback(
        &self,
        cx: &Context<Self>,
        d: Stateful<Div>,
        id: usize,
        primary: bool,
        enabled: bool,
    ) -> Stateful<Div> {
        if !enabled {
            return d.opacity(0.48);
        }
        let down = rgb(if primary { 0x00479a } else { 0xb2c9e6 });
        let hover = rgb(if primary { 0x0065da } else { 0xd6e5f7 });
        let pressed = self.pressed.is_some_and(|(key, _)| key == id);
        d.cursor_pointer()
            .relative()
            .shadow_sm()
            .hover(move |s| s.bg(if pressed { down } else { hover }))
            .when(pressed, |s| s.top(px(1.)).bg(down).shadow_none())
            .active(move |s| s.top(px(1.)).bg(down).shadow_none())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, _, cx| {
                    let token = (id, std::time::Instant::now());
                    s.pressed = Some(token);
                    cx.notify();
                    let delay = cx
                        .background_executor()
                        .timer(std::time::Duration::from_millis(155));
                    cx.spawn(async move |this, cx| {
                        delay.await;
                        let _ = this.update(cx, |s, cx| {
                            if s.pressed == Some(token) {
                                s.pressed = None;
                                cx.notify()
                            }
                        });
                    })
                    .detach();
                }),
            )
    }
    fn button(
        &self,
        cx: &Context<Self>,
        id: usize,
        t: impl Into<SharedString>,
        primary: bool,
        enabled: bool,
    ) -> Stateful<Div> {
        let d = row()
            .id(("btn", id))
            .rounded(px(6.))
            .h(px(26.))
            .px(px(11.))
            .border_1()
            .border_color(rgb(if primary { 0x006be0 } else { 0xd4d6da }))
            .bg(rgb(if primary { BLUE } else { 0xf0f1f3 }))
            .child(label(t, 13., if primary { 0xffffff } else { 0x252525 }));
        self.feedback(cx, d, id, primary, enabled)
    }

    fn days(&self) -> u64 {
        if self.week { 7 } else { 30 }
    }
    fn cancel(&mut self) {
        self.review = None;
    }
    fn preview(&mut self, ids: &[usize]) {
        if self.busy {
            return;
        }
        let selected: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&k| self.items[k].eligible() > 0)
            .collect();
        self.review = (!selected.is_empty()).then_some(selected);
    }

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
        let days = self.days();
        let task = cx.background_executor().spawn(async move {
            let skipped = scan::clean(plan);
            scan::scan(days, |i| {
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let toggle = row()
            .id("sidebar")
            .map(|d| self.feedback(cx, d, 72, false, true))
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
            .when(!self.hidden, |bar| bar.child(bold("Poo", 15.).pl(px(10.))))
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
        let used = self.total.saturating_sub(self.free);
        let held = held.min(used).max(all);
        let other = used.saturating_sub(held);
        let mut bar = row()
            .w_full()
            .h(px(11.))
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(0xeeeeee));
        let mut legend = row().gap_x(px(22.)).gap_y(px(5.)).flex_wrap();
        for (name, n, color) in [
            ("Reclaimable", all, BLUE),
            ("Check first & kept", held - all, 0xb2b2b2),
            ("Other files", other, 0xe5e5e5),
            ("Free", self.free, 0xeeeeee),
        ] {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative(n as f32 / self.total.max(1) as f32))
                    .when(color == BLUE && n > 0, |d| d.min_w(px(3.)).flex_shrink_0())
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
                    .child(bold(fmt(n), 12.5).when(color == BLUE, |d| d.text_color(rgb(BLUE)))),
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
                    .child(bold(links[self.page].0, 14.))
                    .child(label(
                        format!(
                            "{} {} · {}",
                            ids.len(),
                            if ids.len() == 1 { "item" } else { "items" },
                            self.status
                        ),
                        11.5,
                        GRAY,
                    )),
            )
            .child(
                row()
                    .id("refresh")
                    .map(|d| self.feedback(cx, d, 71, false, !self.busy))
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
                .map(|d| self.feedback(cx, d, 70, false, true))
                .rounded_full()
                .h(px(37.))
                .px(px(10.))
                .border_1()
                .border_color(rgb(0xe1e1e1))
                .cursor_pointer()
                .when(self.ask, |d| d.bg(rgb(0xe1eeff)))
                .child(label("✦  Ask", 13., 0x222222))
                .child(chevron(self.ask))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.ask = !s.ask;
                    s.plans = false;
                    cx.notify()
                })),
        );
        let mut body = col()
            .id((
                "body",
                self.page
                    + if self.ask { 40 } else { 0 }
                    + if self.review.is_some() { 20 } else { 0 },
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
            body=body.child(col().gap_2().p_3().bg(rgb(CARD)).rounded_lg().child(label("Copy a question for your assistant with bucket totals only. No paths or files are shared.",12.,GRAY)).child(row().child(self.button(cx,99,"Copy question",true,true).on_click(cx.listener(move|s,_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(prompt.clone()));s.ask=false;s.status="Question copied".into();cx.notify()})))));
        }
        if let Some(keys) = &self.review {
            body=body.child(bold(format!("Clean {} permanently?",sum(keys)),19.)).child(label(format!("Files last modified over {} days ago. Close package managers first. This bypasses the Recycle Bin.",self.days()),13.,GRAY))
 .child(row().gap(px(8.)).child(self.button(cx,3,"Cancel",false,true).on_click(cx.listener(|s,_,_,cx|{s.cancel();cx.notify()}))).child(self.button(cx,2,"Clean permanently",true,true).on_click(cx.listener(|s,_,_,cx|s.refresh(true,cx)))));
            for &k in keys {
                let i = &self.items[k];
                body = body.child(
                    col()
                        .bg(rgb(CARD))
                        .p_3()
                        .rounded_lg()
                        .child(bold(
                            format!(
                                "{} · {} · {}",
                                i.title,
                                file_count(i.files.len() as u64),
                                fmt(i.eligible())
                            ),
                            14.,
                        ))
                        .child(label(i.path.display().to_string(), 12., GRAY))
                        .child(label(reason(i.group, self.days()), 12., GRAY)),
                )
            }
        } else {
            if self.page == 0 {
                let head = row()
                    .gap(px(7.))
                    .child(bold(format!("{} free", fmt(self.free)), 17.))
                    .child(label(format!("of {}", fmt(self.total)), 12., GRAY).flex_1())
                    .child(
                        self.button(cx, 0, "More plans", false, true)
                            .when(self.plans, |d| d.bg(rgb(0xd7eaff)))
                            .child(chevron(self.plans))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.plans = !s.plans;
                                s.ask = false;
                                cx.notify()
                            })),
                    )
                    .child(
                        self.button(
                            cx,
                            1,
                            if self.busy {
                                "Scanning…".into()
                            } else if ready == 0 {
                                "Nothing to clean".into()
                            } else {
                                format!("Clean {}…", fmt(ready))
                            },
                            true,
                            ready > 0 && !self.busy,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if ready > 0 && !s.busy {
                                s.preview(&eligible);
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
                    let mut plans = row().gap_2().child(label("Minimum age", 12., GRAY));
                    for (id, days) in [30, 7].into_iter().enumerate() {
                        plans = plans.child(
                            self.button(
                                cx,
                                90 + id,
                                format!("{days} days"),
                                self.days() == days,
                                !self.busy,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    if !s.busy {
                                        s.week = days == 7;
                                        s.plans = false;
                                        s.refresh(false, cx)
                                    }
                                },
                            )),
                        );
                    }
                    body = body.child(plans);
                }
                body = body.child(
                    row()
                        .justify_between()
                        .child(bold(
                            format!("Reclaimable · {}  ·  {}+ days", fmt(ready), self.days()),
                            14.,
                        ))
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
                        format!("No eligible npm logs or pip / NuGet downloads older than {} days. Other files are protected.",self.days()),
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
            let mut groups = [8, 4, 1, 3, 5, 6, 2, 7, 0];
            groups.sort_by_key(|&g| {
                !ids.iter()
                    .any(|&k| self.items[k].group == g && self.items[k].eligible() > 0)
            });
            for part in groups {
                let keys: Vec<_> = ids
                    .iter()
                    .copied()
                    .filter(|&k| self.items[k].group == part)
                    .collect();
                if keys.is_empty() {
                    continue;
                }
                let expanded = self.expanded == Some(part);
                let amount = sum(&keys);
                let mut list = col()
                    .flex_shrink_0()
                    .rounded(px(12.))
                    .bg(rgb(CARD))
                    .overflow_hidden();
                for &k in &keys {
                    let i = &self.items[k];
                    let (_, glyph, color) = GROUPS[i.group];
                    let path = i.path.clone();
                    let detail = details(i);
                    let show_path = self.page != 0 || expanded;
                    let summary = format!(
                        "{} total · {} eligible · {} kept",
                        fmt(i.size),
                        fmt(i.eligible()),
                        fmt(i.size - i.eligible())
                    );
                    list = list.child(
                        row()
                            .id(("file", k))
                            .active(|d| d.bg(rgb(0xd8e8fb)))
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
                                    .h(px(if expanded {
                                        90.
                                    } else if show_path {
                                        72.
                                    } else {
                                        53.
                                    }))
                                    .when(k != keys[0], |d| {
                                        d.border_t_1().border_color(rgb(0xddddde))
                                    })
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .child(label(i.title.clone(), 13., 0x222222).truncate())
                                            .child(label(detail, 11., GRAY).truncate())
                                            .when(expanded, |d| {
                                                d.child(label(summary, 11., 0x404045))
                                            })
                                            .when(show_path, |d| {
                                                d.child(
                                                    label(i.path.display().to_string(), 11., GRAY)
                                                        .truncate(),
                                                )
                                            }),
                                    )
                                    .child(label(
                                        if i.eligible() > 0 {
                                            format!("{} eligible", fmt(i.eligible()))
                                        } else {
                                            fmt(i.size)
                                        },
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
                let mut section = row().gap_2().child(bold(GROUPS[part].0, 13.).flex_1());
                section = section.child(
                    self.button(
                        cx,
                        30 + part,
                        if expanded { "Hide details" } else { "Review" },
                        false,
                        true,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.expanded = if expanded { None } else { Some(part) };
                        cx.notify()
                    })),
                );
                if amount > 0 {
                    section = section.child(
                        self.button(
                            cx,
                            10 + part,
                            format!("Clean {}…", fmt(amount)),
                            false,
                            !self.busy,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.preview(&keys);
                            cx.notify()
                        })),
                    );
                }
                body = body.child(
                    col()
                        .flex_shrink_0()
                        .gap(px(5.))
                        .child(section)
                        .child(label(reason(part, self.days()), 12., 0x626267))
                        .child(list),
                );
            }
        }
        col()
            .size_full()
            .font_family("Segoe UI")
            .when(!window.is_fullscreen(), |root| {
                root.child(titlebar(window, self.hidden))
            })
            .child(
                row()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(0xffffff))
                    .when(!self.hidden, |d| d.child(side.h_full()))
                    .child(col().flex_1().min_w_0().h_full().child(heading).child(body)),
            )
    }
}
fn titlebar(window: &Window, hidden: bool) -> Stateful<Div> {
    let control = |id: &'static str, glyph: &'static str, area: WindowControlArea| {
        let close = area == WindowControlArea::Close;
        row()
            .id(id)
            .occlude()
            .w(px(46.))
            .h_full()
            .justify_center()
            .text_color(rgb(0x383838))
            .hover(move |style| {
                if close {
                    style.bg(rgb(0xe81123)).text_color(rgb(0xffffff))
                } else {
                    style.bg(rgb(0xe6e6e6))
                }
            })
            .window_control_area(area)
            .child(
                div()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(10.))
                    .line_height(px(10.))
                    .child(glyph),
            )
    };
    row()
        .id("titlebar")
        .h(px(32.))
        .flex_shrink_0()
        .bg(rgb(0xffffff))
        .window_control_area(WindowControlArea::Drag)
        .when(!hidden, |bar| {
            bar.child(
                div()
                    .w(px(270.))
                    .h_full()
                    .bg(rgb(0xedecec))
                    .border_r_1()
                    .border_color(rgb(0xd5d5d5)),
            )
        })
        .child(div().flex_1())
        .child(control(
            "window-minimize",
            "\u{e921}",
            WindowControlArea::Min,
        ))
        .child(if window.is_maximized() {
            control("window-restore", "\u{e923}", WindowControlArea::Max)
        } else {
            control("window-maximize", "\u{e922}", WindowControlArea::Max)
        })
        .child(control(
            "window-close",
            "\u{e8bb}",
            WindowControlArea::Close,
        ))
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
fn reason(group: usize, days: u64) -> String {
    match group {
0=>"Shaders rebuild on launch. Active graphics caches are protected.",
1=>"Builds regenerate output, but these folders can also contain custom files. Review only.",
2=>"Removing models can require large downloads or lose local changes. Review only.",
3=>"Virtual disks can hold databases and volumes. Logical size only. Review in Docker.",
4=>return format!("Only pip and NuGet HTTP files older than {days} days qualify. Packages download again as needed."),
5=>"Downloads and backups may be your only copy. Review manually before deleting.",
6=>"Dependencies may contain local changes. Check the project before reinstalling.",
7=>"Worktrees can contain uncommitted edits. Review them in Git.",
_=>return format!("Only npm logs older than {days} days qualify. Temp files and crash dumps stay in place.")
}.into()
}
fn file_count(n: u64) -> String {
    if n == 1 {
        "1 file".into()
    } else {
        format!("{n} files")
    }
}
fn details(i: &Item) -> String {
    let mut text = format!("{} · Last used unknown", file_count(i.count));
    if i.incomplete {
        return format!("Partial scan · {text}");
    }
    if let Some(t) = i.modified {
        let dt: chrono::DateTime<chrono::Local> = t.into();
        let age = match t.elapsed().map(|d| d.as_secs() / 86400) {
            Ok(0) => "under 24h ago".into(),
            Ok(1) => "1 day ago".into(),
            Ok(n) => format!("{n} days ago"),
            Err(_) => "future date".into(),
        };
        text.push_str(&format!(
            " · Last modified {age} ({})",
            dt.format("%Y-%m-%d %H:%M")
        ));
    }
    text
}
