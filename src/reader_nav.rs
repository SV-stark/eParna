use crate::ReaderView;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;

impl ReaderView {
    pub(crate) fn next(&mut self, cx: &mut Context<Self>) {
        if self.paginated_mode {
            let step = if self.two_page { 2 } else { 1 };
            if self.rtl_mode {
                if self.current_page >= step {
                    self.current_page -= step;
                    cx.notify();
                } else {
                    self.prev_section(cx);
                }
            } else if self.current_page + step < self.total_pages {
                self.current_page += step;
                cx.notify();
            } else {
                self.next_section(cx);
            }
            return;
        }
        if self.rtl_mode {
            self.prev_section(cx);
        } else {
            self.next_section(cx);
        }
    }

    pub(crate) fn prev(&mut self, cx: &mut Context<Self>) {
        if self.paginated_mode {
            let step = if self.two_page { 2 } else { 1 };
            if self.rtl_mode {
                if self.current_page + step < self.total_pages {
                    self.current_page += step;
                    cx.notify();
                } else {
                    self.next_section(cx);
                }
            } else if self.current_page >= step {
                self.current_page -= step;
                cx.notify();
            } else {
                self.prev_section(cx);
            }
            return;
        }
        if self.rtl_mode {
            self.next_section(cx);
        } else {
            self.prev_section(cx);
        }
    }

    pub(crate) fn page_down(&mut self, cx: &mut Context<Self>) {
        if self.paginated_mode {
            self.next(cx);
            return;
        }
        let max_y: f32 = self.scroll_handle.max_offset().y.into();
        let cur_y: f32 = (-self.scroll_handle.offset().y).into();
        if max_y > 1.0 && cur_y < max_y - 8.0 {
            let vh: f32 = self.scroll_handle.bounds().size.height.into();
            let step = (if vh > 100.0 { vh } else { 520.0 } * 0.88).max(120.0);
            let next_y = (cur_y + step).min(max_y);
            self.scroll_handle.set_offset(point(px(0.0), px(-next_y)));
            cx.notify();
        } else {
            self.next(cx);
        }
    }

    pub(crate) fn page_up(&mut self, cx: &mut Context<Self>) {
        if self.paginated_mode {
            self.prev(cx);
            return;
        }
        let cur_y: f32 = (-self.scroll_handle.offset().y).into();
        if cur_y > 8.0 {
            let vh: f32 = self.scroll_handle.bounds().size.height.into();
            let step = (if vh > 100.0 { vh } else { 520.0 } * 0.88).max(120.0);
            let prev_y = (cur_y - step).max(0.0);
            self.scroll_handle.set_offset(point(px(0.0), px(-prev_y)));
            cx.notify();
        } else {
            self.prev(cx);
        }
    }

    pub(crate) fn next_section(&mut self, cx: &mut Context<Self>) {
        if let Some(book) = &self.book
            && self.current + 1 < book.sections().len()
        {
            self.current += 1;
            self.active_toc_index = None;
            self.load_current(cx);
            cx.notify();
        }
    }

    pub(crate) fn prev_section(&mut self, cx: &mut Context<Self>) {
        if self.current > 0 {
            self.current -= 1;
            self.active_toc_index = None;
            self.load_current(cx);
            cx.notify();
        }
    }

    pub(crate) fn jump(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(book) = &self.book
            && idx < book.sections().len()
        {
            if idx != self.current {
                self.nav_history.push(self.current);
                if self.nav_history.len() > 50 {
                    self.nav_history.remove(0);
                }
            }
            self.current = idx;
            self.active_toc_index = None;
            self.load_current(cx);
            cx.notify();
        }
    }

    pub(crate) fn jump_back(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.nav_history.pop()
            && let Some(book) = &self.book
            && prev < book.sections().len()
        {
            self.current = prev;
            self.active_toc_index = None;
            self.load_current(cx);
            cx.notify();
        }
    }

    pub(crate) fn do_search(&mut self, cx: &mut Context<Self>) {
        let q = self.search_input.read(cx).value().to_string();
        if q.trim().is_empty() {
            return;
        }
        if let Some(book) = &self.book {
            self.active_search_query = q.clone();
            self.search_results = if self.search_regex {
                book.search_regex_limited(&q, Some(500)).unwrap_or_default()
            } else {
                let sensitivity = if self.search_case_sensitive {
                    ebook_rs::CaseSensitivity::Sensitive
                } else {
                    ebook_rs::CaseSensitivity::Insensitive
                };
                book.search_with_options(&q, sensitivity, Some(500))
            };
            if let Some(r) = self.search_results.first() {
                self.current = r.spine_index;
            }
            self.load_current(cx);
            cx.notify();
        }
    }

    pub(crate) fn toggle_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.book.is_none() {
            return;
        }
        if let Some(pos) = self.bookmarks.iter().position(|&i| i == self.current) {
            self.bookmarks.remove(pos);
        } else {
            self.bookmarks.push(self.current);
            self.bookmarks.sort();
        }
        if let Some(path) = &self.book_path {
            let key = path.to_string_lossy().to_string();
            self.state.bookmarks.insert(key, self.bookmarks.clone());
            self.save_state();
        }
        self.refresh_bookmark_state(window, cx);
        cx.notify();
    }

    pub(crate) fn refresh_bookmark_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let labels: Vec<String> = self
            .bookmarks
            .iter()
            .map(|&i| format!("Section {}", i + 1))
            .collect();
        if labels.is_empty() {
            self.bookmark_state = None;
        } else {
            let st = cx.new(|cx| SelectState::new(labels, None, window, cx));
            let sub = cx.subscribe(&st, |view, _state, event: &SelectEvent<_>, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(num) = label
                        .strip_prefix("Section ")
                        .and_then(|s| s.parse::<usize>().ok())
                {
                    view.jump(num - 1, cx);
                }
            });
            sub.detach();
            self.bookmark_state = Some(st);
        }
    }
}
