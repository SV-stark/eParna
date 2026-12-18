use crate::library::truncate;
use crate::models::{SidebarMode, href_to_index};
use crate::network::{fetch_translation, fetch_wikipedia_summary};
use crate::ui_helpers::*;
use crate::{ReaderView, notify_simple};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    IconName, Sizable,
    button::{Button, ButtonVariants},
    input::Input,
    select::Select,
};
use gpui_kit::*;

impl ReaderView {
    pub(crate) fn render_sidebar(
        &mut self,
        palette: ThemePalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let on_search = cx.listener(|view, _ev, _w, cx| view.do_search(cx));
        let on_add_note = cx.listener(|view, _ev, window, cx| view.add_annotation(window, cx));
        match self.sidebar_mode {
            SidebarMode::Contents => {
                let on_toc_search = cx.listener(|view, _, _, cx| {
                    let q = view.toc_search_input.read(cx).value().to_string();
                    if q.trim().is_empty() {
                        view.toc_matches.clear();
                    } else if let Some(book) = &view.book {
                        view.toc_matches = book
                            .search_toc(&q)
                            .into_iter()
                            .filter_map(|m| {
                                let idx = href_to_index(book, &m.full_path)
                                    .or_else(|| href_to_index(book, &m.href))?;
                                Some((m.label, m.breadcrumb, idx))
                            })
                            .collect();
                    }
                    cx.notify();
                });
                let mut v = v_flex().gap_2p5().p_2p5();
                v = v.child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(Input::new(&self.toc_search_input).small().flex_1())
                        .child(
                            Button::new("toc-find")
                                .small()
                                .outline()
                                .icon(IconName::Search)
                                .tooltip("Search table of contents")
                                .on_click(on_toc_search),
                        ),
                );
                if !self.toc_matches.is_empty() {
                    v = v.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.muted)
                            .child("Search matches"),
                    );
                    for (i, (label, breadcrumb, idx)) in self.toc_matches.iter().enumerate() {
                        let idx = *idx;
                        let mut item = v_flex().gap_0p5().child(
                            Button::new(format!("tm-{i}"))
                                .small()
                                .ghost()
                                .justify_start()
                                .label(label.clone())
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.current = idx;
                                    view.load_current(cx);
                                    cx.notify();
                                })),
                        );
                        if !breadcrumb.is_empty() {
                            item = item.child(
                                div()
                                    .pl_2()
                                    .text_xs()
                                    .text_color(palette.muted)
                                    .child(format!("in: {breadcrumb}")),
                            );
                        }
                        v = v.child(item);
                    }
                }
                if let Some(state) = &self.toc_state {
                    v = v.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.muted)
                            .child("Quick section"),
                    );
                    v = v.child(Select::new(state));
                }
                if !self.landmarks.is_empty() {
                    v = v.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.muted)
                            .child("Landmarks"),
                    );
                    let mut lm_list = v_flex().gap_1();
                    for (i, lm) in self.landmarks.iter().enumerate() {
                        let idx = lm.section_index;
                        let label = truncate(&lm.label, 30);
                        lm_list = lm_list.child(
                            Button::new(format!("lm_{i}"))
                                .small()
                                .ghost()
                                .justify_start()
                                .label(label)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.jump(idx, cx);
                                })),
                        );
                    }
                    v = v.child(lm_list);
                }
                if !self.toc_items.is_empty() {
                    v = v.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.muted)
                            .child("Chapters"),
                    );
                    let active_toc_i = self
                        .active_toc_index
                        .filter(|&ai| {
                            self.toc_items.get(ai).map(|t| t.section_index) == Some(self.current)
                        })
                        .or_else(|| {
                            self.toc_items
                                .iter()
                                .position(|item| item.section_index == self.current)
                        });
                    let mut chapter_list = v_flex().gap_0p5();
                    for (i, item) in self.toc_items.iter().enumerate() {
                        let idx = item.section_index;
                        let is_active = active_toc_i == Some(i);
                        let indent = (item.depth.min(4) as f32) * 14.0;
                        let max_chars = 32usize.saturating_sub(item.depth.min(4) * 2).max(16);
                        let display_label = if item.depth > 0 {
                            format!("\u{00b7} {}", truncate(&item.label, max_chars))
                        } else {
                            truncate(&item.label, max_chars)
                        };
                        let btn = Button::new(format!("toc_ch_{i}"))
                            .small()
                            .justify_start()
                            .label(display_label);
                        let btn = if is_active {
                            btn.outline()
                        } else {
                            btn.ghost()
                        };
                        chapter_list = chapter_list.child(div().pl(px(indent)).child(
                            btn.on_click(cx.listener(move |view, _, _, cx| {
                                view.jump(idx, cx);
                                view.active_toc_index = Some(i);
                                cx.notify();
                            })),
                        ));
                    }
                    v = v.child(chapter_list);
                } else if self.toc_matches.is_empty() && self.landmarks.is_empty() {
                    v = v.child(empty_state(
                        IconName::BookOpen,
                        "No table of contents",
                        "Use the quick section selector or arrow keys to navigate.",
                        palette,
                    ));
                }
                v
            }
            SidebarMode::Bookmarks => {
                let mut v = v_flex().gap_2p5().p_2p5();
                let is_bm = self.bookmarks.contains(&self.current);
                v = v.child(
                    Button::new("bm_toggle_sb")
                        .small()
                        .outline()
                        .icon(if is_bm {
                            IconName::StarFill
                        } else {
                            IconName::Star
                        })
                        .label(if is_bm {
                            "Remove current section"
                        } else {
                            "Bookmark current section"
                        })
                        .on_click(
                            cx.listener(|view, _ev, window, cx| view.toggle_bookmark(window, cx)),
                        ),
                );
                if self.bookmarks.is_empty() {
                    v = v.child(empty_state(
                        IconName::Star,
                        "No bookmarks yet",
                        "Press Ctrl+B or click above to bookmark this section.",
                        palette,
                    ));
                } else {
                    for &sec in &self.bookmarks {
                        let sec_idx = sec;
                        let is_current = sec_idx == self.current;
                        let label = if let Some(item) = self
                            .toc_items
                            .iter()
                            .find(|item| item.section_index == sec_idx)
                        {
                            format!("Sec {}: {}", sec_idx + 1, truncate(item.label.trim(), 22))
                        } else {
                            format!("Section {}", sec_idx + 1)
                        };
                        let on_del_bm = cx.listener(move |view, _, window, cx| {
                            if let Some(pos) = view.bookmarks.iter().position(|&i| i == sec_idx) {
                                view.bookmarks.remove(pos);
                                if let Some(path) = &view.book_path {
                                    let key = path.to_string_lossy().to_string();
                                    view.state.bookmarks.insert(key, view.bookmarks.clone());
                                    view.save_state();
                                }
                                view.refresh_bookmark_state(window, cx);
                                cx.notify();
                            }
                        });
                        v = v.child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child({
                                    let btn = Button::new(format!("bmlink_{sec_idx}"))
                                        .small()
                                        .flex_1()
                                        .justify_start()
                                        .label(label);
                                    let btn = if is_current {
                                        btn.outline()
                                    } else {
                                        btn.ghost()
                                    };
                                    btn.on_click(cx.listener(move |view, _, _, cx| {
                                        view.jump(sec_idx, cx);
                                    }))
                                })
                                .child(
                                    Button::new(format!("bmdel_{sec_idx}"))
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Close)
                                        .tooltip("Remove bookmark")
                                        .on_click(on_del_bm),
                                ),
                        );
                    }
                }
                v
            }
            SidebarMode::Annotations => {
                let mut v = v_flex().gap_2p5().p_2p5();
                v = v.child(Input::new(&self.annotation_input).small());
                let on_copy_md =
                    cx.listener(|view, _ev, window, cx| view.copy_annotations_markdown(window, cx));
                let on_export_file =
                    cx.listener(|view, _ev, window, cx| view.export_annotations(window, cx));
                let on_export_w3c = cx
                    .listener(|view, _ev, window, cx| view.export_annotations_w3c_json(window, cx));
                v = v.child(
                    h_flex()
                        .gap_1()
                        .flex_wrap()
                        .child(
                            Button::new("addnote")
                                .small()
                                .outline()
                                .label("Add note")
                                .on_click(on_add_note),
                        )
                        .child(
                            Button::new("copymd")
                                .xsmall()
                                .ghost()
                                .icon(IconName::Copy)
                                .label("MD")
                                .tooltip("Copy annotations as Markdown")
                                .on_click(on_copy_md),
                        )
                        .child(
                            Button::new("exportmd")
                                .xsmall()
                                .ghost()
                                .label("Export\u{2026}")
                                .on_click(on_export_file),
                        )
                        .child(
                            Button::new("exportw3c")
                                .xsmall()
                                .ghost()
                                .label("W3C")
                                .tooltip("Export W3C Web Annotation JSON-LD")
                                .on_click(on_export_w3c),
                        ),
                );
                let mut color_row = h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().text_color(palette.muted).child("Color:"));
                for color_name in ["yellow", "green", "blue", "pink", "purple"] {
                    let c = color_name.to_string();
                    let selected = self.highlight_color == color_name;
                    let on_dot = cx.listener(move |v, _, _, cx| {
                        v.highlight_color = c.clone();
                        cx.notify();
                    });
                    color_row = color_row.child(highlight_dot(
                        format!("col-{color_name}"),
                        color_name,
                        selected,
                        palette.fg,
                        on_dot,
                        window,
                        cx,
                    ));
                }
                v = v.child(color_row);
                if self.annotations.is_empty() {
                    v = v.child(empty_state(
                        IconName::FileText,
                        "No notes or highlights",
                        "Select text in the book to highlight or add a note above.",
                        palette,
                    ));
                } else {
                    for (i, a) in self.annotations.iter().enumerate() {
                        let sec = a.section;
                        let summary = a.summary();
                        let swatch = highlight_swatch_color(&a.color);
                        let kind_label = if a.is_highlight() {
                            "Highlight"
                        } else {
                            "Note"
                        };
                        let on_remove = cx.listener(move |view, _ev, _w, cx| {
                            view.annotations.remove(i);
                            if let Some(path) = &view.book_path {
                                let key = path.to_string_lossy().to_string();
                                view.state.annotations.insert(key, view.annotations.clone());
                                view.save_state();
                            }
                            view.load_current(cx);
                            cx.notify();
                        });
                        v = v.child(
                            v_flex()
                                .w_full()
                                .p_2()
                                .gap_1()
                                .rounded_md()
                                .bg(palette.bg)
                                .border_1()
                                .border_color(palette.border)
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .w(px(8.0))
                                                        .h(px(8.0))
                                                        .rounded_full()
                                                        .bg(swatch),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(palette.muted)
                                                        .child(format!(
                                                            "Sec {} \u{00b7} {kind_label}",
                                                            sec + 1
                                                        )),
                                                ),
                                        )
                                        .child(
                                            Button::new(format!("delann{}", i))
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::Close)
                                                .tooltip("Remove")
                                                .on_click(on_remove),
                                        ),
                                )
                                .child(
                                    Button::new(format!("ann{}", i))
                                        .small()
                                        .ghost()
                                        .justify_start()
                                        .label(summary)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.current = sec;
                                            view.load_current(cx);
                                            cx.notify();
                                        })),
                                ),
                        );
                    }
                }
                v
            }
            SidebarMode::Search => {
                let mut v = v_flex().gap_2p5().p_2p5();
                v = v.child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(Input::new(&self.search_input).small().flex_1())
                        .child(
                            Button::new("dosearch")
                                .small()
                                .outline()
                                .icon(IconName::Search)
                                .on_click(on_search),
                        ),
                );
                let on_toggle_regex = cx.listener(|view, _, _, cx| {
                    view.search_regex = !view.search_regex;
                    cx.notify();
                });
                let on_toggle_case = cx.listener(|view, _, _, cx| {
                    view.search_case_sensitive = !view.search_case_sensitive;
                    cx.notify();
                });
                let mut search_bar = h_flex()
                    .gap_1p5()
                    .flex_wrap()
                    .items_center()
                    .child({
                        let b = Button::new("toggleregex")
                            .xsmall()
                            .label(if self.search_regex {
                                "Regex: on"
                            } else {
                                "Regex: off"
                            })
                            .tooltip("Toggle regular expression search");
                        if self.search_regex {
                            b.outline()
                        } else {
                            b.ghost()
                        }
                        .on_click(on_toggle_regex)
                    })
                    .child({
                        let b = Button::new("togglecase")
                            .xsmall()
                            .icon(IconName::CaseSensitive)
                            .label(if self.search_case_sensitive {
                                "Match case"
                            } else {
                                "Case"
                            })
                            .tooltip("Toggle case-sensitive search");
                        if self.search_case_sensitive {
                            b.outline()
                        } else {
                            b.ghost()
                        }
                        .on_click(on_toggle_case)
                    });
                if !self.search_results.is_empty() {
                    search_bar = search_bar.child(
                        Button::new("exportsearchjson")
                            .xsmall()
                            .ghost()
                            .label("Export JSON")
                            .on_click(cx.listener(|view, _ev, window, cx| {
                                view.export_search_results_json(window, cx)
                            })),
                    );
                }
                v = v.child(search_bar);
                if self.search_results.is_empty() {
                    v = v.child(empty_state(
                        IconName::Search,
                        "Search this book",
                        "Enter a word or phrase above to jump straight to matching passages.",
                        palette,
                    ));
                } else {
                    for (i, r) in self.search_results.iter().take(50).enumerate() {
                        let sec = r.spine_index;
                        let snippet = r.snippet.clone();
                        v = v.child(
                            Button::new(format!("sr{}", i))
                                .small()
                                .ghost()
                                .justify_start()
                                .label(format!("Sec {}: {}", sec + 1, snippet))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.current = sec;
                                    view.load_current(cx);
                                    cx.notify();
                                })),
                        );
                    }
                }
                v
            }
            SidebarMode::Footnotes => {
                let mut v = v_flex().gap_2p5().p_2p5();
                if self.cached_footnotes.is_empty() {
                    v = v.child(empty_state(
                        IconName::Info,
                        "No footnotes in section",
                        "Footnotes and cross-file endnotes in the active section appear here.",
                        palette,
                    ));
                } else {
                    for (i, f) in self.cached_footnotes.iter().enumerate() {
                        let text = if f.plain_text.trim().is_empty() {
                            f.html_content.clone()
                        } else {
                            f.plain_text.clone()
                        };
                        let text_clone = text.clone();
                        let label = f.label.clone();
                        v = v.child(
                            Button::new(format!("fn{}", i))
                                .small()
                                .ghost()
                                .justify_start()
                                .label(format!("{}: {}", label, text))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.show_modal(
                                        &format!("Footnote {label}"),
                                        text_clone.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        );
                    }
                }
                v
            }
            SidebarMode::Dictionary => {
                let mut v = v_flex().gap_2p5().p_2p5();
                v = v.child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.muted)
                                .child(if !self.dict_registry.is_empty() {
                                    format!(
                                        "Dict: {}",
                                        if self.stardict_name.is_empty() {
                                            "Loaded".to_string()
                                        } else {
                                            self.stardict_name.clone()
                                        }
                                    )
                                } else {
                                    "Online + Offline Dict".into()
                                }),
                        )
                        .child(
                            Button::new("load_stardict")
                                .xsmall()
                                .outline()
                                .label("Load dict\u{2026}")
                                .tooltip("Load StarDict (.ifo), FreeDict TEI (.tei, .xml), or inspect MDict (.mdx)")
                                .on_click(cx.listener(|view, _, window, cx| {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .add_filter("Dictionaries", &["ifo", "tei", "xml", "mdx"])
                                        .pick_file()
                                    {
                                        let ext = path
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .unwrap_or("")
                                            .to_ascii_lowercase();
                                        let stem = path
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("dict")
                                            .to_string();
                                        if ext == "mdx" {
                                            match std::fs::read(&path)
                                                .map_err(|e| e.to_string())
                                                .and_then(|bytes| {
                                                    ebook_rs::MDictProvider::parse_header(&bytes)
                                                        .map_err(|e| e.to_string())
                                                }) {
                                                Ok(hdr) => {
                                                    view.dictionary_result = format!(
                                                        "MDict Header: {}\nEncoding: {} (Engine {})\n{}",
                                                        hdr.title,
                                                        hdr.encoding,
                                                        hdr.engine_version,
                                                        hdr.description
                                                    );
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "MDict Header",
                                                        format!("Inspected {}", hdr.title),
                                                    );
                                                }
                                                Err(e) => {
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "MDict read failed",
                                                        e,
                                                    );
                                                }
                                            }
                                        } else if ext == "tei" || ext == "xml" {
                                            match ebook_rs::FreeDictProvider::from_file(&path) {
                                                Ok(provider) => {
                                                    view.dict_registry.register(provider);
                                                    view.stardict_name = stem.clone();
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "Dictionary loaded",
                                                        format!("Loaded FreeDict {stem}"),
                                                    );
                                                }
                                                Err(e) => {
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "Dict load failed",
                                                        e.to_string(),
                                                    );
                                                }
                                            }
                                        } else if let Some(parent) = path.parent() {
                                            match ebook_rs::StarDictProvider::from_dir(parent, &stem) {
                                                Ok(provider) => {
                                                    view.dict_registry.register(provider);
                                                    view.stardict_name = stem.clone();
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "Dictionary loaded",
                                                        format!("Loaded StarDict {stem}"),
                                                    );
                                                }
                                                Err(e) => {
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "Dict load failed",
                                                        e.to_string(),
                                                    );
                                                }
                                            }
                                        }
                                        cx.notify();
                                    }
                                })),
                        ),
                );
                v = v.child(Input::new(&self.dictionary_input).small());
                if !self.dict_registry.is_empty() {
                    let prefix = self.dictionary_input.read(cx).value().trim().to_string();
                    if prefix.chars().count() >= 2 {
                        let suggestions = self.dict_registry.suggest_all(&prefix, 6);
                        if !suggestions.is_empty() {
                            let mut row = h_flex().gap_1().flex_wrap();
                            for (si, sug) in suggestions.into_iter().enumerate() {
                                let sug_c = sug.clone();
                                row = row.child(
                                    Button::new(("dict-sug", si))
                                        .xsmall()
                                        .ghost()
                                        .label(sug)
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.dictionary_input.update(cx, |s, cx| {
                                                s.set_value(sug_c.clone(), window, cx);
                                            });
                                            view.lookup_word(&sug_c, cx);
                                        })),
                                );
                            }
                            v = v.child(row);
                        }
                    }
                }
                let on_lookup = cx.listener(|view, _ev, _w, cx| {
                    let word = view.dictionary_input.read(cx).value().to_string();
                    view.lookup_word(&word, cx);
                });
                let on_lookup_sel = cx.listener(|view, _ev, window, cx| {
                    let word = Self::selected_text(window, cx);
                    if word.trim().is_empty() {
                        view.dictionary_result = "Select a word first".into();
                        cx.notify();
                        return;
                    }
                    view.dictionary_input.update(cx, |s, cx| {
                        s.set_value(word.clone(), window, cx);
                    });
                    view.lookup_word(word.trim(), cx);
                });
                let on_wiki = cx.listener(|view, _ev, _w, cx| {
                    let word = view.dictionary_input.read(cx).value().to_string();
                    let word = word.trim().to_string();
                    if word.is_empty() {
                        return;
                    }
                    view.dictionary_result =
                        format!("Searching Wikipedia for \u{201c}{}\u{201d}\u{2026}", word);
                    cx.notify();
                    let bg = cx.background_executor().clone();
                    cx.spawn(async move |view, cx| {
                        let res = bg
                            .spawn(async move { fetch_wikipedia_summary(&word) })
                            .await;
                        let _ = view.update(cx, |view, cx| {
                            view.dictionary_result = res;
                            cx.notify();
                        });
                    })
                    .detach();
                });
                let on_translate = cx.listener(|view, _ev, _w, cx| {
                    let text = view.dictionary_input.read(cx).value().to_string();
                    let text = text.trim().to_string();
                    if text.is_empty() {
                        return;
                    }
                    view.dictionary_result =
                        format!("Translating \u{201c}{}\u{201d}\u{2026}", text);
                    cx.notify();
                    let bg = cx.background_executor().clone();
                    cx.spawn(async move |view, cx| {
                        let res = bg.spawn(async move { fetch_translation(&text) }).await;
                        let _ = view.update(cx, |view, cx| {
                            view.dictionary_result = res;
                            cx.notify();
                        });
                    })
                    .detach();
                });
                v = v.child(
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
                        .child(
                            Button::new("lookup")
                                .small()
                                .outline()
                                .label("Lookup")
                                .on_click(on_lookup),
                        )
                        .child(
                            Button::new("lookup-sel")
                                .xsmall()
                                .ghost()
                                .label("From selection")
                                .on_click(on_lookup_sel),
                        )
                        .child(
                            Button::new("wiki")
                                .xsmall()
                                .ghost()
                                .label("Wikipedia")
                                .on_click(on_wiki),
                        )
                        .child(
                            Button::new("translate")
                                .xsmall()
                                .ghost()
                                .label("Translate")
                                .on_click(on_translate),
                        ),
                );
                if self.dictionary_result.is_empty() {
                    v = v.child(empty_state(
                        IconName::Globe,
                        "Look up any word",
                        "Type a word or select text in the book to define, search Wikipedia, or translate.",
                        palette,
                    ));
                } else {
                    v = v.child(
                        div()
                            .p_2p5()
                            .rounded_md()
                            .bg(palette.bg)
                            .border_1()
                            .border_color(palette.border)
                            .text_xs()
                            .child(self.dictionary_result.clone()),
                    );
                }
                v
            }
        }
    }
}
