use crate::ReaderView;
use crate::library::truncate;
use gpui_kit::*;

#[derive(Clone)]
pub(crate) enum CpEntry {
    Jump(usize),
    TocJump(usize, usize),
    Theme(String),
    Action(&'static str),
}

impl ReaderView {
    pub(crate) fn command_palette_entries(&self, cp_q: &str) -> Vec<(String, String, CpEntry)> {
        let cp_q = cp_q.trim().to_ascii_lowercase();
        let cp_q = cp_q.as_str();
        let mut out = Vec::new();
        if let Some(book) = &self.book {
            let total = book.sections().len();
            if total > 0 {
                if cp_q.ends_with('%') {
                    if let Ok(pct) = cp_q.trim_end_matches('%').trim().parse::<f32>()
                        && pct.is_finite()
                    {
                        let pct = pct.clamp(0.0, 100.0);
                        let idx = ((pct / 100.0) * (total - 1) as f32).round() as usize;
                        out.push((
                            "cp-jump-pct".into(),
                            format!("Go to {pct:.0}% (section {})", idx + 1),
                            CpEntry::Jump(idx),
                        ));
                    }
                } else if let Ok(n) = cp_q.parse::<usize>()
                    && n >= 1
                    && n <= total
                {
                    out.push((
                        "cp-jump-sec".into(),
                        format!("Go to section {n} of {total}"),
                        CpEntry::Jump(n - 1),
                    ));
                }
            }
        }
        let max_total = 14usize;
        let is_empty = cp_q.is_empty();
        let lm_cap = if is_empty { 3 } else { max_total };
        let toc_cap = if is_empty { 4 } else { max_total };
        let theme_cap = if is_empty { 3 } else { max_total };
        let mut lm_added = 0usize;
        for (i, lm) in self.landmarks.iter().enumerate() {
            if out.len() >= max_total || lm_added >= lm_cap {
                break;
            }
            if is_empty || lm.label.to_ascii_lowercase().contains(cp_q) {
                out.push((
                    format!("cp-lm-{i}"),
                    format!("Landmark: {}", truncate(&lm.label, 48)),
                    CpEntry::Jump(lm.section_index),
                ));
                lm_added += 1;
            }
        }
        let mut toc_added = 0usize;
        for (i, item) in self.toc_items.iter().enumerate() {
            if out.len() >= max_total || toc_added >= toc_cap {
                break;
            }
            if is_empty || item.label.to_ascii_lowercase().contains(cp_q) {
                out.push((
                    format!("cp-toc-{i}"),
                    format!("Chapter: {}", truncate(&item.label, 48)),
                    CpEntry::TocJump(i, item.section_index),
                ));
                toc_added += 1;
            }
        }
        let mut theme_added = 0usize;
        for t in [
            "Light",
            "Sepia",
            "Dark",
            "OLED Black",
            "Nord",
            "Solarized",
            "Solarized Dark",
            "E-Ink",
        ] {
            if out.len() >= max_total || theme_added >= theme_cap {
                break;
            }
            if is_empty || format!("theme {t}").to_ascii_lowercase().contains(cp_q) {
                out.push((
                    format!("cp-th-{t}"),
                    format!("Theme: {t}"),
                    CpEntry::Theme(t.to_string()),
                ));
                theme_added += 1;
            }
        }
        let actions: &[(&str, &str)] = &[
            ("zen", "Action: Toggle Zen mode"),
            ("twopage", "Action: Toggle two-page spread"),
            ("split", "Action: Toggle split-pane comparison"),
            ("tts", "Action: Toggle read aloud"),
            ("info", "Action: Book info & analytics"),
            ("citations", "Action: Academic citations"),
            ("validate", "Action: Validate EPUB"),
            ("optimize", "Action: Optimize EPUB 3"),
            ("export", "Action: Export book\u{2026}"),
            ("library", "Action: Back to library"),
        ];
        for &(act_id, act_label) in actions {
            if out.len() >= max_total {
                break;
            }
            if is_empty || act_label.to_ascii_lowercase().contains(cp_q) {
                out.push((
                    format!("cp-act-{act_id}"),
                    act_label.to_string(),
                    CpEntry::Action(act_id),
                ));
            }
        }
        out
    }

    pub(crate) fn execute_cp_entry(
        &mut self,
        entry: CpEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command_palette_open = false;
        self.command_palette_selected = 0;
        match entry {
            CpEntry::Jump(idx) => self.jump(idx, cx),
            CpEntry::TocJump(toc_idx, idx) => {
                self.active_toc_index = Some(toc_idx);
                self.jump(idx, cx);
            }
            CpEntry::Theme(name) => self.set_theme(&name, cx),
            CpEntry::Action(act_id) => match act_id {
                "zen" => self.toggle_zen_mode(cx),
                "twopage" => self.toggle_two_page(cx),
                "split" => self.toggle_split_pane(cx),
                "tts" => self.toggle_tts(window, cx),
                "info" => {
                    if let Some(body) = self.book_info_body() {
                        self.show_modal("Book info", body, window, cx);
                    }
                }
                "citations" => {
                    if let Some(body) = self.citations_body() {
                        self.show_modal("Citations (BibTeX, APA, MLA, Chicago)", body, window, cx);
                    }
                }
                "validate" => {
                    if let Some(body) = self.validation_body() {
                        self.show_modal("Validation", body, window, cx);
                    }
                }
                "optimize" => self.optimize_epub(window, cx),
                "export" => self.open_export_dialog(window, cx),
                "library" => {
                    window.set_window_title("eParna");
                    self.go_library(cx);
                }
                _ => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ui_helpers::{collect_font_families, empty_state, theme_palette_for};
    use gpui_kit::base::v_flex;
    use gpui_kit::component::searchable_list::SearchableListDelegate as _;
    use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
    use gpui_kit::component::{IconName, Sizable};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, Window,
    };

    struct FontPickerTestView {
        selected_font: String,
        font_state: Entity<SelectState<SearchableVec<String>>>,
    }

    impl Render for FontPickerTestView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let palette = theme_palette_for("Light", "", "");
            v_flex()
                .p_2()
                .gap_2()
                .child(Select::new(&self.font_state).xsmall())
                .child(empty_state(
                    IconName::BookOpen,
                    "No books",
                    "Open an EPUB to begin",
                    palette,
                ))
        }
    }

    #[gpui_kit::test]
    async fn test_font_picker_and_empty_state_headless(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (view, window) = cx.add_window_view(|window, cx| {
            let items = collect_font_families(cx);
            assert!(items.items_count(0) >= 4);
            let font_state = cx.new(|cx| {
                let mut s = SelectState::new(items, None, window, cx).searchable(true);
                s.set_selected_value(&"sans-serif".to_string(), window, cx);
                s
            });
            cx.subscribe(
                &font_state,
                |this: &mut FontPickerTestView,
                 _state,
                 ev: &SelectEvent<SearchableVec<String>>,
                 cx| {
                    if let SelectEvent::Confirm(Some(font)) = ev {
                        this.selected_font = font.clone();
                        cx.notify();
                    }
                },
            )
            .detach();
            FontPickerTestView {
                selected_font: "sans-serif".to_string(),
                font_state,
            }
        });

        window.update(|window, cx| {
            window.render_frame(cx);
            let state = view.read(cx).font_state.clone();
            state.update(cx, |s, cx| {
                s.set_selected_value(&"serif".to_string(), window, cx);
                cx.emit(SelectEvent::Confirm(Some("serif".to_string())));
            });
            window.render_frame(cx);
        });

        view.read_with(cx, |this, _| {
            assert_eq!(this.selected_font, "serif");
        });
    }
}
