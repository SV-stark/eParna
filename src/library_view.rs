use crate::library::{book_pct, book_subtitle, book_title, cover_for, simple_hash, truncate};
use crate::models::{RecentBook, relink_recent_book};
use crate::network::{download_opds_book, fetch_opds_feed};
use crate::renderer::is_palette_dark;
use crate::ui_helpers::*;
use crate::{ReaderView, notify_simple, pick_ebook_file};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable, TitleBar,
    button::{Button, ButtonVariants},
    input::Input,
    menu::{ContextMenuExt as _, PopupMenuItem},
    progress::Progress,
    scroll::ScrollableElement,
    tab::{Tab, TabBar},
    tag::Tag,
    text::TextView,
    v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

impl ReaderView {
    pub(crate) fn render_library(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
        palette: ThemePalette,
    ) -> AnyElement {
        let on_open = cx.listener(|view, _ev, window, cx| {
            if let Some(path) = pick_ebook_file() {
                view.open_file(path, window, cx);
            }
        });
        let on_scan = cx.listener(|view, _ev, window, cx| {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                view.scan_folder(folder, window, cx);
            }
        });
        let sort_label = match self.library_sort {
            0 => "Recent",
            1 => "Title",
            _ => "Path",
        };
        let on_sort = cx.listener(|view, _ev, _w, cx| {
            view.library_sort = (view.library_sort + 1) % 3;
            cx.notify();
        });

        let is_list_view = self.state.library_view_mode == "list";
        let is_dark = is_palette_dark(&self.theme, &palette);

        let total_books = self.state.recent.len();
        let reading_count = self
            .state
            .recent
            .iter()
            .filter(|r| r.status != "finished" && r.status != "want")
            .count();
        let fav_count = self.state.recent.iter().filter(|r| r.favorite).count();
        let finished_count = self
            .state
            .recent
            .iter()
            .filter(|r| r.status == "finished" || (r.total > 0 && r.section + 1 >= r.total))
            .count();
        let want_count = self
            .state
            .recent
            .iter()
            .filter(|r| r.status == "want")
            .count();

        let header_subtitle = if total_books == 0 {
            "eBook Reader".to_string()
        } else if total_books == 1 {
            "1 book".to_string()
        } else {
            format!("{total_books} books")
        };

        let header = TitleBar::new()
            .bg(palette.surface)
            .border_b_1()
            .border_color(palette.border)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .pr_2()
                    .child(
                        h_flex()
                            .id("lib-about")
                            .items_center()
                            .gap_2()
                            .rounded_md()
                            .px_1()
                            .py_0p5()
                            .hover(|s| s.bg(palette.bg))
                            .on_click(
                                cx.listener(|v, _, window, cx| v.show_about_modal(window, cx)),
                            )
                            .child(div().w(px(20.0)).h(px(20.0)).overflow_hidden().child(
                                TextView::html(
                                    "app-logo",
                                    format!(
                                        "<img src=\"{}\" width=\"20\" height=\"20\"/>",
                                        app_icon_data_uri()
                                    ),
                                ),
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("eParna"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(palette.muted)
                                    .child(format!("\u{00b7} {header_subtitle}")),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("lib-stats")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Info)
                                    .label("Stats")
                                    .tooltip("Reading stats & daily goal")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.show_reading_stats_modal(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("lib-theme-toggle")
                                    .xsmall()
                                    .ghost()
                                    .icon(if is_dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    })
                                    .tooltip(if is_dark {
                                        "Switch to Light theme"
                                    } else {
                                        "Switch to Dark theme"
                                    })
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.set_theme(if is_dark { "Light" } else { "Dark" }, cx);
                                    })),
                            )
                            .child(
                                Button::new("scanlib")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label("Scan folder\u{2026}")
                                    .on_click(on_scan),
                            )
                            .child(
                                Button::new("openlib")
                                    .xsmall()
                                    .primary()
                                    .icon(IconName::BookOpen)
                                    .label("Open file\u{2026}")
                                    .on_click(on_open),
                            ),
                    ),
            );

        let shelf_tabs = TabBar::new("lib-shelves")
            .segmented()
            .small()
            .selected_index(self.library_shelf_filter)
            .on_click(cx.listener(|v, &idx, _, cx| {
                v.library_shelf_filter = idx;
                cx.notify();
            }))
            .child(Tab::new().label(format!("All ({total_books})")))
            .child(Tab::new().label(format!("Reading ({reading_count})")))
            .child(Tab::new().label(format!("Favorites ({fav_count})")))
            .child(Tab::new().label(format!("Finished ({finished_count})")))
            .child(Tab::new().label(format!("Want ({want_count})")));

        let view_mode_tabs = TabBar::new("lib-view-mode")
            .segmented()
            .small()
            .selected_index(if is_list_view { 1 } else { 0 })
            .on_click(cx.listener(|v, &idx, _, cx| {
                v.state.library_view_mode = if idx == 1 {
                    "list".into()
                } else {
                    "grid".into()
                };
                v.save_state();
                cx.notify();
            }))
            .child(
                Tab::new()
                    .icon(IconName::LayoutDashboard)
                    .aria_label("Grid view"),
            )
            .child(Tab::new().icon(IconName::Menu).aria_label("List view"));

        let toolbar = h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .gap_3()
            .flex_wrap()
            .child(shelf_tabs)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Input::new(&self.library_search_input).small().w(rems(14.0)))
                    .child(
                        Button::new("sortlib")
                            .small()
                            .ghost()
                            .icon(IconName::SortAscending)
                            .label(sort_label)
                            .tooltip("Cycle sort order")
                            .on_click(on_sort),
                    )
                    .child(view_mode_tabs),
            );

        let mut scroll_body = v_flex().w_full().gap_4().pb_6();
        scroll_body = scroll_body.child(toolbar);

        let q = self.library_search_input.read(cx).value().to_lowercase();
        let mut recent = self.state.recent.clone();
        match self.library_sort {
            1 => recent.sort_by_key(|a| a.title.to_lowercase()),
            2 => recent.sort_by_key(|a| a.path.to_lowercase()),
            _ => {}
        }

        let mut in_progress: Vec<&RecentBook> = recent
            .iter()
            .filter(|r| r.total > 0 && r.section > 0 && r.section + 1 < r.total)
            .collect();
        in_progress.sort_by_key(|r| std::cmp::Reverse(r.opened.clone()));
        if !in_progress.is_empty() && q.is_empty() && self.library_shelf_filter == 0 {
            scroll_body = scroll_body.child(section_heading("Continue reading"));
            let mut row = h_flex().gap_3().flex_wrap();
            for r in in_progress.iter().take(4) {
                let id = format!("cont-{:x}", simple_hash(&r.path));
                let on_open_book = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, window, cx| {
                        view.open_file(PathBuf::from(p.clone()), window, cx);
                    })
                };
                let on_fav = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, _w, cx| view.toggle_favorite(p.clone(), cx))
                };
                let on_open_card = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, window, cx| {
                        view.open_file(PathBuf::from(p.clone()), window, cx);
                    })
                };
                row = row.child(wide_tile(
                    BookTileMeta {
                        id: id.clone(),
                        cover: cover_for(&self.covers, r),
                        title: book_title(r),
                        subtitle: book_subtitle(r),
                        format: r.format.clone(),
                        pct: book_pct(r),
                    },
                    palette,
                    on_open_card,
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            Button::new(format!("{id}-open"))
                                .small()
                                .outline()
                                .icon(IconName::BookOpen)
                                .label("Resume")
                                .on_click(on_open_book),
                        )
                        .child(
                            Button::new(format!("{id}-fav"))
                                .xsmall()
                                .ghost()
                                .icon(if r.favorite {
                                    IconName::StarFill
                                } else {
                                    IconName::Star
                                })
                                .tooltip("Toggle favorite")
                                .on_click(on_fav),
                        )
                        .into_any_element(),
                ));
            }
            scroll_body = scroll_body.child(row);
        }

        if !q.trim().is_empty() && q.trim().chars().count() >= 2 {
            let ft_hits = self.library_index.search(q.trim(), 8);
            if !ft_hits.is_empty() {
                scroll_body = scroll_body.child(section_heading("Full-text matches"));
                let mut hits_col = v_flex().gap_1().w_full();
                for hit in ft_hits.into_iter() {
                    let hit_path = hit.path.clone();
                    let hit_sec = hit.section_index;
                    let hit_id =
                        SharedString::from(format!("ft-{:x}-{}", simple_hash(&hit_path), hit_sec));
                    hits_col = hits_col.child(
                        Button::new(hit_id)
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .label(format!(
                                "{} (sec {}): {}",
                                hit.title,
                                hit_sec + 1,
                                truncate(&hit.snippet, 90)
                            ))
                            .on_click(cx.listener(move |view, _ev, window, cx| {
                                if let Some(r) =
                                    view.state.recent.iter_mut().find(|r| r.path == hit_path)
                                {
                                    r.section = hit_sec;
                                }
                                view.open_file(PathBuf::from(hit_path.clone()), window, cx);
                            })),
                    );
                }
                scroll_body = scroll_body.child(hits_col);
            }
        }

        if !recent.is_empty() {
            let shelf_title = match self.library_shelf_filter {
                1 => "Reading",
                2 => "Favorites",
                3 => "Finished",
                4 => "Want to read",
                _ => "Library",
            };
            scroll_body = scroll_body.child(section_heading(shelf_title));
        }

        let filtered = self.filtered_recent_books(&q);
        let shown = filtered.len();
        if is_list_view {
            // ---- Virtualized List View Layout -----------------------------------
            if shown > 0 {
                let item_sizes = std::rc::Rc::new(vec![size(px(900.0), px(82.0)); filtered.len()]);
                let list_h = (shown.min(8) as f32) * 82.0;
                let covers = self.covers.clone();
                let vlist = v_virtual_list(
                    cx.entity().clone(),
                    "lib-vlist",
                    item_sizes,
                    move |view_ent, range, _window, cx| {
                        let entity_for_menu = cx.entity().clone();
                        let sel_p = view_ent.library_selected_path.clone();
                        range
                            .map(|idx| {
                                let r = &filtered[idx];
                                let id = format!("list-bk-{:x}", simple_hash(&r.path));
                                let pct = book_pct(r);
                                let is_selected = sel_p.as_deref() == Some(r.path.as_str());
                                let is_missing = view_ent.missing_paths.contains(&r.path);
                                let on_open_book = {
                                    let p = r.path.clone();
                                    let book_c = r.clone();
                                    cx.listener(move |view, _ev, window, cx| {
                                        view.library_selected_path = Some(p.clone());
                                        if is_missing {
                                            view.open_quick_look(book_c.clone(), window, cx);
                                        } else {
                                            view.open_file(PathBuf::from(p.clone()), window, cx);
                                        }
                                    })
                                };
                                let on_fav = {
                                    let p = r.path.clone();
                                    cx.listener(move |view, _ev, _w, cx| {
                                        view.toggle_favorite(p.clone(), cx)
                                    })
                                };
                                let on_status = {
                                    let p = r.path.clone();
                                    cx.listener(move |view, _ev, _w, cx| {
                                        view.cycle_book_status(p.clone(), cx)
                                    })
                                };
                                let on_ql = {
                                    let book_c = r.clone();
                                    cx.listener(move |view, _ev, window, cx| {
                                        view.library_selected_path = Some(book_c.path.clone());
                                        view.open_quick_look(book_c.clone(), window, cx);
                                    })
                                };
                                let status_badge = if is_missing {
                                    "Missing"
                                } else {
                                    match r.status.as_str() {
                                        "finished" => "Done",
                                        "want" => "Want",
                                        _ => "Reading",
                                    }
                                };
                                let on_open_row = {
                                    let p = r.path.clone();
                                    let book_c = r.clone();
                                    cx.listener(move |view, _ev, window, cx| {
                                        view.library_selected_path = Some(p.clone());
                                        if is_missing {
                                            view.open_quick_look(book_c.clone(), window, cx);
                                        } else {
                                            view.open_file(PathBuf::from(p.clone()), window, cx);
                                        }
                                    })
                                };
                                let fmt_label = if r.format.is_empty() {
                                    "EBOOK".to_string()
                                } else {
                                    r.format.to_uppercase()
                                };
                                let menu_book = r.clone();
                                let menu_ent = entity_for_menu.clone();
                                let row_card = h_flex()
                                    .w_full()
                                    .p_2p5()
                                    .gap_3()
                                    .rounded_lg()
                                    .bg(palette.surface)
                                    .border_1()
                                    .border_color(if is_selected {
                                        cx.theme().ring
                                    } else {
                                        palette.border
                                    })
                                    .hover(|s| s.border_color(palette.muted))
                                    .items_center()
                                    .child(
                                        h_flex()
                                            .id(format!("{id}-row"))
                                            .flex_1()
                                            .min_w_0()
                                            .gap_3()
                                            .items_center()
                                            .on_click(on_open_row)
                                            .child(cover_art(
                                                format!("{id}-c"),
                                                cover_for(&covers, r),
                                                &book_title(r),
                                                &r.format,
                                                palette,
                                                40.0,
                                                56.0,
                                            ))
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap_0p5()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .child(truncate(&book_title(r), 64)),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(palette.muted)
                                                            .child(book_subtitle(r)),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(palette.muted)
                                                            .child(format!(
                                                                "{} min read \u{b7} {} sections",
                                                                r.reading_time_secs / 60,
                                                                r.total
                                                            )),
                                                    ),
                                            ),
                                    )
                                    .child(Tag::secondary().xsmall().child(fmt_label))
                                    .child(
                                        h_flex()
                                            .w(rems(8.0))
                                            .gap_2()
                                            .items_center()
                                            .child(
                                                div().flex_1().child(
                                                    Progress::new(format!("{id}-p")).value(pct),
                                                ),
                                            )
                                            .child(
                                                div()
                                                    .w(rems(2.0))
                                                    .text_xs()
                                                    .text_color(palette.muted)
                                                    .text_align(TextAlign::Right)
                                                    .child(format!("{pct:.0}%")),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(
                                                Button::new(format!("{id}-open"))
                                                    .small()
                                                    .outline()
                                                    .label("Read")
                                                    .on_click(on_open_book),
                                            )
                                            .child(
                                                Button::new(format!("{id}-st"))
                                                    .xsmall()
                                                    .ghost()
                                                    .label(status_badge)
                                                    .tooltip(if is_missing {
                                                        "File not found on disk"
                                                    } else {
                                                        "Cycle reading status"
                                                    })
                                                    .on_click(on_status),
                                            )
                                            .when(is_missing, |row| {
                                                let old_p = r.path.clone();
                                                row.child(
                                                    Button::new(format!("{id}-loc"))
                                                        .xsmall()
                                                        .ghost()
                                                        .label("Locate\u{2026}")
                                                        .tooltip("Relink moved ebook file")
                                                        .on_click(cx.listener(
                                                            move |view, _ev, window, cx| {
                                                                if let Some(new_path) =
                                                                    pick_ebook_file()
                                                                {
                                                                    let new_str = new_path
                                                                        .to_string_lossy()
                                                                        .to_string();
                                                                    if relink_recent_book(
                                                                        &mut view.state,
                                                                        &old_p,
                                                                        new_str,
                                                                    ) {
                                                                        view.save_state();
                                                                        view.refresh_missing_paths(
                                                                            cx,
                                                                        );
                                                                        notify_simple(
                                                                            window,
                                                                            cx,
                                                                            "Book Relinked",
                                                                            format!(
                                                                                "{}",
                                                                                new_path.display()
                                                                            ),
                                                                        );
                                                                        cx.notify();
                                                                    }
                                                                }
                                                            },
                                                        )),
                                                )
                                            })
                                            .child(
                                                Button::new(format!("{id}-ql"))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Eye)
                                                    .tooltip("Quick Look (Space)")
                                                    .on_click(on_ql),
                                            )
                                            .child(
                                                Button::new(format!("{id}-fav"))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(if r.favorite {
                                                        IconName::StarFill
                                                    } else {
                                                        IconName::Star
                                                    })
                                                    .tooltip("Toggle favorite")
                                                    .on_click(on_fav),
                                            ),
                                    )
                                    .context_menu(move |menu, _, _| {
                                        book_context_menu(
                                            menu,
                                            menu_book.clone(),
                                            is_missing,
                                            menu_ent.clone(),
                                        )
                                    });
                                div().pb_2().child(row_card)
                            })
                            .collect()
                    },
                )
                .track_scroll(&self.library_list_scroll);
                scroll_body = scroll_body.child(div().w_full().h(px(list_h)).child(vlist));
            }
        } else {
            // ---- Virtualized Grid View Layout -----------------------------------
            if shown > 0 {
                const COLS: usize = 4;
                let row_count = filtered.len().div_ceil(COLS);
                let item_sizes = std::rc::Rc::new(vec![size(px(900.0), px(332.0)); row_count]);
                let grid_h = (row_count.min(3) as f32) * 332.0;
                let covers = self.covers.clone();
                let vgrid = v_virtual_list(
                    cx.entity().clone(),
                    "lib-vgrid",
                    item_sizes,
                    move |view_ent, range, _window, cx| {
                        let entity_for_menu = cx.entity().clone();
                        let sel_p = view_ent.library_selected_path.clone();
                        range
                            .map(|row_idx| {
                                let start = row_idx * COLS;
                                let end = (start + COLS).min(filtered.len());
                                let mut row = h_flex().gap_3().pb_3().items_start();
                                for r in &filtered[start..end] {
                                    let id = format!("grid-bk-{:x}", simple_hash(&r.path));
                                    let pct = book_pct(r);
                                    let is_selected = sel_p.as_deref() == Some(r.path.as_str());
                                    let is_missing = view_ent.missing_paths.contains(&r.path);
                                    let on_open_book = {
                                        let p = r.path.clone();
                                        let book_c = r.clone();
                                        cx.listener(move |view, _ev, window, cx| {
                                            view.library_selected_path = Some(p.clone());
                                            if is_missing {
                                                view.open_quick_look(book_c.clone(), window, cx);
                                            } else {
                                                view.open_file(
                                                    PathBuf::from(p.clone()),
                                                    window,
                                                    cx,
                                                );
                                            }
                                        })
                                    };
                                    let on_fav = {
                                        let p = r.path.clone();
                                        cx.listener(move |view, _ev, _w, cx| {
                                            view.toggle_favorite(p.clone(), cx)
                                        })
                                    };
                                    let on_status = {
                                        let p = r.path.clone();
                                        cx.listener(move |view, _ev, _w, cx| {
                                            view.cycle_book_status(p.clone(), cx)
                                        })
                                    };
                                    let on_ql = {
                                        let book_c = r.clone();
                                        cx.listener(move |view, _ev, window, cx| {
                                            view.library_selected_path = Some(book_c.path.clone());
                                            view.open_quick_look(book_c.clone(), window, cx);
                                        })
                                    };
                                    let status_badge = if is_missing {
                                        "Missing"
                                    } else {
                                        match r.status.as_str() {
                                            "finished" => "Done",
                                            "want" => "Want",
                                            _ => "Reading",
                                        }
                                    };
                                    let mut left_footer = h_flex().gap_1().items_center().child(
                                        Button::new(format!("{id}-st"))
                                            .xsmall()
                                            .ghost()
                                            .label(status_badge)
                                            .tooltip(if is_missing {
                                                "File not found on disk"
                                            } else {
                                                "Cycle reading status"
                                            })
                                            .on_click(on_status),
                                    );
                                    if is_missing {
                                        let old_p = r.path.clone();
                                        left_footer = left_footer.child(
                                            Button::new(format!("{id}-loc"))
                                                .xsmall()
                                                .ghost()
                                                .label("Locate\u{2026}")
                                                .tooltip("Relink moved ebook file")
                                                .on_click(cx.listener(
                                                    move |view, _ev, window, cx| {
                                                        if let Some(new_path) = pick_ebook_file() {
                                                            let new_str = new_path
                                                                .to_string_lossy()
                                                                .to_string();
                                                            if relink_recent_book(
                                                                &mut view.state,
                                                                &old_p,
                                                                new_str,
                                                            ) {
                                                                view.save_state();
                                                                view.refresh_missing_paths(cx);
                                                                notify_simple(
                                                                    window,
                                                                    cx,
                                                                    "Book Relinked",
                                                                    format!(
                                                                        "{}",
                                                                        new_path.display()
                                                                    ),
                                                                );
                                                                cx.notify();
                                                            }
                                                        }
                                                    },
                                                )),
                                        );
                                    }
                                    let tile = grid_tile(
                                        BookTileMeta {
                                            id: id.clone(),
                                            cover: cover_for(&covers, r),
                                            title: book_title(r),
                                            subtitle: book_subtitle(r),
                                            format: r.format.clone(),
                                            pct,
                                        },
                                        palette,
                                        on_open_book,
                                        h_flex()
                                            .w_full()
                                            .justify_between()
                                            .items_center()
                                            .child(left_footer)
                                            .child(
                                                h_flex()
                                                    .gap_0p5()
                                                    .items_center()
                                                    .child(
                                                        Button::new(format!("{id}-ql"))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(IconName::Eye)
                                                            .tooltip("Quick Look (Space)")
                                                            .on_click(on_ql),
                                                    )
                                                    .child(
                                                        Button::new(format!("{id}-fav"))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(if r.favorite {
                                                                IconName::StarFill
                                                            } else {
                                                                IconName::Star
                                                            })
                                                            .tooltip("Toggle favorite")
                                                            .on_click(on_fav),
                                                    ),
                                            )
                                            .into_any_element(),
                                    );
                                    let menu_book = r.clone();
                                    let menu_ent = entity_for_menu.clone();
                                    let wrapped = div()
                                        .rounded_lg()
                                        .when(is_selected, |d| {
                                            d.border_2().border_color(cx.theme().ring)
                                        })
                                        .child(tile)
                                        .context_menu(move |menu, _, _| {
                                            book_context_menu(
                                                menu,
                                                menu_book.clone(),
                                                is_missing,
                                                menu_ent.clone(),
                                            )
                                        });
                                    row = row.child(wrapped);
                                }
                                row
                            })
                            .collect()
                    },
                )
                .track_scroll(&self.library_grid_scroll);
                scroll_body = scroll_body.child(div().w_full().h(px(grid_h)).child(vgrid));
            }
        }

        if shown == 0 {
            if self.state.recent.is_empty() {
                let on_open_empty = cx.listener(|view, _ev, window, cx| {
                    if let Some(path) = pick_ebook_file() {
                        view.open_file(path, window, cx);
                    }
                });
                let on_scan_empty = cx.listener(|view, _ev, window, cx| {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        view.scan_folder(folder, window, cx);
                    }
                });
                scroll_body = scroll_body.child(
                    v_flex()
                        .w_full()
                        .p_8()
                        .gap_3()
                        .items_center()
                        .rounded_lg()
                        .bg(palette.surface)
                        .border_1()
                        .border_color(palette.border)
                        .child(
                            div()
                                .p_3()
                                .rounded_full()
                                .bg(palette.bg)
                                .border_1()
                                .border_color(palette.border)
                                .child(
                                    Icon::new(IconName::BookOpen)
                                        .large()
                                        .text_color(palette.muted),
                                ),
                        )
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Your library is empty"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(palette.muted)
                                .text_align(TextAlign::Center)
                                .child("Open an eBook, scan a folder, or drag and drop files anywhere in this window."),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.muted)
                                .text_align(TextAlign::Center)
                                .child("Supports EPUB, KEPUB, PDF, MOBI, AZW3, KFX, FB2, DOCX, CBZ, Markdown, and 20+ more"),
                        )
                        .child(
                            h_flex()
                                .pt_1()
                                .gap_2()
                                .child(
                                    Button::new("empty-open")
                                        .primary()
                                        .icon(IconName::BookOpen)
                                        .label("Open file\u{2026}")
                                        .on_click(on_open_empty),
                                )
                                .child(
                                    Button::new("empty-scan")
                                        .outline()
                                        .icon(IconName::FolderOpen)
                                        .label("Scan folder\u{2026}")
                                        .on_click(on_scan_empty),
                                ),
                        ),
                );
            } else {
                scroll_body = scroll_body.child(empty_state(
                    IconName::Inbox,
                    "No matching books",
                    "Try a different shelf or clear your search filter.",
                    palette,
                ));
            }
        }

        // Collapsible OPDS Online Catalogs
        let mut opds_card = v_flex()
            .w_full()
            .rounded_lg()
            .bg(palette.surface)
            .border_1()
            .border_color(palette.border)
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::Globe).small().text_color(palette.muted))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("OPDS Online Catalogs"),
                            ),
                    )
                    .child(
                        Button::new("opds-toggle")
                            .xsmall()
                            .ghost()
                            .icon(if self.opds_expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .label(if self.opds_expanded { "Hide" } else { "Show" })
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.opds_expanded = !v.opds_expanded;
                                cx.notify();
                            })),
                    ),
            );

        if self.opds_expanded {
            let on_fetch = cx.listener(|view, _ev, _w, cx| {
                let url = view.opds_url_input.read(cx).value().to_string();
                if url.trim().is_empty() {
                    return;
                }
                view.opds_status = "Fetching OPDS catalog\u{2026}".into();
                cx.notify();
                let bg = cx.background_executor().clone();
                cx.spawn(async move |view, cx| {
                    let res = bg.spawn(async move { fetch_opds_feed(&url) }).await;
                    let _ = view.update(cx, |view, cx| {
                        view.opds_status = res.0;
                        view.opds_entries = res.1;
                        cx.notify();
                    });
                })
                .detach();
            });
            opds_card = opds_card.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Input::new(&self.opds_url_input).small().flex_1())
                    .child(
                        Button::new("fetchopds")
                            .small()
                            .outline()
                            .label("Fetch")
                            .on_click(on_fetch),
                    ),
            );
            if !self.opds_status.is_empty() {
                opds_card = opds_card.child(
                    div()
                        .text_xs()
                        .text_color(palette.muted)
                        .child(self.opds_status.clone()),
                );
            }
            for (opds_i, (title, href)) in self.opds_entries.clone().into_iter().enumerate() {
                let href2 = href.clone();
                let title_name = title.clone();
                let on_open_entry = cx.listener(move |view, _ev, window, cx| {
                    if href2.is_empty() {
                        return;
                    }
                    let href = href2.clone();
                    let title = title_name.clone();
                    view.opds_status = format!("Downloading '{}'\u{2026}", title);
                    cx.notify();
                    let clean_title = title
                        .chars()
                        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                        .collect::<String>();
                    let stem = if clean_title.is_empty() {
                        "opds_book".to_string()
                    } else {
                        clean_title
                    };
                    let url_ext = href
                        .split('?')
                        .next()
                        .unwrap_or(&href)
                        .rsplit('.')
                        .next()
                        .map(|e| e.to_ascii_lowercase())
                        .filter(|e| {
                            matches!(
                                e.as_str(),
                                "epub" | "pdf" | "mobi" | "azw3" | "fb2" | "cbz" | "txt"
                            )
                        })
                        .unwrap_or_else(|| "epub".to_string());
                    let bg = cx.background_executor().clone();
                    cx.spawn_in(window, async move |view, cx| {
                        let dl_res = bg
                            .spawn(async move {
                                let bytes = download_opds_book(&href)?;
                                let hash = simple_hash(&href);
                                let tmp =
                                    std::env::temp_dir().join(format!("{stem}_{hash}.{url_ext}"));
                                std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
                                Ok::<PathBuf, String>(tmp)
                            })
                            .await;
                        match dl_res {
                            Ok(tmp) => {
                                let _ = view.update_in(cx, |view, window, cx| {
                                    view.opds_status = format!("Opened '{}'", title);
                                    view.open_file(tmp, window, cx);
                                    cx.notify();
                                });
                            }
                            Err(e) => {
                                let _ = view.update(cx, |view, cx| {
                                    view.opds_status = format!("Download failed: {e}");
                                    cx.notify();
                                });
                            }
                        }
                    })
                    .detach();
                });
                opds_card = opds_card.child(
                    Button::new(format!("opds-{opds_i}-{:x}", simple_hash(&href)))
                        .small()
                        .ghost()
                        .icon(IconName::BookOpen)
                        .label(title)
                        .on_click(on_open_entry),
                );
            }
        }
        scroll_body = scroll_body.child(opds_card);

        let mut root = v_flex()
            .relative()
            .size_full()
            .bg(palette.bg)
            .text_color(palette.fg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if view
                    .library_search_input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
                    || view
                        .opds_url_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                {
                    return;
                }
                let q = view.library_search_input.read(cx).value().to_lowercase();
                let items = view.filtered_recent_books(&q);
                if items.is_empty() {
                    return;
                }
                let cur_ix = view
                    .library_selected_path
                    .as_deref()
                    .and_then(|p| items.iter().position(|r| r.path == p));
                match event.keystroke.key.to_ascii_lowercase().as_str() {
                    "arrowdown" | "down" | "arrowright" | "right" => {
                        let next = match cur_ix {
                            Some(i) => (i + 1).min(items.len() - 1),
                            None => 0,
                        };
                        view.library_selected_path = Some(items[next].path.clone());
                        cx.notify();
                    }
                    "arrowup" | "up" | "arrowleft" | "left" => {
                        let prev = match cur_ix {
                            Some(i) => i.saturating_sub(1),
                            None => 0,
                        };
                        view.library_selected_path = Some(items[prev].path.clone());
                        cx.notify();
                    }
                    " " | "space" => {
                        let target = cur_ix.unwrap_or(0);
                        view.library_selected_path = Some(items[target].path.clone());
                        view.open_quick_look(items[target].clone(), window, cx);
                    }
                    "enter" => {
                        let target = cur_ix.unwrap_or(0);
                        let book = items[target].clone();
                        if !view.missing_paths.contains(&book.path) {
                            view.open_file(PathBuf::from(book.path), window, cx);
                        } else {
                            view.open_quick_look(book, window, cx);
                        }
                    }
                    _ => {}
                }
            }))
            .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                view.handle_dropped_paths(paths, window, cx);
            }))
            .child(header)
            .child(
                div()
                    .id("library-scroll")
                    .flex_1()
                    .p_4()
                    .overflow_y_scrollbar()
                    .child(scroll_body),
            );

        if let Some(busy) = &self.busy_message {
            root = root.child(busy_toast(busy, palette));
        }

        root.into_any_element()
    }
}

fn book_context_menu(
    menu: gpui_kit::component::menu::PopupMenu,
    book: RecentBook,
    is_missing: bool,
    view: Entity<ReaderView>,
) -> gpui_kit::component::menu::PopupMenu {
    let p_open = book.path.clone();
    let b_ql = book.clone();
    let p_fav = book.path.clone();
    let p_st = book.path.clone();
    let p_rm = book.path.clone();
    let v_open = view.clone();
    let v_ql = view.clone();
    let v_fav = view.clone();
    let v_st = view.clone();
    let v_rm = view;

    let open_item = if is_missing {
        PopupMenuItem::new("Locate file\u{2026}")
            .icon(IconName::FolderOpen)
            .on_click(move |_, window, cx| {
                if let Some(new_path) = pick_ebook_file() {
                    let new_str = new_path.to_string_lossy().to_string();
                    v_open.update(cx, |v, cx| {
                        if relink_recent_book(&mut v.state, &p_open, new_str) {
                            v.save_state();
                            v.refresh_missing_paths(cx);
                            notify_simple(
                                window,
                                cx,
                                "Book Relinked",
                                format!("{}", new_path.display()),
                            );
                            cx.notify();
                        }
                    });
                }
            })
    } else {
        PopupMenuItem::new(if book.section > 0 { "Resume" } else { "Open" })
            .icon(IconName::BookOpen)
            .on_click(move |_, window, cx| {
                v_open.update(cx, |v, cx| v.open_file(PathBuf::from(&p_open), window, cx));
            })
    };

    menu.item(open_item)
        .item(
            PopupMenuItem::new("Quick Look")
                .icon(IconName::Eye)
                .on_click(move |_, window, cx| {
                    v_ql.update(cx, |v, cx| v.open_quick_look(b_ql.clone(), window, cx));
                }),
        )
        .item(
            PopupMenuItem::new(if book.favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            })
            .icon(if book.favorite {
                IconName::StarFill
            } else {
                IconName::Star
            })
            .on_click(move |_, _, cx| {
                v_fav.update(cx, |v, cx| v.toggle_favorite(p_fav.clone(), cx));
            }),
        )
        .item(
            PopupMenuItem::new("Cycle status")
                .icon(IconName::Check)
                .on_click(move |_, _, cx| {
                    v_st.update(cx, |v, cx| v.cycle_book_status(p_st.clone(), cx));
                }),
        )
        .item(PopupMenuItem::separator())
        .item(
            PopupMenuItem::new("Remove from library")
                .icon(IconName::Close)
                .danger()
                .on_click(move |_, _, cx| {
                    v_rm.update(cx, |v, cx| v.remove_recent(p_rm.clone(), cx));
                }),
        )
}
