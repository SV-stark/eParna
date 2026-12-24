use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub fn default_reading_status() -> String {
    "reading".into()
}

pub fn default_highlight_color() -> String {
    "yellow".into()
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct RecentBook {
    pub path: String,
    pub title: String,
    pub section: usize,
    pub opened: String,
    #[serde(default)]
    pub favorite: bool,
    /// Reading status: "reading", "want", "finished"
    #[serde(default = "default_reading_status")]
    pub status: String,
    /// SHA-256 content hash from `Book::fingerprint()`, used to dedupe the library.
    #[serde(default)]
    pub content_hash: String,
    /// Readium CFI of the last read position, so resuming survives a re-parse.
    #[serde(default)]
    pub cfi: String,
    /// Denormalised from the book on open so the library grid can render
    /// without re-parsing every file.
    #[serde(default)]
    pub author: String,
    /// Lowercased file extension, shown as a badge.
    #[serde(default)]
    pub format: String,
    /// Total spine sections, for the per-book progress indicator.
    #[serde(default)]
    pub total: usize,
    /// Path to a cached cover image (for library thumbnails).
    #[serde(default)]
    pub cover: String,
    /// Accumulated reading time in seconds for this book.
    #[serde(default)]
    pub reading_time_secs: u64,
    /// Normalized in-section vertical scroll position (0.0..=1.0).
    #[serde(default)]
    pub scroll_fraction: f32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Annotation {
    pub section: usize,
    /// For a note this is the note text; for a highlight it is empty.
    pub note: String,
    /// The passage the highlight covers (or that a note refers to).
    #[serde(default)]
    pub quote: String,
    /// "note" or "highlight". Older state files have no kind, so treat an
    /// empty value with a quote as a highlight and otherwise as a note.
    #[serde(default)]
    pub kind: String,
    pub created: String,
    /// Highlight color: "yellow", "green", "blue", "pink", "purple"
    #[serde(default = "default_highlight_color")]
    pub color: String,
    /// Annotation style: "highlight", "underline", or "squiggly".
    #[serde(default)]
    pub style: String,
    /// Exact block index within the rendered section (for range-anchored highlights).
    #[serde(default)]
    pub block_index: Option<usize>,
    /// Exact UTF-8 byte range within `block_index` (for range-anchored highlights).
    #[serde(default)]
    pub char_range: Option<(usize, usize)>,
}

impl Default for Annotation {
    fn default() -> Self {
        Self {
            section: 0,
            note: String::new(),
            quote: String::new(),
            kind: "highlight".into(),
            created: String::new(),
            color: "yellow".into(),
            style: "highlight".into(),
            block_index: None,
            char_range: None,
        }
    }
}

impl Annotation {
    pub fn effective_style(&self) -> &str {
        match self.style.as_str() {
            "underline" => "underline",
            "squiggly" => "squiggly",
            _ => "highlight",
        }
    }

    pub fn is_highlight(&self) -> bool {
        match self.kind.as_str() {
            "highlight" => true,
            "note" => false,
            // Legacy entries: a non-empty quote means it was a highlight.
            _ => !self.quote.is_empty(),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn highlight_style(&self) -> &'static str {
        match self.color.as_str() {
            "green" => {
                "background-color: rgba(76, 175, 80, 0.40); border-radius: 2px; padding: 0 2px;"
            }
            "blue" => {
                "background-color: rgba(33, 150, 243, 0.35); border-radius: 2px; padding: 0 2px;"
            }
            "pink" => {
                "background-color: rgba(233, 30, 99, 0.35); border-radius: 2px; padding: 0 2px;"
            }
            "purple" => {
                "background-color: rgba(156, 39, 176, 0.35); border-radius: 2px; padding: 0 2px;"
            }
            _ => "background-color: rgba(255, 235, 59, 0.45); border-radius: 2px; padding: 0 2px;",
        }
    }

    pub fn color_badge(&self) -> &'static str {
        match self.color.as_str() {
            "green" => "[G]",
            "blue" => "[B]",
            "pink" => "[P]",
            "purple" => "[V]",
            _ => "[Y]",
        }
    }

    /// Short human label for the sidebar.
    pub fn summary(&self) -> String {
        if self.is_highlight() {
            let q: String = self.quote.chars().take(60).collect();
            let badge = self.color_badge();
            if self.note.is_empty() {
                format!("{badge} “{}”", q)
            } else {
                format!(
                    "{badge} “{}” — {}",
                    q,
                    self.note.chars().take(40).collect::<String>()
                )
            }
        } else {
            self.note.chars().take(60).collect()
        }
    }
}

fn default_view_mode() -> String {
    "grid".into()
}

pub fn default_text_align() -> String {
    "Default".into()
}

fn default_wpm() -> u32 {
    220
}

fn default_sidebar_width() -> f32 {
    260.0
}

fn default_daily_goal_mins() -> u32 {
    30
}

fn default_continuous_scroll() -> bool {
    true
}

fn default_auto_scroll_speed() -> f32 {
    40.0
}

/// Per-book display overrides saved when the user pins settings to a specific title.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookDisplayOverride {
    pub font_size: f32,
    pub line_height: f32,
    pub margin: f32,
    pub max_width: f32,
    pub rtl_mode: bool,
    pub paginated_mode: bool,
    pub two_page: bool,
}

/// Aggregated reading statistics across the library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadingStats {
    pub total_books: usize,
    pub reading_count: usize,
    pub finished_count: usize,
    pub want_count: usize,
    pub total_reading_secs: u64,
    pub total_annotations: usize,
    pub total_bookmarks: usize,
    pub daily_goal_mins: u32,
    pub top_books: Vec<(String, u64, u32)>, // (title, secs, pct)
}

pub fn compute_reading_stats(state: &PersistedState) -> ReadingStats {
    let total_books = state.recent.len();
    let finished_count = state
        .recent
        .iter()
        .filter(|r| r.status == "finished" || (r.total > 0 && r.section + 1 >= r.total))
        .count();
    let want_count = state.recent.iter().filter(|r| r.status == "want").count();
    let reading_count = total_books.saturating_sub(finished_count + want_count);
    let total_annotations = state.annotations.values().map(Vec::len).sum();
    let total_bookmarks = state.bookmarks.values().map(Vec::len).sum();
    let mut top_books: Vec<(String, u64, u32)> = state
        .recent
        .iter()
        .filter(|r| r.reading_time_secs > 0)
        .map(|r| {
            let title = if r.title.trim().is_empty() {
                r.path.clone()
            } else {
                r.title.clone()
            };
            let pct = if r.total > 0 {
                (((r.section.saturating_add(1)) as f32 / r.total as f32) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u32
            } else {
                0
            };
            (title, r.reading_time_secs, pct)
        })
        .collect();
    top_books.sort_by_key(|a| std::cmp::Reverse(a.1));
    top_books.truncate(5);
    ReadingStats {
        total_books,
        reading_count,
        finished_count,
        want_count,
        total_reading_secs: state.total_reading_secs,
        total_annotations,
        total_bookmarks,
        daily_goal_mins: state.daily_goal_mins.max(5),
        top_books,
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    pub recent: Vec<RecentBook>,
    pub annotations: HashMap<String, Vec<Annotation>>,
    /// Bookmarked spine sections per book path.
    #[serde(default)]
    pub bookmarks: HashMap<String, Vec<usize>>,
    pub font_size: f32,
    pub line_height: f32,
    pub margin: f32,
    pub max_width: f32,
    pub justify: bool,
    #[serde(default = "default_text_align")]
    pub text_align: String,
    pub font_family: String,
    pub two_page: bool,
    pub theme: String,
    pub dark: bool,
    pub custom_bg: String,
    pub custom_fg: String,
    /// Estimated reading speed in Words Per Minute.
    #[serde(default = "default_wpm")]
    pub wpm: u32,
    /// Lifetime reading time across all books in seconds.
    #[serde(default)]
    pub total_reading_secs: u64,
    /// Library folders watched/scanned for ebooks.
    #[serde(default)]
    pub library_folders: Vec<String>,
    /// Library view presentation: "grid" or "list".
    #[serde(default = "default_view_mode")]
    pub library_view_mode: String,
    /// Whether the reader sidebar was left open.
    #[serde(default)]
    pub sidebar_open: bool,
    /// Persisted reader sidebar width in logical pixels.
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    /// Whether Bionic Reading bold-prefix emphasis is enabled.
    #[serde(default)]
    pub bionic_reading: bool,
    /// Whether true viewport pagination mode is enabled.
    #[serde(default)]
    pub paginated_mode: bool,
    /// Whether automatic soft hyphenation is enabled.
    #[serde(default)]
    pub hyphenation: bool,
    /// Daily reading goal in minutes.
    #[serde(default = "default_daily_goal_mins")]
    pub daily_goal_mins: u32,
    /// Automatically cross chapter boundaries when scrolling past top/bottom.
    #[serde(default = "default_continuous_scroll")]
    pub continuous_scroll: bool,
    /// Auto-scroll speed in logical pixels per second.
    #[serde(default = "default_auto_scroll_speed")]
    pub auto_scroll_speed: f32,
    /// Preferred OS TTS voice name (empty = system default).
    #[serde(default)]
    pub tts_voice_name: String,
    /// Per-book display overrides keyed by book path.
    #[serde(default)]
    pub per_book_overrides: HashMap<String, BookDisplayOverride>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            annotations: HashMap::new(),
            bookmarks: HashMap::new(),
            font_size: 16.0,
            line_height: 1.6,
            margin: 24.0,
            max_width: 720.0,
            justify: false,
            text_align: "Default".into(),
            font_family: "sans-serif".into(),
            two_page: false,
            theme: "Light".into(),
            dark: false,
            custom_bg: "#ffffff".into(),
            custom_fg: "#202020".into(),
            wpm: 220,
            total_reading_secs: 0,
            library_folders: Vec::new(),
            library_view_mode: "grid".into(),
            sidebar_open: false,
            sidebar_width: 260.0,
            bionic_reading: false,
            paginated_mode: false,
            hyphenation: false,
            daily_goal_mins: 30,
            continuous_scroll: true,
            auto_scroll_speed: 40.0,
            tts_voice_name: String::new(),
            per_book_overrides: HashMap::new(),
        }
    }
}

/// Relink a missing recent book to a new path on disk, migrating and merging
/// its annotations and bookmarks.
pub fn relink_recent_book(state: &mut PersistedState, old_path: &str, new_path: String) -> bool {
    let Some(entry) = state.recent.iter_mut().find(|r| r.path == old_path) else {
        return false;
    };
    entry.path = new_path.clone();
    if old_path != new_path {
        if let Some(anns) = state.annotations.remove(old_path) {
            state
                .annotations
                .entry(new_path.clone())
                .or_default()
                .extend(anns);
        }
        if let Some(bms) = state.bookmarks.remove(old_path) {
            let target = state.bookmarks.entry(new_path).or_default();
            for b in bms {
                if !target.contains(&b) {
                    target.push(b);
                }
            }
            target.sort_unstable();
        }
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarMode {
    #[default]
    Contents,
    Bookmarks,
    Annotations,
    Search,
    Footnotes,
    Dictionary,
}

/// The collapsible bar shown under the primary toolbar.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Panel {
    #[default]
    None,
    Typography,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocItem {
    pub label: String,
    pub depth: usize,
    pub section_index: usize,
    pub fragment: Option<String>,
}

impl TocItem {
    pub fn select_label(&self) -> String {
        format!("{}{}", "  ".repeat(self.depth.min(6)), self.label)
    }
}

fn path_matches_suffix(haystack: &str, needle: &str) -> bool {
    haystack == needle
        || haystack
            .strip_suffix(needle)
            .is_some_and(|prefix| prefix.ends_with('/'))
}

pub fn href_to_index(book: &ebook_rs::Book, href: &str) -> Option<usize> {
    let path = href.split('#').next().unwrap_or(href).trim();
    if path.is_empty() {
        return None;
    }
    book.sections().iter().position(|s| {
        s.full_path == path
            || s.href == path
            || path_matches_suffix(&s.full_path, path)
            || (!s.href.is_empty() && path_matches_suffix(path, &s.href))
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandmarkItem {
    pub label: String,
    pub epub_type: String,
    pub section_index: usize,
}

pub fn build_landmark_items(book: &ebook_rs::Book) -> Vec<LandmarkItem> {
    let mut items = Vec::new();
    for lm in book.landmarks() {
        let Some(section_index) = href_to_index(book, &lm.href) else {
            continue;
        };
        let label = if lm.label.trim().is_empty() {
            lm.epub_type.trim().to_string()
        } else {
            lm.label.trim().to_string()
        };
        if label.is_empty() {
            continue;
        }
        items.push(LandmarkItem {
            label,
            epub_type: lm.epub_type.clone(),
            section_index,
        });
    }
    items
}

pub fn build_toc_items(book: &ebook_rs::Book) -> Vec<TocItem> {
    let mut items = Vec::new();
    for flat in book.flatten_toc() {
        let Some(section_index) =
            href_to_index(book, &flat.full_path).or_else(|| href_to_index(book, &flat.href))
        else {
            continue;
        };
        let label = flat.label.trim().to_string();
        if label.is_empty() {
            continue;
        }
        let fragment = flat
            .href
            .split_once('#')
            .or_else(|| flat.full_path.split_once('#'))
            .map(|(_, f)| f.trim().to_string())
            .filter(|f| !f.is_empty());
        items.push(TocItem {
            label,
            depth: flat.depth,
            section_index,
            fragment,
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_annotation_legacy_highlight_detection() {
        let legacy_hl = Annotation {
            section: 1,
            note: String::new(),
            quote: "To be or not to be".into(),
            kind: String::new(),
            created: "0".into(),
            color: "yellow".into(),
            style: String::new(),
            block_index: None,
            char_range: None,
        };
        assert!(legacy_hl.is_highlight());
        assert!(legacy_hl.summary().contains("[Y]"));

        let legacy_note = Annotation {
            section: 1,
            note: "Remember this".into(),
            quote: String::new(),
            kind: String::new(),
            created: "0".into(),
            color: "blue".into(),
            style: String::new(),
            block_index: None,
            char_range: None,
        };
        assert!(!legacy_note.is_highlight());
        assert_eq!(legacy_note.summary(), "Remember this");
    }

    #[test]
    fn test_persisted_state_defaults_on_partial_json() {
        let json =
            r#"{"theme":"Nord","recent":[{"path":"a.epub","title":"A","section":2,"opened":"1"}]}"#;
        let state: PersistedState = serde_json::from_str(json).expect("partial JSON should parse");
        assert_eq!(state.theme, "Nord");
        assert_eq!(state.wpm, 220);
        assert_eq!(state.library_view_mode, "grid");
        assert_eq!(state.recent.len(), 1);
        assert_eq!(state.recent[0].status, "reading");
    }

    #[test]
    fn test_href_to_index_handles_fragments_and_empty_paths() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");
        assert_eq!(href_to_index(&book, ""), None);
        assert_eq!(href_to_index(&book, "#only-fragment"), None);
        assert_eq!(href_to_index(&book, "ch1.xhtml"), Some(0));
        assert_eq!(href_to_index(&book, "ch1.xhtml#sub1"), Some(0));
        assert_eq!(href_to_index(&book, "OEBPS/ch2.xhtml#sec"), Some(1));
        assert_eq!(href_to_index(&book, "1.xhtml"), None);
    }

    #[test]
    fn test_build_toc_items_preserves_subitems_and_depths() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");
        let items = build_toc_items(&book);
        assert!(!items.is_empty());
        assert_eq!(items[0].depth, 0);
        assert_eq!(items[0].section_index, 0);
    }

    #[test]
    fn test_relink_recent_book_and_sidebar_defaults() {
        let mut state = PersistedState {
            recent: vec![RecentBook {
                path: "/old/book.epub".into(),
                title: "Book".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        state.annotations.insert(
            "/old/book.epub".into(),
            vec![Annotation {
                quote: "hi".into(),
                ..Default::default()
            }],
        );
        state.bookmarks.insert("/old/book.epub".into(), vec![1, 3]);

        assert!(relink_recent_book(
            &mut state,
            "/old/book.epub",
            "/new/book.epub".into()
        ));
        assert_eq!(state.recent[0].path, "/new/book.epub");
        assert!(!state.annotations.contains_key("/old/book.epub"));
        assert_eq!(state.annotations["/new/book.epub"].len(), 1);
        assert_eq!(state.bookmarks["/new/book.epub"], vec![1, 3]);

        // Merging into a destination that already has annotations/bookmarks preserves both.
        state.recent.push(RecentBook {
            path: "/dup/book.epub".into(),
            ..Default::default()
        });
        state.annotations.insert(
            "/dup/book.epub".into(),
            vec![Annotation {
                quote: "dup".into(),
                ..Default::default()
            }],
        );
        state.bookmarks.insert("/dup/book.epub".into(), vec![2, 3]);
        assert!(relink_recent_book(
            &mut state,
            "/dup/book.epub",
            "/new/book.epub".into()
        ));
        assert_eq!(state.annotations["/new/book.epub"].len(), 2);
        assert_eq!(state.bookmarks["/new/book.epub"], vec![1, 2, 3]);

        assert!(!relink_recent_book(
            &mut state,
            "/missing.epub",
            "/x.epub".into()
        ));
        assert_eq!(state.sidebar_width, 260.0);
        assert!(!state.sidebar_open);

        let stats = compute_reading_stats(&state);
        assert_eq!(stats.total_books, 2);
        assert_eq!(stats.total_annotations, 2);
        assert_eq!(stats.total_bookmarks, 3);
        assert_eq!(stats.daily_goal_mins, 30);
    }
}
