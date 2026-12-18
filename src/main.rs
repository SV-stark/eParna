mod actions;
mod command_palette;
mod config;
mod css_cascade;
mod dev_log;
mod dialogs;
mod export;
mod html_utils;
mod library;
mod library_view;
mod models;
mod network;
mod renderer;
mod scrubber;
mod sidebar;
mod tts_controller;
mod ui_helpers;

use actions::*;
use ebook_rs::SearchResult;
use gpui_kit::base::{TextSelection, h_flex, v_flex};
use gpui_kit::component::{
    Icon, IconName, Root, Sizable, TitleBar, VirtualListScrollHandle,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    menu::DropdownMenu as _,
    popover::Popover,
    resizable::{h_resizable, resizable_panel},
    scroll::{ScrollableElement, Scrollbar},
    select::{SearchableVec, Select, SelectEvent, SelectState},
    separator::Separator,
    tab::{Tab, TabBar},
    text::TextView,
    theme::{ActiveTheme, Theme, ThemeMode},
};
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::config::{load_library_index, load_state, save_library_index, save_state};
use crate::export::{
    build_sync_state, default_export_options, default_export_pipeline,
    export_book_bytes_with_pipeline, export_koreader_progress, format_annotations_markdown,
    format_annotations_w3c_json, format_book_info, format_citations, format_validation,
    import_koreader_progress, merge_sync_state, optimize_book_epub3, sanitize_filename,
    sort_annotations_by_cfi,
};
use crate::html_utils::*;
use crate::library::*;
use crate::models::*;
use crate::network::*;
use crate::renderer::{
    ImageCache, LinkPosSlot, PreparedDom, ProgressScrubber, RenderConfig, SelectionAnchorSlot,
    is_palette_dark,
};
use crate::ui_helpers::*;

pub(crate) fn pick_ebook_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Ebook", SUPPORTED_EXTENSIONS)
        .pick_file()
}

fn notify_simple(window: &mut Window, cx: &mut Context<ReaderView>, title: &str, message: String) {
    use gpui_kit::component::WindowExt;
    dev_log!("notify: {title} - {message}");
    window.push_notification(
        gpui_kit::component::notification::Notification::new()
            .title(title)
            .message(message),
        cx,
    );
}

fn sanitize_theme_for(theme: &str) -> Option<ebook_rs::ThemeMode> {
    match theme {
        "Dark" | "OLED Black" | "Nord" | "Solarized Dark" => Some(ebook_rs::ThemeMode::Dark),
        "Sepia" | "Solarized" => Some(ebook_rs::ThemeMode::Sepia),
        "E-Ink" => Some(ebook_rs::ThemeMode::HighContrast),
        _ => None,
    }
}

fn prepare_section_dom(
    processed_html: &str,
    book: &ebook_rs::Book,
    full_path: &str,
    theme_mode: Option<ebook_rs::ThemeMode>,
    bionic_reading: bool,
) -> ebook_rs::EbookDomTree {
    let inlined_svg = inline_svg_images(processed_html, book, full_path);
    let sanitize_opts = ebook_rs::SanitizeOptions {
        remap_colors_for_theme: theme_mode,
        ..Default::default()
    };
    let sanitized = ebook_rs::sanitize_xhtml(&inlined_svg, &sanitize_opts);
    let final_html = if bionic_reading {
        ebook_rs::transform_bionic_reading(&sanitized)
    } else {
        sanitized
    };
    ebook_rs::EbookDomTree::parse(&final_html)
}

#[derive(Clone, PartialEq, Eq)]
struct PreparedRenderCacheKey {
    id_prefix: String,
    theme: String,
    font_size_bits: u32,
    line_height_bits: u32,
    font_family: String,
    text_align: String,
    rtl_mode: bool,
    bionic_reading: bool,
    hyphenation: bool,
    column_px_bits: u32,
    active_search: Option<String>,
    tts_highlight: Option<String>,
    annotations_sig: Vec<AnnotationCacheSig>,
}

type AnnotationCacheSig = (
    String,
    String,
    String,
    Option<usize>,
    Option<(usize, usize)>,
);

pub(crate) type PrewarmedDomSlot = std::sync::Arc<
    std::sync::Mutex<
        Option<(
            usize,
            Option<ebook_rs::ThemeMode>,
            bool,
            ebook_rs::EbookDomTree,
        )>,
    >,
>;

#[derive(Clone)]
pub(crate) struct OpenBookTab {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
}

pub(crate) struct ReaderView {
    pub(crate) state: PersistedState,
    pub(crate) show_library: bool,

    pub(crate) book: Option<std::sync::Arc<ebook_rs::Book>>,
    pub(crate) book_pool: std::sync::Arc<ebook_rs::BookPool>,
    pub(crate) library_index: ebook_rs::LibraryIndex,
    pub(crate) library_list_scroll: VirtualListScrollHandle,
    pub(crate) library_grid_scroll: VirtualListScrollHandle,
    pub(crate) library_selected_path: Option<String>,
    pub(crate) book_path: Option<PathBuf>,
    pub(crate) current: usize,
    pub(crate) html: String,

    pub(crate) toc_items: Vec<TocItem>,
    pub(crate) landmarks: Vec<LandmarkItem>,
    pub(crate) toc_state: Option<Entity<SelectState<Vec<String>>>>,
    pub(crate) active_toc_index: Option<usize>,

    pub(crate) sidebar_mode: SidebarMode,
    pub(crate) search_input: Entity<InputState>,
    pub(crate) search_results: Vec<SearchResult>,

    pub(crate) bookmarks: Vec<usize>,
    pub(crate) bookmark_state: Option<Entity<SelectState<Vec<String>>>>,

    pub(crate) annotations: Vec<Annotation>,
    pub(crate) annotation_input: Entity<InputState>,

    pub(crate) font_size: f32,
    pub(crate) line_height: f32,
    pub(crate) margin: f32,
    pub(crate) max_width: f32,
    pub(crate) justify: bool,
    pub(crate) text_align: String,
    pub(crate) font_family: String,
    pub(crate) font_state: Entity<SelectState<SearchableVec<String>>>,
    pub(crate) two_page: bool,
    pub(crate) theme: String,
    pub(crate) dark: bool,
    pub(crate) custom_bg: String,
    pub(crate) custom_fg: String,
    pub(crate) custom_bg_input: Entity<InputState>,
    pub(crate) custom_fg_input: Entity<InputState>,

    pub(crate) library_search_input: Entity<InputState>,
    pub(crate) library_sort: usize,
    pub(crate) library_favorites_only: bool,
    pub(crate) opds_url_input: Entity<InputState>,
    pub(crate) opds_entries: Vec<(String, String)>,
    pub(crate) opds_status: String,
    pub(crate) opds_expanded: bool,

    pub(crate) dictionary_input: Entity<InputState>,
    pub(crate) dictionary_result: String,
    pub(crate) stardict_name: String,
    pub(crate) dict_registry: ebook_rs::DictionaryRegistry,
    pub(crate) ade_pages: Vec<ebook_rs::AdePageEntry>,
    pub(crate) bionic_reading: bool,
    pub(crate) paginated_mode: bool,
    pub(crate) current_page: usize,
    pub(crate) total_pages: usize,
    pub(crate) hyphenation: bool,
    pub(crate) book_lang: String,
    pub(crate) loaded_font_books: HashSet<String>,
    pub(crate) prewarmed_dom: PrewarmedDomSlot,

    pub(crate) search_regex: bool,
    pub(crate) search_case_sensitive: bool,
    pub(crate) toc_search_input: Entity<InputState>,
    pub(crate) toc_matches: Vec<(String, String, usize)>,
    pub(crate) covers: HashMap<String, String>,
    pub(crate) covers_backfilled: bool,

    pub(crate) selection_status: String,
    pub(crate) reading_start: std::time::Instant,

    pub(crate) panel: Panel,
    pub(crate) footnote_popover: Option<(String, String, Option<Point<Pixels>>)>,

    pub(crate) passphrase_pending: Option<PathBuf>,
    pub(crate) passphrase_input: Entity<InputState>,
    pub(crate) passphrase_error: String,

    pub(crate) fullscreen: bool,

    pub(crate) find_in_page_input: Entity<InputState>,
    pub(crate) show_find_bar: bool,
    pub(crate) active_search_query: String,

    pub(crate) rtl_mode: bool,

    pub(crate) highlight_color: String,
    pub(crate) highlight_style: String,
    pub(crate) selection_anchor: SelectionAnchorSlot,
    pub(crate) last_link_pos: LinkPosSlot,

    pub(crate) library_shelf_filter: usize,
    pub(crate) zen_mode: bool,
    pub(crate) nav_history: Vec<usize>,
    pub(crate) cached_word_count: usize,
    pub(crate) cached_progress: f32,
    pub(crate) cached_book_progress: Option<ebook_rs::BookProgress>,
    pub(crate) cached_footnotes: Vec<ebook_rs::footnote::Footnote>,
    pub(crate) pending_scroll_fraction: Option<f32>,
    pub(crate) busy_message: Option<String>,
    pub(crate) command_palette_open: bool,
    pub(crate) command_palette_selected: usize,
    pub(crate) command_palette_input: Entity<InputState>,
    pub(crate) section_start_pct: f32,
    pub(crate) section_end_pct: f32,
    pub(crate) chapter_ticks: Vec<f32>,
    pub(crate) scroll_handle: ScrollHandle,
    pub(crate) cached_constrained_html: String,
    pub(crate) cached_column_px: f32,
    pub(crate) cached_dom: Option<ebook_rs::EbookDomTree>,
    pub(crate) cached_dom2: Option<(usize, ebook_rs::EbookDomTree)>,
    pub(crate) prepared_render_cache:
        std::cell::RefCell<HashMap<usize, (PreparedRenderCacheKey, PreparedDom)>>,
    pub(crate) image_cache: ImageCache,

    pub(crate) sidebar_open: bool,
    pub(crate) sidebar_width: f32,
    pub(crate) synced_dark_mode: Option<bool>,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) tts_engine: Option<tts::Tts>,
    pub(crate) tts_speaking: bool,
    pub(crate) tts_rate: f32,
    pub(crate) tts_text: String,
    pub(crate) tts_active_snippet: Option<String>,
    pub(crate) open_tabs: Vec<OpenBookTab>,
    pub(crate) active_tab: usize,
    pub(crate) split_pane_open: bool,
    pub(crate) split_section: usize,
}

impl ReaderView {
    fn load_covers(&mut self, cx: &mut Context<Self>) {
        if !self.covers_backfilled {
            self.covers_backfilled = true;
            let candidates: Vec<PathBuf> = self
                .state
                .recent
                .iter()
                .filter(|r| r.cover.is_empty())
                .map(|r| PathBuf::from(&r.path))
                .filter(|p| p.exists())
                .collect();
            if !candidates.is_empty() {
                let bg = cx.background_executor().clone();
                cx.spawn(async move |view, cx| {
                    let discovered: Vec<(String, String)> = bg
                        .spawn(async move {
                            let mut out = Vec::new();
                            for book_path in candidates {
                                if let Ok(book) = open_book_path(&book_path) {
                                    let key = book_path.to_string_lossy().to_string();
                                    let c = cache_cover_to_disk(&book, &key);
                                    if !c.is_empty() {
                                        out.push((key, c));
                                    }
                                }
                            }
                            out
                        })
                        .await;
                    if !discovered.is_empty() {
                        let _ = view.update(cx, |view, cx| {
                            let mut updated = false;
                            for (key, c) in discovered {
                                if let Some(r) =
                                    view.state.recent.iter_mut().find(|r| r.path == key)
                                    && r.cover.is_empty()
                                {
                                    r.cover = c;
                                    updated = true;
                                }
                            }
                            if updated {
                                view.save_state();
                                view.load_covers_from_disk(cx);
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }
        }
        self.load_covers_from_disk(cx);
    }

    fn load_covers_from_disk(&mut self, _cx: &mut Context<Self>) {
        // Cover thumbnails are loaded directly from disk paths via gpui_kit::img(PathBuf).
    }

    fn theme_palette(&self) -> ThemePalette {
        theme_palette_for(&self.theme, &self.custom_bg, &self.custom_fg)
    }

    fn save_state(&self) {
        save_state(&self.state);
    }

    fn current_scroll_fraction(&self) -> f32 {
        let max_y: f32 = self.scroll_handle.max_offset().y.into();
        if max_y > 1.0 {
            let cur_y: f32 = (-self.scroll_handle.offset().y).into();
            (cur_y / max_y).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn sync_state(&mut self) {
        let elapsed = self.reading_start.elapsed().as_secs();
        if elapsed > 0 {
            self.state.total_reading_secs = self.state.total_reading_secs.saturating_add(elapsed);
            if let Some(path) = &self.book_path {
                let key = path.to_string_lossy().to_string();
                if let Some(r) = self.state.recent.iter_mut().find(|r| r.path == key) {
                    r.reading_time_secs = r.reading_time_secs.saturating_add(elapsed);
                }
            }
            self.reading_start = std::time::Instant::now();
        }
        if let Some(path) = &self.book_path {
            let key = path.to_string_lossy().to_string();
            let scroll_frac = self.current_scroll_fraction();
            if let Some(r) = self.state.recent.iter_mut().find(|r| r.path == key) {
                r.section = self.current;
                r.scroll_fraction = scroll_frac;
            }
        }
        self.state.font_size = self.font_size;
        self.state.line_height = self.line_height;
        self.state.margin = self.margin;
        self.state.max_width = self.max_width;
        self.state.justify = self.justify;
        self.state.text_align = self.text_align.clone();
        self.state.font_family = self.font_family.clone();
        self.state.two_page = self.two_page;
        self.state.theme = self.theme.clone();
        self.state.dark = self.dark;
        self.state.custom_bg = self.custom_bg.clone();
        self.state.custom_fg = self.custom_fg.clone();
        self.state.sidebar_open = self.sidebar_open;
        self.state.sidebar_width = self.sidebar_width;
        self.state.bionic_reading = self.bionic_reading;
        self.state.paginated_mode = self.paginated_mode;
        self.state.hyphenation = self.hyphenation;
        self.save_state();
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        window.set_window_title("eParna");
        let st = load_state();
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search in book\u{2026}"));
        let opds_url_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("OPDS catalog URL"));
        let library_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter library\u{2026}"));
        let dictionary_input = cx.new(|cx| InputState::new(window, cx).placeholder("Word\u{2026}"));
        let toc_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in TOC\u{2026}"));
        let annotation_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Add a note\u{2026}"));
        let passphrase_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Passphrase\u{2026}"));
        let custom_bg_input = cx.new(|cx| InputState::new(window, cx).placeholder("#ffffff"));
        let custom_fg_input = cx.new(|cx| InputState::new(window, cx).placeholder("#202020"));
        let find_in_page_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in current chapter\u{2026}"));
        let command_palette_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Jump to chapter, landmark, theme, or action\u{2026}")
        });

        let font_items = collect_font_families(cx);
        let font_state = cx.new(|cx| {
            let mut s = SelectState::new(font_items, None, window, cx).searchable(true);
            s.set_selected_value(&st.font_family, window, cx);
            s
        });

        let sidebar_open = st.sidebar_open;
        let sidebar_width = st.sidebar_width.clamp(180.0, 480.0);
        let bionic_reading = st.bionic_reading;
        let paginated_mode = st.paginated_mode;
        let hyphenation = st.hyphenation;
        let mut view = Self {
            font_size: st.font_size,
            line_height: st.line_height,
            margin: st.margin,
            max_width: st.max_width,
            justify: st.justify,
            text_align: st.text_align.clone(),
            font_family: st.font_family.clone(),
            font_state: font_state.clone(),
            two_page: st.two_page,
            theme: st.theme.clone(),
            dark: st.dark,
            custom_bg: st.custom_bg.clone(),
            custom_fg: st.custom_fg.clone(),
            custom_bg_input: custom_bg_input.clone(),
            custom_fg_input: custom_fg_input.clone(),
            state: st,
            show_library: true,
            book: None,
            book_pool: std::sync::Arc::new(ebook_rs::BookPool::new(ebook_rs::BookPoolConfig {
                max_entries: 8,
                max_bytes: 256 * 1024 * 1024,
                idle_ttl: Some(std::time::Duration::from_secs(900)),
            })),
            library_index: load_library_index(),
            library_list_scroll: VirtualListScrollHandle::new(),
            library_grid_scroll: VirtualListScrollHandle::new(),
            library_selected_path: None,
            book_path: None,
            current: 0,
            html: String::new(),
            toc_items: Vec::new(),
            landmarks: Vec::new(),
            toc_state: None,
            active_toc_index: None,
            sidebar_mode: SidebarMode::Contents,
            search_input,
            search_results: Vec::new(),
            bookmarks: Vec::new(),
            bookmark_state: None,
            annotations: Vec::new(),
            annotation_input,
            fullscreen: false,
            library_search_input,
            library_sort: 0,
            library_favorites_only: false,
            opds_url_input,
            opds_entries: Vec::new(),
            opds_status: String::new(),
            opds_expanded: false,
            dictionary_input,
            dictionary_result: String::new(),
            stardict_name: String::new(),
            dict_registry: ebook_rs::DictionaryRegistry::new(),
            ade_pages: Vec::new(),
            bionic_reading,
            paginated_mode,
            current_page: 0,
            total_pages: 1,
            hyphenation,
            book_lang: "en".into(),
            loaded_font_books: HashSet::new(),
            prewarmed_dom: std::sync::Arc::new(std::sync::Mutex::new(None)),
            search_regex: false,
            search_case_sensitive: false,
            toc_search_input,
            passphrase_pending: None,
            passphrase_input,
            passphrase_error: String::new(),
            toc_matches: Vec::new(),
            covers: HashMap::new(),
            covers_backfilled: false,
            selection_status: String::new(),
            reading_start: std::time::Instant::now(),
            panel: Panel::None,
            footnote_popover: None,
            find_in_page_input,
            show_find_bar: false,
            active_search_query: String::new(),
            rtl_mode: false,
            highlight_color: "yellow".into(),
            highlight_style: "highlight".into(),
            selection_anchor: std::sync::Arc::new(std::sync::Mutex::new(None)),
            last_link_pos: std::sync::Arc::new(std::sync::Mutex::new(None)),
            library_shelf_filter: 0,
            zen_mode: false,
            nav_history: Vec::new(),
            cached_word_count: 0,
            cached_progress: 0.0,
            cached_book_progress: None,
            cached_footnotes: Vec::new(),
            pending_scroll_fraction: None,
            busy_message: None,
            command_palette_open: false,
            command_palette_selected: 0,
            command_palette_input,
            section_start_pct: 0.0,
            section_end_pct: 100.0,
            chapter_ticks: Vec::new(),
            scroll_handle: ScrollHandle::default(),
            cached_constrained_html: String::new(),
            cached_column_px: 0.0,
            cached_dom: None,
            cached_dom2: None,
            prepared_render_cache: std::cell::RefCell::new(HashMap::new()),
            image_cache: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())),
            sidebar_open,
            sidebar_width,
            synced_dark_mode: None,
            focus_handle: cx.focus_handle(),
            tts_engine: None,
            tts_speaking: false,
            tts_rate: 1.0,
            tts_text: String::new(),
            tts_active_snippet: None,
            open_tabs: Vec::new(),
            active_tab: 0,
            split_pane_open: false,
            split_section: 0,
        };

        cx.observe(&custom_bg_input, |view, input, cx| {
            let val = input.read(cx).value().to_string();
            if val != view.custom_bg {
                view.custom_bg = val;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&custom_fg_input, |view, input, cx| {
            let val = input.read(cx).value().to_string();
            if val != view.custom_fg {
                view.custom_fg = val;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(
            &font_state,
            |view, _state, event: &SelectEvent<SearchableVec<String>>, cx| {
                if let SelectEvent::Confirm(Some(font)) = event {
                    view.font_family = font.clone();
                    view.sync_state();
                    cx.notify();
                }
            },
        )
        .detach();

        let init_palette = view.theme_palette();
        let init_dark = is_palette_dark(&view.theme, &init_palette);
        view.synced_dark_mode = Some(init_dark);
        Theme::change(
            if init_dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );

        view.focus_handle.focus(window, cx);

        if view.show_library {
            view.load_covers(cx);
        }
        if let Some(arg) = std::env::args().nth(1) {
            view.open_file(PathBuf::from(arg), window, cx);
        }
        view
    }

    pub(crate) fn scan_folder(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing_paths: HashSet<String> =
            self.state.recent.iter().map(|r| r.path.clone()).collect();
        let existing_hashes: HashSet<String> = self
            .state
            .recent
            .iter()
            .filter(|r| !r.content_hash.is_empty())
            .map(|r| r.content_hash.clone())
            .collect();

        notify_simple(
            window,
            cx,
            "Scanning folder",
            format!("Scanning {} in the background\u{2026}", folder.display()),
        );

        let mut idx_bg = self.library_index.clone();
        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let (scanned, idx_bg) = bg
                .spawn(async move {
                    let s = scan_folder_with_index(
                        folder,
                        existing_paths,
                        existing_hashes,
                        &mut idx_bg,
                    );
                    (s, idx_bg)
                })
                .await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.library_index = idx_bg;
                save_library_index(&view.library_index);
                let added = merge_scanned_books(&mut view.state.recent, scanned);
                if added > 0 {
                    view.save_state();
                    view.load_covers(cx);
                    notify_simple(
                        window,
                        cx,
                        "Folder Scanned",
                        format!("Added {} book(s) to your library", added),
                    );
                    cx.notify();
                } else {
                    notify_simple(
                        window,
                        cx,
                        "Scan Complete",
                        "No new books found in folder".into(),
                    );
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_inner(path, None, window, cx);
    }

    fn open_file_inner(
        &mut self,
        path: PathBuf,
        passphrase: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("eBook")
            .to_string();
        self.busy_message = Some(format!("Opening {label}\u{2026}"));
        dev_log!("open_file_inner: {}", path.display());
        cx.notify();

        let bg = cx.background_executor().clone();
        let path_bg = path.clone();
        let passphrase_bg = passphrase.clone();
        let pool_bg = std::sync::Arc::clone(&self.book_pool);
        cx.spawn_in(window, async move |view, cx| {
            let parsed = bg
                .spawn(async move {
                    let t0 = std::time::Instant::now();
                    let key_str = path_bg.to_string_lossy().to_string();
                    let pool_key = if let Some(pp) = &passphrase_bg {
                        format!("{key_str}#pp={}", simple_hash(pp))
                    } else {
                        key_str.clone()
                    };
                    let book = pool_bg.get_or_load_with(&pool_key, || {
                        let mut book = if let Some(pp) = &passphrase_bg {
                            ebook_rs::Book::options()
                                .passphrase(pp)
                                .open_file(&path_bg)?
                        } else {
                            open_book_path(&path_bg)?
                        };
                        book.layout_mut().asset_delivery =
                            ebook_rs::AssetDeliveryStrategy::InlinedStyle;
                        Ok(book)
                    })?;
                    let t_open = t0.elapsed().as_secs_f32();
                    let key = key_str;
                    let cover = cache_cover_to_disk(&book, &key);
                    let t_cover = t0.elapsed().as_secs_f32();
                    let items = build_toc_items(&book);
                    let landmarks = build_landmark_items(&book);
                    dev_log!(
                        "bg parse timings (fast open): open={:.2}s cover={:.2}s total={:.2}s",
                        t_open,
                        t_cover - t_open,
                        t0.elapsed().as_secs_f32()
                    );
                    Ok::<_, ebook_rs::EbookError>((book, cover, items, landmarks))
                })
                .await;

            let update_res = view.update_in(cx, |view, window, cx| {
                dev_log!("open_file_inner: bg parse finished, updating view");
                view.busy_message = None;
                match parsed {
                    Ok((book, cover, items, landmarks)) => {
                        view.finish_open_book(
                            path,
                            book,
                            cover,
                            String::new(),
                            items,
                            landmarks,
                            Vec::new(),
                            Vec::new(),
                            window,
                            cx,
                        );
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if e.is_drm() && passphrase.is_none() {
                            view.passphrase_pending = Some(path.clone());
                            view.passphrase_error = msg;
                            view.open_passphrase_dialog(window, cx);
                        } else if passphrase.is_some() {
                            view.passphrase_error = msg;
                            view.open_passphrase_dialog(window, cx);
                        } else {
                            dev_log!("open_file_inner failed: {msg}");
                            notify_simple(window, cx, "Open failed", msg);
                        }
                    }
                }
                cx.notify();
            });
            if let Err(err) = update_res {
                dev_log!("open_file_inner: view.update_in failed: {err}");
            }
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_open_book(
        &mut self,
        path: PathBuf,
        book: std::sync::Arc<ebook_rs::Book>,
        cover: String,
        content_hash: String,
        items: Vec<TocItem>,
        landmarks: Vec<LandmarkItem>,
        ade_pages: Vec<ebook_rs::AdePageEntry>,
        chapter_ticks: Vec<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        self.ade_pages = ade_pages;
        let title = book.metadata().title.clone();
        window.set_window_title(&format!("{} \u{2014} eParna", title));
        if let Some(ix) = self.open_tabs.iter().position(|t| t.path == path) {
            self.active_tab = ix;
            self.open_tabs[ix].title = if title.is_empty() {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Book")
                    .to_string()
            } else {
                title.clone()
            };
        } else {
            let tab_title = if title.is_empty() {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Book")
                    .to_string()
            } else {
                title.clone()
            };
            self.open_tabs.push(OpenBookTab {
                path: path.clone(),
                title: tab_title,
            });
            self.active_tab = self.open_tabs.len() - 1;
        }

        // Detect Manga / Comic Right-to-Left (RTL) reading flow and book language
        self.rtl_mode = book.metadata().direction == ebook_rs::PageProgressionDirection::Rtl;
        self.book_lang = book
            .detect_language()
            .unwrap_or_else(|| book.metadata().language().to_string());

        let author = book.metadata().creator().to_string();
        let format = detect_format_label(&path);
        let total = book.sections().len();
        let key = path.to_string_lossy().to_string();
        let prev_len = self.library_index.len();
        index_book_into(&mut self.library_index, &path, &book);
        if self.library_index.len() != prev_len {
            let idx_snapshot = self.library_index.clone();
            cx.background_executor()
                .spawn(async move {
                    save_library_index(&idx_snapshot);
                })
                .detach();
        }
        // Staged secondary metadata (ADE pages, chapter ticks, content hash) computed off-thread
        // after switching to the reader view.
        {
            let book_bg = std::sync::Arc::clone(&book);
            let path_bg = path.clone();
            let path_check = path.clone();
            let key_bg = key.clone();
            let bg = cx.background_executor().clone();
            cx.spawn(async move |view, cx| {
                let (ade_pages, chapter_ticks, hash) = bg
                    .spawn(async move {
                        let ade = book_bg.ade_page_map();
                        let total = book_bg.sections().len();
                        let step = (total / 40).max(1);
                        let ticks: Vec<f32> = (1..total)
                            .step_by(step)
                            .map(|idx| {
                                let pct = book_bg
                                    .to_readium_locator(idx, 0)
                                    .ok()
                                    .map(|l| (l.locations.total_progression * 100.0) as f32)
                                    .unwrap_or_else(|| (idx as f32 / total.max(1) as f32) * 100.0);
                                (pct / 100.0).clamp(0.0, 1.0)
                            })
                            .collect();
                        let file_size = std::fs::metadata(&path_bg).map(|m| m.len()).unwrap_or(0);
                        let content_hash = if file_size <= 32 * 1024 * 1024 {
                            book_bg.fingerprint().content_hash
                        } else {
                            String::new()
                        };
                        (ade, ticks, content_hash)
                    })
                    .await;
                let _ = view.update(cx, |v, cx| {
                    if v.book_path.as_ref() == Some(&path_check) {
                        v.ade_pages = ade_pages;
                        v.chapter_ticks = chapter_ticks;
                    }
                    if !hash.is_empty()
                        && let Some(r) = v.state.recent.iter_mut().find(|r| r.path == key_bg)
                        && r.content_hash.is_empty()
                    {
                        r.content_hash = hash;
                        v.save_state();
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        if !self.loaded_font_books.contains(&key) {
            self.loaded_font_books.insert(key.clone());
            let mut font_blobs: Vec<std::borrow::Cow<'static, [u8]>> = Vec::new();
            let mut webfont_blobs: Vec<std::borrow::Cow<'static, [u8]>> = Vec::new();
            let mut total_bytes = 0usize;
            for item in book.manifest().values() {
                let lower = item.full_path.to_ascii_lowercase();
                let is_sfnt = lower.ends_with(".ttf") || lower.ends_with(".otf");
                let is_webfont = lower.ends_with(".woff") || lower.ends_with(".woff2");
                if (is_sfnt || is_webfont)
                    && let Ok((bytes, _)) = book.get_resource_bytes(&item.full_path)
                    && !bytes.is_empty()
                    && total_bytes + bytes.len() <= 32 * 1024 * 1024
                {
                    total_bytes += bytes.len();
                    let blob = std::borrow::Cow::Owned(bytes);
                    if is_sfnt {
                        font_blobs.push(blob);
                    } else {
                        webfont_blobs.push(blob);
                    }
                    if font_blobs.len() + webfont_blobs.len() >= 24 {
                        break;
                    }
                }
            }
            let had_new_fonts = !font_blobs.is_empty() || !webfont_blobs.is_empty();
            if !font_blobs.is_empty() {
                let _ = cx.text_system().add_fonts(font_blobs);
            }
            for wf in webfont_blobs {
                let _ = cx.text_system().add_fonts(vec![wf]);
            }
            if had_new_fonts {
                let current_font = self.font_family.clone();
                let updated_fonts = collect_font_families(cx);
                self.font_state.update(cx, |s, cx| {
                    s.set_items(updated_fonts, window, cx);
                    s.set_selected_value(&current_font, window, cx);
                });
            }
        }
        let saved = self
            .state
            .recent
            .iter()
            .find(|r| r.path == key)
            .map(|r| (r.section, r.cfi.clone(), r.scroll_fraction));

        let labels: Vec<String> = items.iter().map(TocItem::select_label).collect();
        let toc_state = cx.new(|cx| SelectState::new(labels, None, window, cx));
        let toc_sub = cx.subscribe(&toc_state, |view, _state, event: &SelectEvent<_>, cx| {
            if let SelectEvent::Confirm(Some(label)) = event
                && let Some((toc_idx, item)) = view
                    .toc_items
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.select_label() == *label)
            {
                let section_idx = item.section_index;
                view.jump(section_idx, cx);
                view.active_toc_index = Some(toc_idx);
                cx.notify();
            }
        });
        toc_sub.detach();

        self.annotations = self
            .state
            .annotations
            .get(&key)
            .cloned()
            .unwrap_or_default();
        self.bookmarks = self.state.bookmarks.get(&key).cloned().unwrap_or_default();
        self.nav_history.clear();
        self.refresh_bookmark_state(window, cx);

        let now = format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        );
        let was_fav = self
            .state
            .recent
            .iter()
            .find(|r| r.path == key)
            .map(|r| r.favorite)
            .unwrap_or(false);
        let prev_reading_time = self
            .state
            .recent
            .iter()
            .find(|r| r.path == key)
            .map(|r| r.reading_time_secs)
            .unwrap_or(0);
        let prev_scroll = saved.as_ref().map(|s| s.2).unwrap_or(0.0);

        let mut merged = false;
        if !content_hash.is_empty()
            && let Some(pos) = self.state.recent.iter().position(|r| {
                !r.content_hash.is_empty() && r.content_hash == content_hash && r.path != key
            })
        {
            let mut entry = self.state.recent.remove(pos);
            entry.path = key.clone();
            entry.title = title.clone();
            entry.section = 0;
            entry.opened = now.clone();
            entry.cover = cover.clone();
            entry.content_hash = content_hash.clone();
            entry.author = author.clone();
            entry.format = format.clone();
            entry.total = total;
            self.state.recent.insert(0, entry);
            merged = true;
        }
        if !merged {
            self.state.recent.retain(|r| r.path != key);
            self.state.recent.insert(
                0,
                RecentBook {
                    path: key.clone(),
                    title: title.clone(),
                    section: 0,
                    opened: now,
                    favorite: was_fav,
                    status: "reading".into(),
                    content_hash,
                    cfi: String::new(),
                    author: author.clone(),
                    format: format.clone(),
                    total,
                    cover,
                    reading_time_secs: prev_reading_time,
                    scroll_fraction: prev_scroll,
                },
            );
        }
        if self.state.recent.len() > 100 {
            self.state.recent.truncate(100);
        }
        self.save_state();

        self.toc_items = items;
        self.landmarks = landmarks;
        self.chapter_ticks = chapter_ticks;
        self.toc_state = Some(toc_state);
        self.active_toc_index = None;
        self.book = Some(book);
        self.book_path = Some(path);
        self.reading_start = std::time::Instant::now();
        self.search_results.clear();
        self.show_library = false;
        dev_log!(
            "finish_open_book: '{}' sections={} show_library={}",
            title,
            total,
            self.show_library
        );

        let len = self.book.as_ref().map(|b| b.sections().len()).unwrap_or(0);
        let idx = saved
            .as_ref()
            .and_then(|(_, c, _)| self.section_from_cfi(c))
            .or_else(|| saved.as_ref().map(|(i, _, _)| *i))
            .unwrap_or(0);
        self.current = idx.min(len.saturating_sub(1));
        self.load_current(cx);
        if prev_scroll > 0.01 {
            self.pending_scroll_fraction = Some(prev_scroll.clamp(0.0, 1.0));
        }
    }

    fn jump_to_percentage(&mut self, pct: f32, cx: &mut Context<Self>) {
        let clamped = pct.clamp(0.0, 100.0);
        let span = self.section_end_pct - self.section_start_pct;
        if span > 0.05 && clamped >= self.section_start_pct && clamped <= self.section_end_pct {
            let frac = ((clamped - self.section_start_pct) / span).clamp(0.0, 1.0);
            let max_y: f32 = self.scroll_handle.max_offset().y.into();
            if max_y > 1.0 {
                self.scroll_handle
                    .set_offset(point(px(0.0), px(-(frac * max_y))));
                cx.notify();
                return;
            }
        }
        let target = if let Some(book) = &self.book {
            let total = book.sections().len();
            if total == 0 {
                return;
            }
            book.position_from_progression((clamped / 100.0) as f64)
                .map(|(idx, offset)| {
                    let frac = book
                        .get_section(idx)
                        .ok()
                        .map(|s| (offset as f32 / s.char_count.max(1) as f32).clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                    (idx.min(total - 1), frac)
                })
                .unwrap_or_else(|_| {
                    let idx = (((clamped / 100.0) * total as f32).floor() as usize).min(total - 1);
                    (idx, 0.0)
                })
        } else {
            return;
        };
        let (target_idx, target_frac) = target;
        self.jump(target_idx, cx);
        if target_frac > 0.01 {
            self.pending_scroll_fraction = Some(target_frac);
        }
    }

    fn load_current(&mut self, cx: &mut Context<Self>) {
        self.stop_tts();
        self.tts_text.clear();
        self.current_page = 0;
        self.total_pages = 1;
        self.footnote_popover = None;
        if let Ok(mut slot) = self.selection_anchor.lock() {
            *slot = None;
        }
        self.cached_word_count = 0;
        self.cached_progress = 0.0;
        self.cached_book_progress = None;
        self.cached_footnotes.clear();
        self.pending_scroll_fraction = None;
        self.section_start_pct = 0.0;
        self.section_end_pct = 100.0;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.cached_dom = None;
        self.cached_dom2 = None;
        self.prepared_render_cache.borrow_mut().clear();
        self.html.clear();
        self.cached_constrained_html.clear();
        let column_px = (self.max_width - 2.0 * self.margin).max(160.0);
        if let Some(book) = &self.book {
            let theme_mode = sanitize_theme_for(&self.theme);
            let bionic_reading = self.bionic_reading;
            let prewarmed = self
                .prewarmed_dom
                .lock()
                .ok()
                .and_then(|mut g| g.take())
                .filter(|(idx, tm, br, _)| {
                    *idx == self.current && *tm == theme_mode && *br == bionic_reading
                })
                .map(|(_, _, _, d)| d);
            match book.get_section(self.current) {
                Ok(sec) => {
                    self.cached_word_count = book
                        .get_tts_tokens(self.current)
                        .ok()
                        .filter(|t| !t.is_empty())
                        .map(|t| t.len())
                        .unwrap_or_else(|| sec.plain_text.split_whitespace().count());
                    self.tts_text = sec.plain_text.clone();
                    self.cached_footnotes = book.footnotes_for_section(self.current);
                    if let Some(dom) = prewarmed {
                        self.cached_dom = Some(dom);
                    } else {
                        self.cached_dom = Some(prepare_section_dom(
                            &sec.processed_html,
                            book,
                            &sec.full_path,
                            theme_mode,
                            bionic_reading,
                        ));
                    }
                }
                Err(e) => {
                    let err_html = format!("<p>Error: {}</p>", e);
                    self.cached_dom = Some(ebook_rs::EbookDomTree::parse(&err_html));
                    self.html = err_html;
                }
            }
            // Background pre-warm for section + 1
            let next_sec = self.current + 1;
            if next_sec < book.sections().len() {
                let book_bg = std::sync::Arc::clone(book);
                let prewarm_slot = std::sync::Arc::clone(&self.prewarmed_dom);
                let img_cache_bg = std::sync::Arc::clone(&self.image_cache);
                cx.background_executor()
                    .spawn(async move {
                        if let Ok(sec) = book_bg.get_section(next_sec) {
                            let dom = prepare_section_dom(
                                &sec.processed_html,
                                &book_bg,
                                &sec.full_path,
                                theme_mode,
                                bionic_reading,
                            );
                            // Pre-decode any data-URI images in the next section
                            fn warm_imgs(nodes: &[ebook_rs::DomNode], cache: &ImageCache) {
                                for n in nodes {
                                    if let ebook_rs::DomNode::Element {
                                        tag_name,
                                        attributes,
                                        children,
                                    } = n
                                    {
                                        if tag_name.eq_ignore_ascii_case("img")
                                            && let Some(src) = attributes.get("src")
                                        {
                                            let _ =
                                                crate::renderer::decode_data_uri_image(src, cache);
                                        }
                                        warm_imgs(children, cache);
                                    }
                                }
                            }
                            warm_imgs(&dom.root_nodes, &img_cache_bg);
                            if let Ok(mut slot) = prewarm_slot.lock() {
                                *slot = Some((next_sec, theme_mode, bionic_reading, dom));
                            }
                        }
                    })
                    .detach();
            }
            if self.two_page
                && let Ok(sec2) = book.get_section(self.current + 1)
            {
                self.cached_dom2 = Some((
                    self.current + 1,
                    prepare_section_dom(
                        &sec2.processed_html,
                        book,
                        &sec2.full_path,
                        theme_mode,
                        bionic_reading,
                    ),
                ));
            }
            if !book.sections().is_empty() {
                let total = book.sections().len();
                let bp = book
                    .book_progress(self.current, 0, Some(self.state.wpm))
                    .ok();
                self.cached_book_progress = bp.clone();
                let pct_for_sec = |idx: usize| -> f32 {
                    if idx >= total {
                        return 100.0;
                    }
                    if let Ok(loc) = book.to_readium_locator(idx, 0) {
                        return (loc.locations.total_progression * 100.0) as f32;
                    }
                    (idx as f32 / total as f32) * 100.0
                };
                self.section_start_pct = bp
                    .as_ref()
                    .map(|p| (p.book_progression * 100.0) as f32)
                    .unwrap_or_else(|| pct_for_sec(self.current));
                self.section_end_pct = pct_for_sec(self.current + 1).max(self.section_start_pct);
                self.cached_progress = self.section_start_pct;
            }
        }
        self.cached_column_px = column_px;
        if self.cached_dom.is_none() {
            self.cached_constrained_html = constrain_images(&self.html, column_px);
        }
        if let Some(path) = &self.book_path {
            let key = path.to_string_lossy().to_string();
            let cfi = self
                .cached_book_progress
                .as_ref()
                .map(|p| p.cfi.clone())
                .filter(|c| !c.is_empty())
                .or_else(|| {
                    self.book
                        .as_ref()
                        .and_then(|b| b.to_readium_locator(self.current, 0).ok())
                        .and_then(|l| l.locations.cfi)
                });
            if let Some(r) = self.state.recent.iter_mut().find(|r| r.path == key) {
                r.section = self.current;
                r.scroll_fraction = 0.0;
                if let Some(cfi) = cfi {
                    r.cfi = cfi;
                }
            }
            self.save_state();
        }
    }

    fn section_from_cfi(&self, cfi: &str) -> Option<usize> {
        let book = self.book.as_ref()?;
        if cfi.trim().is_empty() {
            return None;
        }
        book.get_section_and_offset_by_cfi(cfi)
            .ok()
            .map(|(sec, _offset)| sec.index)
            .filter(|i| *i < book.sections().len())
    }

    fn next(&mut self, cx: &mut Context<Self>) {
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

    fn prev(&mut self, cx: &mut Context<Self>) {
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

    fn page_down(&mut self, cx: &mut Context<Self>) {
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

    fn page_up(&mut self, cx: &mut Context<Self>) {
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

    fn next_section(&mut self, cx: &mut Context<Self>) {
        if let Some(book) = &self.book
            && self.current + 1 < book.sections().len()
        {
            self.current += 1;
            self.active_toc_index = None;
            self.load_current(cx);
            cx.notify();
        }
    }

    fn prev_section(&mut self, cx: &mut Context<Self>) {
        if self.current > 0 {
            self.current -= 1;
            self.active_toc_index = None;
            self.load_current(cx);
            cx.notify();
        }
    }

    fn jump(&mut self, idx: usize, cx: &mut Context<Self>) {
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

    fn jump_back(&mut self, cx: &mut Context<Self>) {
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

    fn do_search(&mut self, cx: &mut Context<Self>) {
        let q = self.search_input.read(cx).value().to_string();
        if q.trim().is_empty() {
            return;
        }
        if let Some(book) = &self.book {
            self.active_search_query = q.clone();
            self.search_results = if self.search_regex {
                book.search_regex_limited(&q, Some(500)).unwrap_or_default()
            } else {
                book.search_with_options(&q, self.search_case_sensitive, Some(500))
            };
            if let Some(r) = self.search_results.first() {
                self.current = r.spine_index;
            }
            self.load_current(cx);
            cx.notify();
        }
    }

    fn toggle_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn refresh_bookmark_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn now_secs() -> String {
        format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        )
    }

    fn push_annotation(&mut self, ann: Annotation, cx: &mut Context<Self>) {
        self.annotations.push(ann);
        sort_annotations_by_cfi(&mut self.annotations);
        if let Some(path) = &self.book_path {
            let key = path.to_string_lossy().to_string();
            self.state.annotations.insert(key, self.annotations.clone());
            self.save_state();
        }
        // Refresh reading HTML to display the newly added in-text highlight immediately
        self.load_current(cx);
        cx.notify();
    }

    fn selected_text(window: &mut Window, cx: &mut App) -> String {
        TextSelection::selected_text(window, cx).trim().to_string()
    }

    fn lookup_word(&mut self, word: &str, cx: &mut Context<Self>) {
        let word = word.trim();
        if word.is_empty() {
            return;
        }
        let entries = self.dict_registry.lookup_all(word);
        if !entries.is_empty() {
            let formatted = entries
                .iter()
                .map(|e| format!("[{}] {}\n{}", e.source, e.headword, e.definition))
                .collect::<Vec<_>>()
                .join("\n\n");
            self.dictionary_result = formatted;
            self.sidebar_mode = SidebarMode::Dictionary;
            cx.notify();
            return;
        }

        self.sidebar_mode = SidebarMode::Dictionary;
        self.dictionary_result = format!("Looking up \u{201c}{}\u{201d}\u{2026}", word);
        cx.notify();

        let word_owned = word.to_string();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let res = bg
                .spawn(async move { fetch_dictionary_definition(&word_owned) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.dictionary_result = res;
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = Self::selected_text(window, cx);
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.selection_status = format!("Copied {} characters", text.chars().count());
        cx.notify();
    }

    fn highlight_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.book.is_none() {
            return;
        }
        let quote = Self::selected_text(window, cx);
        if quote.is_empty() {
            self.selection_status = "Select some text first".into();
            cx.notify();
            return;
        }
        let chars = quote.chars().count();
        let anchor = self.selection_anchor.lock().ok().and_then(|g| g.clone());
        let (block_index, char_range) = if let Some(a) = anchor {
            (
                Some(a.block_index),
                Some((a.char_range.start, a.char_range.end)),
            )
        } else {
            (None, None)
        };
        self.push_annotation(
            Annotation {
                section: self.current,
                note: String::new(),
                quote,
                kind: "highlight".into(),
                created: Self::now_secs(),
                color: self.highlight_color.clone(),
                style: self.highlight_style.clone(),
                block_index,
                char_range,
            },
            cx,
        );
        self.selection_status = format!("Highlighted {} characters", chars);
    }

    fn add_annotation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.book.is_none() {
            return;
        }
        let note = self.annotation_input.read(cx).value().to_string();
        if note.trim().is_empty() {
            return;
        }
        let quote = Self::selected_text(window, cx);
        self.push_annotation(
            Annotation {
                section: self.current,
                note,
                quote,
                kind: "note".into(),
                created: Self::now_secs(),
                color: self.highlight_color.clone(),
                style: self.highlight_style.clone(),
                block_index: None,
                char_range: None,
            },
            cx,
        );
    }

    fn go_library(&mut self, cx: &mut Context<Self>) {
        self.stop_tts();
        self.ade_pages.clear();
        self.footnote_popover = None;
        self.show_library = true;
        self.load_covers(cx);
        self.sync_state();
        cx.notify();
    }

    fn handle_dropped_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for p in paths.paths() {
            if p.is_dir() {
                if p.join("content.opf").exists() {
                    self.open_file(p.clone(), window, cx);
                    return;
                }
            } else if let Some(ext) = p.extension().and_then(|e| e.to_str())
                && SUPPORTED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
            {
                self.open_file(p.clone(), window, cx);
                return;
            }
        }
    }

    pub(crate) fn remove_recent(&mut self, path: String, cx: &mut Context<Self>) {
        self.state.recent.retain(|r| r.path != path);
        self.save_state();
        cx.notify();
    }

    pub(crate) fn toggle_favorite(&mut self, path: String, cx: &mut Context<Self>) {
        if let Some(r) = self.state.recent.iter_mut().find(|r| r.path == path) {
            r.favorite = !r.favorite;
        }
        self.save_state();
        cx.notify();
    }

    fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.toggle_fullscreen();
        self.fullscreen = window.is_fullscreen();
        cx.notify();
    }

    fn show_modal(
        &mut self,
        title: &str,
        body: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.panel = Panel::None;
        crate::dialogs::open_text_dialog(title, body, window, cx);
        cx.notify();
    }

    fn open_export_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = Panel::None;
        let view = cx.entity().clone();
        crate::dialogs::open_export_dialog(
            view,
            |v, lbl, ext, window, cx| v.export_book_as(lbl, ext, window, cx),
            |v, window, cx| v.export_book_dialog(window, cx),
            window,
            cx,
        );
    }

    fn open_passphrase_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().clone();
        crate::dialogs::open_passphrase_dialog(
            view,
            self.passphrase_input.clone(),
            self.passphrase_error.clone(),
            |v, window, cx| v.submit_passphrase(window, cx),
            |v, cx| v.cancel_passphrase(cx),
            window,
            cx,
        );
    }

    fn open_xray_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(book) = &self.book {
            let xray = book.build_xray(40);
            let palette = self.theme_palette();
            let view = cx.entity().clone();
            crate::dialogs::open_xray_dialog(
                view,
                xray,
                palette,
                |v, sec, cx| v.jump(sec, cx),
                window,
                cx,
            );
        }
    }

    fn handle_link_click(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(src) = url.strip_prefix("img:") {
            crate::dialogs::open_image_dialog(
                src.to_string(),
                std::sync::Arc::clone(&self.image_cache),
                window,
                cx,
            );
            return;
        }
        let (path_part, frag) = match url.split_once('#') {
            Some((p, f)) => (p, Some(f)),
            None => (url, None),
        };
        if let Some(frag) = frag
            && let Some(book) = &self.book
        {
            let mut found = book
                .footnotes_for_section(self.current)
                .into_iter()
                .find(|f| f.target_id == frag || f.id == frag || f.href.ends_with(frag));
            if found.is_none()
                && !path_part.is_empty()
                && let Ok(sec) = book.get_section_by_href(path_part)
            {
                found = book
                    .footnotes_for_section(sec.index)
                    .into_iter()
                    .find(|f| f.target_id == frag || f.id == frag);
            }
            if let Some(f) = found {
                let body = if f.plain_text.trim().is_empty() {
                    f.html_content.clone()
                } else {
                    f.plain_text.clone()
                };
                let pos = self.last_link_pos.lock().ok().and_then(|g| *g);
                self.footnote_popover = Some((format!("Footnote {}", f.label), body, pos));
                cx.notify();
                return;
            }
        }
        if !path_part.is_empty()
            && let Some(book) = &self.book
            && let Ok(sec) = book.get_section_by_href(path_part)
        {
            let idx = sec.index;
            self.jump(idx, cx);
        }
    }

    fn submit_passphrase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pp = self.passphrase_input.read(cx).value().to_string();
        if pp.trim().is_empty() {
            return;
        }
        if let Some(path) = self.passphrase_pending.clone() {
            self.open_file_inner(path, Some(pp), window, cx);
            cx.notify();
        }
    }

    fn cancel_passphrase(&mut self, cx: &mut Context<Self>) {
        self.passphrase_pending = None;
        self.passphrase_error.clear();
        cx.notify();
    }

    fn book_info_body(&self) -> Option<String> {
        let book = self.book.as_ref()?;
        let recent = self.book_path.as_ref().and_then(|path| {
            let key = path.to_string_lossy().to_string();
            self.state.recent.iter().find(|r| r.path == key)
        });
        Some(format_book_info(book, self.current, self.rtl_mode, recent))
    }

    fn validation_body(&self) -> Option<String> {
        self.book.as_deref().map(format_validation)
    }

    fn adjust_font_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.font_size = (self.font_size + delta).clamp(10.0, 40.0);
        self.sync_state();
        cx.notify();
    }
    fn adjust_line_height(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.line_height = (self.line_height + delta).clamp(1.0, 2.5);
        self.sync_state();
        cx.notify();
    }
    fn adjust_margin(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.margin = (self.margin + delta).clamp(0.0, 96.0);
        self.sync_state();
        cx.notify();
    }
    fn adjust_width(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.max_width = (self.max_width + delta).clamp(400.0, 1400.0);
        self.sync_state();
        cx.notify();
    }
    fn adjust_wpm(&mut self, delta: i32, cx: &mut Context<Self>) {
        let cur = self.state.wpm as i32;
        self.state.wpm = (cur + delta).clamp(80, 800) as u32;
        self.cached_book_progress = self
            .book
            .as_ref()
            .and_then(|b| b.book_progress(self.current, 0, Some(self.state.wpm)).ok());
        self.save_state();
        cx.notify();
    }

    fn toggle_zen_mode(&mut self, cx: &mut Context<Self>) {
        self.zen_mode = !self.zen_mode;
        cx.notify();
    }
    pub(crate) fn set_theme(&mut self, theme: &str, cx: &mut Context<Self>) {
        dev_log!("set_theme: {theme}");
        self.theme = theme.to_string();
        self.dark = is_dark_theme(&self.theme);
        let palette = self.theme_palette();
        let want_dark = is_palette_dark(&self.theme, &palette);
        if self.synced_dark_mode != Some(want_dark) {
            self.synced_dark_mode = Some(want_dark);
            Theme::change(
                if want_dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                None,
                cx,
            );
        }
        self.sync_state();
        self.load_current(cx);
        cx.notify();
    }
    fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        let next = match self.theme.as_str() {
            "Light" => "Dark",
            "Dark" => "Sepia",
            "Sepia" => "Nord",
            "Nord" => "Solarized",
            "Solarized" => "Solarized Dark",
            "Solarized Dark" => "E-Ink",
            "E-Ink" => "OLED Black",
            "OLED Black" => "Custom",
            _ => "Light",
        };
        self.set_theme(next, cx);
    }
    pub(crate) fn filtered_recent_books(&self, q: &str) -> Vec<RecentBook> {
        let mut recent = self.state.recent.clone();
        match self.library_sort {
            1 => recent.sort_by_key(|a| a.title.to_lowercase()),
            2 => recent.sort_by_key(|a| a.path.to_lowercase()),
            _ => {}
        }
        recent
            .into_iter()
            .filter(|r| {
                if self.library_favorites_only && !r.favorite {
                    return false;
                }
                match self.library_shelf_filter {
                    1 if r.status == "finished" || r.status == "want" => return false,
                    2 if !r.favorite => return false,
                    3 if r.status != "finished" && !(r.total > 0 && r.section + 1 >= r.total) => {
                        return false;
                    }
                    4 if r.status != "want" => return false,
                    _ => {}
                }
                q.is_empty()
                    || r.title.to_lowercase().contains(q)
                    || r.author.to_lowercase().contains(q)
                    || r.path.to_lowercase().contains(q)
            })
            .collect()
    }

    pub(crate) fn open_quick_look(
        &mut self,
        book: RecentBook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        dev_log!("open_quick_look: {}", book.path);
        let palette = self.theme_palette();
        let cover = cover_for(&self.covers, &book);
        let view = cx.entity().clone();
        crate::dialogs::open_quick_look_sheet(
            view,
            book,
            cover,
            palette,
            |v, path, window, cx| v.open_file(path, window, cx),
            window,
            cx,
        );
    }

    pub(crate) fn apply_reading_profile(
        &mut self,
        profile: ReadingProfile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.font_family = profile.font_family.to_string();
        let font_val = self.font_family.clone();
        self.font_state.update(cx, |s, cx| {
            s.set_selected_value(&font_val, window, cx);
        });
        self.font_size = profile.font_size;
        self.line_height = profile.line_height;
        self.max_width = profile.max_width;
        self.hyphenation = profile.hyphenation;
        self.bionic_reading = profile.bionic_reading;
        self.set_theme(profile.theme, cx);
    }

    pub(crate) fn toggle_split_pane(&mut self, cx: &mut Context<Self>) {
        self.split_pane_open = !self.split_pane_open;
        if self.split_pane_open {
            self.split_section = self.current;
        }
        dev_log!(
            "toggle_split_pane: open={} section={}",
            self.split_pane_open,
            self.split_section
        );
        cx.notify();
    }

    pub(crate) fn close_book_tab(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ix >= self.open_tabs.len() {
            return;
        }
        let was_active = ix == self.active_tab;
        self.open_tabs.remove(ix);
        if self.open_tabs.is_empty() {
            self.active_tab = 0;
            window.set_window_title("eParna");
            self.go_library(cx);
            return;
        }
        if was_active {
            let next_ix = ix.min(self.open_tabs.len() - 1);
            self.active_tab = next_ix;
            let next_path = self.open_tabs[next_ix].path.clone();
            self.open_file(next_path, window, cx);
        } else if ix < self.active_tab {
            self.active_tab = self.active_tab.saturating_sub(1);
            cx.notify();
        } else {
            cx.notify();
        }
    }

    fn toggle_rtl(&mut self, cx: &mut Context<Self>) {
        self.rtl_mode = !self.rtl_mode;
        cx.notify();
    }

    fn export_sync_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_state();
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("eparna-sync.json")
            .add_filter("JSON", &["json"])
            .save_file()
        {
            let sync = build_sync_state(&self.state);
            match serde_json::to_string_pretty(&sync)
                .map_err(|e| e.to_string())
                .and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string()))
            {
                Ok(()) => notify_simple(window, cx, "Sync exported", format!("{}", path.display())),
                Err(e) => notify_simple(window, cx, "Sync export failed", e),
            }
        }
        cx.notify();
    }

    fn import_sync_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        {
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    serde_json::from_str::<ebook_rs::SyncState>(&s).map_err(|e| e.to_string())
                }) {
                Ok(remote) => {
                    let count = merge_sync_state(&mut self.state, &remote);
                    self.save_state();
                    notify_simple(
                        window,
                        cx,
                        "Sync merged",
                        format!("Updated {count} book(s)"),
                    );
                }
                Err(e) => notify_simple(window, cx, "Sync import failed", e),
            }
        }
        cx.notify();
    }

    fn export_koreader_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_state();
        let Some(cur_path) = self
            .book_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
        else {
            notify_simple(
                window,
                cx,
                "KOReader export",
                "Open a book first".to_string(),
            );
            return;
        };
        if let Some(kr) = export_koreader_progress(&self.state, &cur_path, "eParna")
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name("koreader-progress.json")
                .add_filter("JSON", &["json"])
                .save_file()
        {
            match serde_json::to_string_pretty(&kr)
                .map_err(|e| e.to_string())
                .and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string()))
            {
                Ok(()) => notify_simple(
                    window,
                    cx,
                    "KOReader progress exported",
                    format!("{}", path.display()),
                ),
                Err(e) => notify_simple(window, cx, "KOReader export failed", e),
            }
        }
        cx.notify();
    }

    fn import_koreader_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        {
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    serde_json::from_str::<ebook_rs::KoreaderProgress>(&s)
                        .map_err(|e| e.to_string())
                }) {
                Ok(kr) => {
                    let updated = import_koreader_progress(&mut self.state, &kr);
                    self.save_state();
                    notify_simple(
                        window,
                        cx,
                        "KOReader progress imported",
                        if updated {
                            "Reading position updated".into()
                        } else {
                            "No matching book in library".into()
                        },
                    );
                }
                Err(e) => notify_simple(window, cx, "KOReader import failed", e),
            }
        }
        cx.notify();
    }

    fn cycle_highlight_color(&mut self, cx: &mut Context<Self>) {
        self.highlight_color = match self.highlight_color.as_str() {
            "yellow" => "green".into(),
            "green" => "blue".into(),
            "blue" => "pink".into(),
            "pink" => "purple".into(),
            _ => "yellow".into(),
        };
        cx.notify();
    }
    pub(crate) fn cycle_book_status(&mut self, path: String, cx: &mut Context<Self>) {
        if let Some(r) = self.state.recent.iter_mut().find(|r| r.path == path) {
            r.status = match r.status.as_str() {
                "reading" => "finished".into(),
                "finished" => "want".into(),
                "want" => "reading".into(),
                _ => "reading".into(),
            };
            self.save_state();
            cx.notify();
        }
    }
    pub(crate) fn show_about_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let about = format!(
            "eParna v{}\n{}\n\n\
            Built in pure Rust with ebook-rs & gpui-kit (gpui-fast).\n\
            Supports 25+ ebook & document formats (EPUB, KEPUB, KFX, MOBI, AZW3, FB2, LIT, PDF, CBZ, DOCX, ODT, RTF, HTML, Markdown, Typst, LaTeX, and more).\n\n\
            Author: {}\n\
            License: MIT\n\
            Repository: {}",
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_DESCRIPTION"),
            env!("CARGO_PKG_AUTHORS"),
            env!("CARGO_PKG_REPOSITORY"),
        );
        self.show_modal("About eParna", about, window, cx);
    }

    fn show_shortcuts_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let help = "\
Keyboard Shortcuts:

Navigation:
  â†’ / PgDown / Space   Next section (or Previous in Manga RTL)
  â† / PgUp / Shift+Spc Previous section (or Next in Manga RTL)
  Alt + â† / Backspace  Jump back to previous location
  Home                 Jump to beginning of book
  End                  Jump to end of book
  Ctrl + O             Open book file
  Ctrl + L             Return to Library
  z                    Toggle Zen / Distraction-free reading mode
  F11                  Toggle Fullscreen
  Esc                  Close dialog / exit Zen mode / return to library

Reading & Display:
  + / =                Increase font size
  - / _                Decrease font size
  m                    Cycle theme (Light, Dark, OLED Black, Sepia, Nord, Solarized, E-Ink)
  r                    Toggle Manga / RTL reading flow
  Ctrl + F             Find in current chapter
  v                    Read aloud / Stop OS Text-to-Speech

Sidebars & Panels:
  Ctrl + \\            Toggle sidebar visibility
  t                    Table of Contents sidebar
  s                    Search in book sidebar
  a                    Annotations & Highlights sidebar
  d                    Dictionary & Reference sidebar
  b / Ctrl + B         Toggle Bookmark for current section
  p / Ctrl + P         Toggle Typography & Reading Settings popover
  Ctrl + C             Copy selected text
  ? / F1               This Keyboard Shortcuts cheatsheet";

        self.show_modal("Keyboard shortcuts", help.into(), window, cx);
    }
    fn toggle_two_page(&mut self, cx: &mut Context<Self>) {
        self.two_page = !self.two_page;
        if self.two_page {
            if self.cached_dom2.is_none()
                && let Some(book) = &self.book
                && let Ok(sec2) = book.get_section(self.current + 1)
            {
                self.cached_dom2 = Some((
                    self.current + 1,
                    prepare_section_dom(
                        &sec2.processed_html,
                        book,
                        &sec2.full_path,
                        sanitize_theme_for(&self.theme),
                        self.bionic_reading,
                    ),
                ));
            }
        } else {
            self.cached_dom2 = None;
        }
        self.prepared_render_cache
            .borrow_mut()
            .remove(&(self.current + 1));
        self.sync_state();
        cx.notify();
    }
    fn reset_display(&mut self, cx: &mut Context<Self>) {
        let d = PersistedState::default();
        self.font_size = d.font_size;
        self.line_height = d.line_height;
        self.margin = d.margin;
        self.max_width = d.max_width;
        self.font_family = d.font_family;
        self.theme = d.theme;
        self.dark = d.dark;
        self.two_page = d.two_page;
        self.bionic_reading = d.bionic_reading;
        self.paginated_mode = d.paginated_mode;
        self.hyphenation = d.hyphenation;
        self.sync_state();
        self.load_current(cx);
        cx.notify();
    }

    fn export_book_as(
        &mut self,
        label: &str,
        ext: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = &self.book else {
            return;
        };
        let stem = sanitize_filename(&book.metadata().title);
        let filter_ext = match ext {
            "kepub.epub" => "epub",
            "webpub.json" => "json",
            _ => ext,
        };
        let chosen = rfd::FileDialog::new()
            .set_file_name(format!("{stem}.{ext}"))
            .add_filter(label, &[filter_ext])
            .save_file();
        let Some(path) = chosen else {
            return;
        };
        let book_clone = std::sync::Arc::clone(book);
        let label_s = label.to_string();
        self.busy_message = Some(format!("Exporting {label_s}â€¦"));
        cx.notify();
        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let res = bg
                .spawn(async move {
                    let opts = default_export_options();
                    let pipeline = default_export_pipeline();
                    let bytes =
                        export_book_bytes_with_pipeline(&book_clone, &path, &opts, &pipeline)
                            .map_err(|e| e.to_string())?;
                    let n = bytes.len();
                    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                    Ok::<_, String>((path, n))
                })
                .await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.busy_message = None;
                match res {
                    Ok((path, n)) => notify_simple(
                        window,
                        cx,
                        "Exported Book",
                        format!("{} ({n} bytes)", path.display()),
                    ),
                    Err(e) => notify_simple(window, cx, "Export failed", e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_book_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = &self.book else {
            return;
        };
        let stem = sanitize_filename(&book.metadata().title);
        let chosen = rfd::FileDialog::new()
            .set_file_name(format!("{stem}.epub"))
            .add_filter("EPUB 3", &["epub"])
            .add_filter("Kobo KEPUB", &["kepub.epub", "kepub"])
            .add_filter("Amazon KFX", &["kfx"])
            .add_filter("Kindle MOBI", &["mobi"])
            .add_filter("Kindle AZW3", &["azw3"])
            .add_filter("PDF Document", &["pdf"])
            .add_filter("Markdown", &["md"])
            .add_filter("Plain Text", &["txt"])
            .add_filter("HTML5", &["html"])
            .add_filter("Word DOCX", &["docx"])
            .add_filter("OpenDocument ODT", &["odt"])
            .add_filter("Rich Text RTF", &["rtf"])
            .add_filter("FictionBook 2", &["fb2"])
            .add_filter("PowerPoint PPTX", &["pptx"])
            .add_filter("LaTeX", &["tex"])
            .add_filter("Typst", &["typ"])
            .add_filter("AsciiDoc", &["adoc"])
            .add_filter("Org-mode", &["org"])
            .add_filter("reStructuredText", &["rst"])
            .add_filter("HTMLZ / TXTZ", &["htmlz", "txtz"])
            .add_filter("OEB / ZIP", &["oeb", "zip"])
            .add_filter(
                "Legacy (LIT/PDB/PMLZ/RB/TCR)",
                &["lit", "pdb", "pmlz", "rb", "tcr"],
            )
            .add_filter("RAG Chunks JSON", &["json"])
            .save_file();
        let Some(path) = chosen else {
            return;
        };
        let book_clone = std::sync::Arc::clone(book);
        self.busy_message = Some("Exporting bookâ€¦".into());
        cx.notify();
        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let res = bg
                .spawn(async move {
                    let opts = default_export_options();
                    let pipeline = default_export_pipeline();
                    let bytes =
                        export_book_bytes_with_pipeline(&book_clone, &path, &opts, &pipeline)
                            .map_err(|e| e.to_string())?;
                    let n = bytes.len();
                    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                    Ok::<_, String>((path, n))
                })
                .await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.busy_message = None;
                match res {
                    Ok((path, n)) => notify_simple(
                        window,
                        cx,
                        "Exported Book",
                        format!("{} ({n} bytes)", path.display()),
                    ),
                    Err(e) => notify_simple(window, cx, "Export failed", e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn optimize_epub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = &self.book else {
            return;
        };
        let stem = sanitize_filename(&book.metadata().title);
        let chosen = rfd::FileDialog::new()
            .set_file_name(format!("{stem}.optimized.epub"))
            .add_filter("EPUB 3", &["epub"])
            .save_file();
        let Some(path) = chosen else {
            return;
        };
        let book_clone = std::sync::Arc::clone(book);
        self.busy_message = Some("Optimizing EPUB 3â€¦".into());
        cx.notify();
        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let res = bg
                .spawn(async move {
                    let (bytes, report) =
                        optimize_book_epub3(&book_clone).map_err(|e| e.to_string())?;
                    let n = bytes.len();
                    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                    Ok::<_, String>((path, n, report))
                })
                .await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.busy_message = None;
                match res {
                    Ok((path, n, report)) => notify_simple(
                        window,
                        cx,
                        "Saved Optimized EPUB",
                        format!(
                            "{} ({n} bytes \u{00b7} saved {} B, {} deduped assets, {} purged CSS rules)",
                            path.display(),
                            report.saved_bytes,
                            report.deduplicated_assets_count,
                            report.purged_css_rules_count
                        ),
                    ),
                    Err(e) => notify_simple(window, cx, "Optimize failed", e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn citations_body(&self) -> Option<String> {
        self.book.as_deref().map(format_citations)
    }

    fn annotations_to_markdown(&self, title: &str, author: &str) -> String {
        format_annotations_markdown(title, author, &self.annotations)
    }

    fn copy_annotations_markdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self
            .book
            .as_ref()
            .map(|b| b.metadata().title.clone())
            .unwrap_or_else(|| "Untitled".into());
        let author = self
            .book
            .as_ref()
            .map(|b| b.metadata().creator().to_string())
            .unwrap_or_default();
        let md = self.annotations_to_markdown(&title, &author);
        cx.write_to_clipboard(ClipboardItem::new_string(md));
        self.selection_status = "Copied notes to clipboard as Markdown".into();
        notify_simple(
            window,
            cx,
            "Copied Notes",
            "Formatted Markdown notes copied to clipboard".into(),
        );
    }

    fn export_annotations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self
            .book
            .as_ref()
            .map(|b| b.metadata().title.clone())
            .unwrap_or_else(|| "Untitled".into());
        let author = self
            .book
            .as_ref()
            .map(|b| b.metadata().creator().to_string())
            .unwrap_or_default();
        let filename = format!(
            "{}_notes.md",
            title
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == ' ' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
        );
        let chosen = rfd::FileDialog::new()
            .set_file_name(&filename)
            .add_filter("Markdown", &["md", "markdown"])
            .add_filter("W3C Web Annotations (JSON)", &["json"])
            .save_file();
        if let Some(path) = chosen {
            let is_json = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"));
            if is_json && let Some(book) = &self.book {
                match format_annotations_w3c_json(book, &self.annotations, &self.bookmarks) {
                    Ok(json) => {
                        let ok = std::fs::write(&path, json).is_ok();
                        notify_simple(
                            window,
                            cx,
                            if ok {
                                "Saved W3C Annotations"
                            } else {
                                "Export Failed"
                            },
                            format!("{}", path.display()),
                        );
                    }
                    Err(e) => notify_simple(window, cx, "Export Failed", e),
                }
            } else {
                let out = self.annotations_to_markdown(&title, &author);
                let ok = std::fs::write(&path, out).is_ok();
                notify_simple(
                    window,
                    cx,
                    if ok { "Saved Notes" } else { "Export Failed" },
                    format!("{}", path.display()),
                );
            }
        }
    }

    fn export_search_results_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = &self.book else {
            return;
        };
        if self.search_results.is_empty() {
            return;
        }
        let filename = format!("{}_search.json", sanitize_filename(&book.metadata().title));
        let chosen = rfd::FileDialog::new()
            .set_file_name(&filename)
            .add_filter("Readium Search JSON", &["json"])
            .save_file();
        if let Some(path) = chosen {
            match book.to_readium_search_json(&self.search_results, &self.active_search_query) {
                Ok(json) => {
                    let ok = std::fs::write(&path, json).is_ok();
                    notify_simple(
                        window,
                        cx,
                        if ok {
                            "Saved Readium Search JSON"
                        } else {
                            "Export Failed"
                        },
                        format!("{}", path.display()),
                    );
                }
                Err(e) => notify_simple(window, cx, "Export Failed", e.to_string()),
            }
        }
    }

    fn export_annotations_w3c_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = &self.book else {
            return;
        };
        let filename = format!(
            "{}_annotations.json",
            sanitize_filename(&book.metadata().title)
        );
        let chosen = rfd::FileDialog::new()
            .set_file_name(&filename)
            .add_filter("W3C Web Annotations (JSON)", &["json"])
            .save_file();
        if let Some(path) = chosen {
            match format_annotations_w3c_json(book, &self.annotations, &self.bookmarks) {
                Ok(json) => {
                    let ok = std::fs::write(&path, json).is_ok();
                    notify_simple(
                        window,
                        cx,
                        if ok {
                            "Saved W3C Annotations"
                        } else {
                            "Export Failed"
                        },
                        format!("{}", path.display()),
                    );
                }
                Err(e) => notify_simple(window, cx, "Export Failed", e),
            }
        }
    }
}

impl Render for ReaderView {
    #[allow(refining_impl_trait)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.theme_palette();
        let (bg, fg) = (palette.bg, palette.fg);
        if self.show_library {
            return self.render_library(window, cx, palette);
        }

        let max_scroll_y: f32 = self.scroll_handle.max_offset().y.into();
        if let Some(frac) = self.pending_scroll_fraction
            && max_scroll_y > 1.0
        {
            self.scroll_handle
                .set_offset(point(px(0.0), px(-(frac * max_scroll_y))));
            self.pending_scroll_fraction = None;
        }
        let cur_scroll_y: f32 = (-self.scroll_handle.offset().y).into();
        let scroll_frac = if max_scroll_y > 1.0 {
            (cur_scroll_y / max_scroll_y).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let live_progress = if self.section_end_pct > self.section_start_pct {
            (self.section_start_pct + scroll_frac * (self.section_end_pct - self.section_start_pct))
                .clamp(0.0, 100.0)
        } else {
            self.cached_progress
        };

        let mut status_left_parts: Vec<String> = Vec::new();
        let mut status_time_parts: Vec<String> = Vec::new();
        if let Some(b) = &self.book {
            status_left_parts.push(format!("Sec {}/{}", self.current + 1, b.sections().len()));
            if self.rtl_mode {
                status_left_parts.push("RTL".into());
            }
            if let Some(page) = self
                .cached_book_progress
                .as_ref()
                .and_then(|bp| bp.page_label.as_deref())
                .map(|p| format!("p. {p}"))
                .or_else(|| current_page_label(b, self.current))
                .or_else(|| {
                    if self.ade_pages.is_empty() {
                        None
                    } else {
                        ebook_rs::Locations::ade_page_for_position(&self.ade_pages, self.current, 0)
                            .map(|p| format!("p. {p}/{}", self.ade_pages.len()))
                    }
                })
            {
                status_left_parts.push(page);
            }
            if let Some(bp) = &self.cached_book_progress {
                if bp.total_locations > 0 {
                    status_left_parts.push(format!("Loc {}/{}", bp.location, bp.total_locations));
                }
                let sec_words = self.cached_word_count;
                if sec_words > 0 {
                    let rem_words = ((1.0 - scroll_frac) * sec_words as f32).round() as usize;
                    let ch_mins = (bp.chapter_time_left_minutes * (1.0 - scroll_frac))
                        .ceil()
                        .max(1.0) as usize;
                    status_time_parts.push(format!(
                        "{rem_words} words \u{00b7} ~{ch_mins}m left in ch."
                    ));
                }
                let book_mins = (bp.book_time_left_minutes
                    - bp.chapter_time_left_minutes * scroll_frac)
                    .max(0.0)
                    .round() as usize;
                if book_mins >= 60 {
                    status_time_parts.push(format!(
                        "~{}h {}m left in book",
                        book_mins / 60,
                        book_mins % 60
                    ));
                } else if book_mins > 0 {
                    status_time_parts.push(format!("~{book_mins}m left in book"));
                }
            } else {
                let wpm = (self.state.wpm.max(100) as f32).max(100.0);
                let sec_words = self.cached_word_count;
                if sec_words > 0 {
                    let rem_words = ((1.0 - scroll_frac) * sec_words as f32).round() as usize;
                    let sec_mins = ((rem_words as f32 / wpm).ceil() as usize).max(1);
                    status_time_parts.push(format!(
                        "{rem_words} words \u{00b7} ~{sec_mins}m left in ch."
                    ));
                }
                let total_sections = b.sections().len();
                if total_sections > self.current + 1 && sec_words > 0 {
                    let rem_sec = total_sections - (self.current + 1);
                    let rem_mins =
                        (((rem_sec * sec_words.max(180)) as f32 / wpm).round() as usize).max(1);
                    if rem_mins >= 60 {
                        status_time_parts.push(format!(
                            "~{}h {}m in book",
                            rem_mins / 60,
                            rem_mins % 60
                        ));
                    } else {
                        status_time_parts.push(format!("~{rem_mins}m in book"));
                    }
                }
            }
            let mins = self.reading_start.elapsed().as_secs() / 60;
            if mins > 0 {
                status_time_parts.push(format!("{mins}m session"));
            }
        } else {
            status_left_parts.push("No book open".into());
        }
        let status_left = status_left_parts.join("  \u{00b7}  ");
        let status_center = status_time_parts.join("  \u{00b7}  ");
        let font_size = self.font_size;
        let margin = self.margin;
        let max_width = self.max_width;
        let line_height = self.line_height;
        let column_px = (max_width - 2.0 * margin).max(160.0);
        if (column_px - self.cached_column_px).abs() > 0.5 {
            self.cached_column_px = column_px;
            self.cached_constrained_html = constrain_images(&self.html, column_px);
        }
        let html = self.cached_constrained_html.clone();
        let progress = live_progress;

        let on_prev = cx.listener(|view, _ev, _w, cx| view.prev(cx));
        let on_next = cx.listener(|view, _ev, _w, cx| view.next(cx));
        let on_bm = cx.listener(|view, _ev, window, cx| view.toggle_bookmark(window, cx));
        let on_highlight =
            cx.listener(|view, _ev, window, cx| view.highlight_selection(window, cx));
        let on_lib = cx.listener(|view, _ev, window, cx| {
            window.set_window_title("eParna");
            view.go_library(cx);
        });

        let sidebar = self.render_sidebar(palette, window, cx);
        let sb_selected_idx = match self.sidebar_mode {
            SidebarMode::Contents => 0,
            SidebarMode::Bookmarks => 1,
            SidebarMode::Annotations => 2,
            SidebarMode::Search => 3,
            SidebarMode::Footnotes => 4,
            SidebarMode::Dictionary => 5,
        };
        let sb_title = match self.sidebar_mode {
            SidebarMode::Contents => format!("Contents \u{00b7} {}", self.toc_items.len()),
            SidebarMode::Bookmarks => format!("Bookmarks \u{00b7} {}", self.bookmarks.len()),
            SidebarMode::Annotations => format!("Notes \u{00b7} {}", self.annotations.len()),
            SidebarMode::Search => {
                if self.search_results.is_empty() {
                    "Search".to_string()
                } else {
                    format!("Search \u{00b7} {}", self.search_results.len())
                }
            }
            SidebarMode::Footnotes => format!("Footnotes \u{00b7} {}", self.cached_footnotes.len()),
            SidebarMode::Dictionary => "Dictionary".to_string(),
        };

        let sidebar_tabs = TabBar::new("sidebar-tabs")
            .segmented()
            .small()
            .w_full()
            .selected_index(sb_selected_idx)
            .on_click(cx.listener(|view, &idx, _, cx| {
                view.sidebar_mode = match idx {
                    0 => SidebarMode::Contents,
                    1 => SidebarMode::Bookmarks,
                    2 => SidebarMode::Annotations,
                    3 => SidebarMode::Search,
                    4 => SidebarMode::Footnotes,
                    _ => SidebarMode::Dictionary,
                };
                cx.notify();
            }))
            .child(Tab::new().icon(IconName::BookOpen).aria_label("Contents"))
            .child(Tab::new().icon(IconName::Star).aria_label("Bookmarks"))
            .child(Tab::new().icon(IconName::FileText).aria_label("Notes"))
            .child(Tab::new().icon(IconName::Search).aria_label("Search"))
            .child(Tab::new().icon(IconName::Info).aria_label("Footnotes"))
            .child(Tab::new().icon(IconName::Globe).aria_label("Dictionary"));

        let sidebar_buttons = v_flex()
            .w_full()
            .border_b_1()
            .border_color(palette.border)
            .child(div().px_2().pt_2().pb_1().child(sidebar_tabs))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .px_3()
                    .py_1p5()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.muted)
                            .child(sb_title),
                    )
                    .child(
                        h_flex()
                            .gap_0p5()
                            .items_center()
                            .child(
                                Button::new("sb-narrow")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Minus)
                                    .tooltip("Narrow sidebar")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.sidebar_width = (view.sidebar_width - 24.0).max(180.0);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("sb-wide")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Plus)
                                    .tooltip("Widen sidebar")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.sidebar_width = (view.sidebar_width + 24.0).min(440.0);
                                        cx.notify();
                                    })),
                            ),
                    ),
            );

        let is_bm = self.bookmarks.contains(&self.current);
        let is_dark = is_palette_dark(&self.theme, &palette);
        let back_btn = self.nav_history.last().map(|&last_sec| {
            Button::new("jump_back")
                .small()
                .ghost()
                .icon(IconName::ArrowLeft)
                .label(format!("Sec {}", last_sec + 1))
                .tooltip("Jump back (Alt+\u{2190} / Backspace)")
                .on_click(cx.listener(|v, _, _, cx| v.jump_back(cx)))
                .into_any_element()
        });

        let sb_toggle_btn = {
            let b = Button::new("toggle-sb")
                .small()
                .icon(if self.sidebar_open {
                    IconName::PanelLeftClose
                } else {
                    IconName::PanelLeftOpen
                })
                .tooltip("Toggle sidebar (Ctrl+\\)");
            let b = if self.sidebar_open {
                b.outline()
            } else {
                b.ghost()
            };
            b.on_click(cx.listener(|v, _, _, cx| {
                v.sidebar_open = !v.sidebar_open;
                cx.notify();
            }))
        };

        let mut left_controls = h_flex().gap_1().items_center().child(sb_toggle_btn).child(
            Button::new("library")
                .small()
                .ghost()
                .icon(IconName::BookOpen)
                .label("Library")
                .tooltip("Back to library (Ctrl+L)")
                .on_click(on_lib),
        );

        if let Some(btn) = back_btn {
            left_controls = left_controls.child(btn);
        }

        let current_chapter_title = self
            .active_toc_index
            .and_then(|idx| self.toc_items.get(idx))
            .or_else(|| {
                self.toc_items
                    .iter()
                    .find(|item| item.section_index == self.current)
            })
            .map(|item| truncate(item.label.trim(), 34));

        let book_title_short = self
            .book
            .as_ref()
            .map(|b| truncate(&b.metadata().title, 36))
            .unwrap_or_default();

        let header_title_el = match &current_chapter_title {
            Some(ch) if !ch.is_empty() && ch != &book_title_short => h_flex()
                .flex_1()
                .min_w_0()
                .justify_center()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .child(book_title_short),
                )
                .child(div().text_sm().text_color(palette.muted).child("\u{00b7}"))
                .child(div().text_sm().text_color(palette.muted).child(ch.clone()))
                .into_any_element(),
            _ => div()
                .flex_1()
                .min_w_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .child(book_title_short),
                )
                .into_any_element(),
        };

        let find_btn = {
            let b = Button::new("find-btn")
                .small()
                .icon(IconName::Search)
                .tooltip("Find in chapter (Ctrl+F)");
            let b = if self.show_find_bar {
                b.outline()
            } else {
                b.ghost()
            };
            b.on_click(cx.listener(|v, _, _, cx| {
                v.show_find_bar = !v.show_find_bar;
                cx.notify();
            }))
        };

        let aa_btn = Button::new("aa")
            .small()
            .ghost()
            .icon(IconName::ALargeSmall)
            .tooltip("Appearance & typography (P)");

        let rtl_mode = self.rtl_mode;
        let more_btn = Button::new("more")
            .small()
            .ghost()
            .icon(IconName::Ellipsis)
            .tooltip("Book actions & navigation")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                menu.label("Book")
                    .menu_with_icon("Book info\u{2026}", IconName::Info, Box::new(BookInfo))
                    .menu_with_icon(
                        "X-Ray entities\u{2026}",
                        IconName::Search,
                        Box::new(ShowXRay),
                    )
                    .menu_with_icon(
                        "Validate structure\u{2026}",
                        IconName::Check,
                        Box::new(ValidateBook),
                    )
                    .menu_with_icon(
                        "Citations\u{2026}",
                        IconName::FileText,
                        Box::new(ShowCitations),
                    )
                    .menu_with_icon(
                        "Export / Convert\u{2026}",
                        IconName::BookOpen,
                        Box::new(OpenExport),
                    )
                    .menu_with_icon(
                        "Optimize EPUB\u{2026}",
                        IconName::RotateCw,
                        Box::new(OptimizeEpub),
                    )
                    .menu_with_icon(
                        "Export notes\u{2026}",
                        IconName::FileText,
                        Box::new(ExportNotes),
                    )
                    .separator()
                    .label("Reading & Window")
                    .menu_with_icon("Copy selection", IconName::Copy, Box::new(CopySelection))
                    .menu_with_check("Reading flow: RTL", rtl_mode, Box::new(ToggleRtl))
                    .menu_with_icon(
                        "Open file\u{2026}",
                        IconName::FolderOpen,
                        Box::new(OpenFile),
                    )
                    .menu_with_icon("Fullscreen", IconName::Maximize, Box::new(ToggleFullscreen))
                    .menu("New window", Box::new(NewWindow))
                    .separator()
                    .label("Sync")
                    .menu_with_icon(
                        "Export sync JSON\u{2026}",
                        IconName::Copy,
                        Box::new(ExportSync),
                    )
                    .menu_with_icon(
                        "Import sync JSON\u{2026}",
                        IconName::FolderOpen,
                        Box::new(ImportSync),
                    )
                    .menu_with_icon(
                        "Export KOReader progress\u{2026}",
                        IconName::Copy,
                        Box::new(ExportKoreader),
                    )
                    .menu_with_icon(
                        "Import KOReader progress\u{2026}",
                        IconName::FolderOpen,
                        Box::new(ImportKoreader),
                    )
                    .separator()
                    .menu_with_icon(
                        "Keyboard shortcuts",
                        IconName::Info,
                        Box::new(ShowShortcuts),
                    )
            });

        let tts_btn = {
            let b = if self.tts_speaking {
                Button::new("tts-btn")
                    .small()
                    .outline()
                    .icon(IconName::Square)
                    .label("Stop")
            } else {
                Button::new("tts-btn").small().ghost().icon(IconName::Play)
            }
            .tooltip("Read aloud / Stop Text-to-Speech (V)");
            b.on_click(cx.listener(|v, _, window, cx| v.toggle_tts(window, cx)))
        };

        let mut theme_grid = h_flex().gap_2().flex_wrap();
        for &(theme_name, short_label) in THEME_PRESETS {
            let selected = self.theme == theme_name;
            let name_owned = theme_name.to_string();
            let swatch_palette = theme_palette_for(theme_name, &self.custom_bg, &self.custom_fg);
            let on_sw = cx.listener(move |v, _, _, cx| v.set_theme(&name_owned, cx));
            theme_grid = theme_grid.child(theme_swatch(
                format!("th-sw-{theme_name}"),
                short_label,
                swatch_palette,
                selected,
                palette.fg,
                on_sw,
                window,
                cx,
            ));
        }

        let align_idx = match self.text_align.as_str() {
            "Left" => 1,
            "Justify" => 2,
            "Center" => 3,
            "Right" => 4,
            _ => 0,
        };

        let mut typography_popover = v_flex()
            .w(rems(22.0))
            .max_h(rems(32.0))
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(palette.surface)
            .text_color(palette.fg)
            .border_1()
            .border_color(palette.border)
            .shadow_lg()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(IconName::Palette)
                                    .small()
                                    .text_color(palette.muted),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Appearance & Typography"),
                            ),
                    )
                    .child(
                        Button::new("reset-display")
                            .xsmall()
                            .ghost()
                            .icon(IconName::RotateCw)
                            .label("Reset")
                            .tooltip("Reset typography to defaults")
                            .on_click(cx.listener(|v, _, _, cx| v.reset_display(cx))),
                    ),
            );
        let mut typo_body = v_flex().gap_3().child(theme_grid);
        if self.theme == "Custom" {
            typo_body = typo_body.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().text_color(palette.muted).child("Bg"))
                    .child(Input::new(&self.custom_bg_input).xsmall().w(rems(6.75)))
                    .child(div().text_xs().text_color(palette.muted).child("Fg"))
                    .child(Input::new(&self.custom_fg_input).xsmall().w(rems(6.75))),
            );
        }

        let mut profile_row = h_flex().gap_1().flex_wrap();
        for profile in READING_PROFILES {
            let active = self.theme == profile.theme
                && self.font_family == profile.font_family
                && (self.font_size - profile.font_size).abs() < 0.5
                && self.bionic_reading == profile.bionic_reading;
            let prof_copy = *profile;
            let btn = Button::new(format!("prof-{}", profile.id))
                .xsmall()
                .label(profile.label);
            let btn = if active { btn.outline() } else { btn.ghost() };
            profile_row = profile_row.child(btn.on_click(cx.listener(move |v, _, window, cx| {
                v.apply_reading_profile(prof_copy, window, cx);
            })));
        }

        typo_body = typo_body
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Profile"),
                    )
                    .child(profile_row),
            )
            .child(Separator::horizontal().color(palette.border))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Reading mode"),
                    )
                    .child(
                        TabBar::new("typo-mode")
                            .segmented()
                            .xsmall()
                            .selected_index(if self.paginated_mode { 1 } else { 0 })
                            .on_click(cx.listener(|v, &idx, _, cx| {
                                let want = idx == 1;
                                if v.paginated_mode != want {
                                    v.paginated_mode = want;
                                    v.current_page = 0;
                                    v.sync_state();
                                    cx.notify();
                                }
                            }))
                            .child(Tab::new().label("Scrolled"))
                            .child(Tab::new().label("Paginated")),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Layout"),
                    )
                    .child(
                        TabBar::new("typo-pages")
                            .segmented()
                            .xsmall()
                            .selected_index(if self.two_page { 1 } else { 0 })
                            .on_click(cx.listener(|v, &idx, _, cx| {
                                let want_two = idx == 1;
                                if v.two_page != want_two {
                                    v.toggle_two_page(cx);
                                }
                            }))
                            .child(Tab::new().label("Single"))
                            .child(Tab::new().label("Two-page")),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Alignment"),
                    )
                    .child(
                        TabBar::new("typo-align")
                            .segmented()
                            .xsmall()
                            .selected_index(align_idx)
                            .on_click(cx.listener(|v, &idx, _, cx| {
                                v.text_align = match idx {
                                    1 => "Left".to_string(),
                                    2 => "Justify".to_string(),
                                    3 => "Center".to_string(),
                                    4 => "Right".to_string(),
                                    _ => "Default".to_string(),
                                };
                                v.justify = v.text_align == "Left" || v.text_align == "Justify";
                                v.sync_state();
                                cx.notify();
                            }))
                            .child(Tab::new().label("Auto"))
                            .child(Tab::new().label("Left"))
                            .child(Tab::new().label("Justify"))
                            .child(Tab::new().label("Center"))
                            .child(Tab::new().label("Right")),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Hyphenation"),
                    )
                    .child(
                        TabBar::new("typo-hyphen")
                            .segmented()
                            .xsmall()
                            .selected_index(if self.hyphenation { 1 } else { 0 })
                            .on_click(cx.listener(|v, &idx, _, cx| {
                                let want = idx == 1;
                                if v.hyphenation != want {
                                    v.hyphenation = want;
                                    v.sync_state();
                                    cx.notify();
                                }
                            }))
                            .child(Tab::new().label("Off"))
                            .child(Tab::new().label("On")),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Bionic reading"),
                    )
                    .child(
                        TabBar::new("typo-bionic")
                            .segmented()
                            .xsmall()
                            .selected_index(if self.bionic_reading { 1 } else { 0 })
                            .on_click(cx.listener(|v, &idx, _, cx| {
                                let want = idx == 1;
                                if v.bionic_reading != want {
                                    v.bionic_reading = want;
                                    v.sync_state();
                                    v.load_current(cx);
                                    cx.notify();
                                }
                            }))
                            .child(Tab::new().label("Off"))
                            .child(Tab::new().label("On")),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Typeface"),
                    )
                    .child(
                        Select::new(&self.font_state)
                            .xsmall()
                            .w(rems(13.0))
                            .placeholder("Select typeface\u{2026}"),
                    ),
            )
            .child(Separator::horizontal().color(palette.border))
            .child(setting_row(
                "Font size",
                format!("{:.0} px", self.font_size),
                Button::new("fs-dec")
                    .xsmall()
                    .outline()
                    .icon(IconName::Minus)
                    .tooltip("Decrease font size (-)")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_font_size(-1.0, cx)))
                    .into_any_element(),
                Button::new("fs-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
                    .tooltip("Increase font size (+)")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_font_size(1.0, cx)))
                    .into_any_element(),
            ))
            .child(setting_row(
                "Line height",
                format!("{:.1}", self.line_height),
                Button::new("lh-dec")
                    .xsmall()
                    .outline()
                    .icon(IconName::Minus)
                    .tooltip("Decrease line height")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_line_height(-0.1, cx)))
                    .into_any_element(),
                Button::new("lh-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
                    .tooltip("Increase line height")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_line_height(0.1, cx)))
                    .into_any_element(),
            ))
            .child(setting_row(
                "Margin",
                format!("{:.0} px", self.margin),
                Button::new("mg-dec")
                    .xsmall()
                    .outline()
                    .icon(IconName::Minus)
                    .tooltip("Decrease page margin")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_margin(-4.0, cx)))
                    .into_any_element(),
                Button::new("mg-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
                    .tooltip("Increase page margin")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_margin(4.0, cx)))
                    .into_any_element(),
            ))
            .child(setting_row(
                "Text width",
                format!("{:.0} px", self.max_width),
                Button::new("mw-dec")
                    .xsmall()
                    .outline()
                    .icon(IconName::Minus)
                    .tooltip("Narrow text column")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_width(-40.0, cx)))
                    .into_any_element(),
                Button::new("mw-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
                    .tooltip("Widen text column")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_width(40.0, cx)))
                    .into_any_element(),
            ))
            .child(setting_row(
                "Reading speed",
                format!("{} wpm", self.state.wpm),
                Button::new("wpm-dec")
                    .xsmall()
                    .outline()
                    .icon(IconName::Minus)
                    .tooltip("Decrease reading speed")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_wpm(-20, cx)))
                    .into_any_element(),
                Button::new("wpm-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
                    .tooltip("Increase reading speed")
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_wpm(20, cx)))
                    .into_any_element(),
            ))
            .child(setting_row(
                "TTS speed",
                format!("{:.1}x", self.tts_rate),
                Button::new("tts-dec")
                    .xsmall()
                    .outline()
                    .icon(IconName::Minus)
                    .tooltip("Decrease TTS speed")
                    .on_click(cx.listener(|v, _, window, cx| v.adjust_tts_rate(-0.1, window, cx)))
                    .into_any_element(),
                Button::new("tts-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
                    .tooltip("Increase TTS speed")
                    .on_click(cx.listener(|v, _, window, cx| v.adjust_tts_rate(0.1, window, cx)))
                    .into_any_element(),
            ));

        typography_popover = typography_popover.child(
            div()
                .id("typo-pop-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .child(typo_body),
        );

        let aa_popover = Popover::new("aa-pop")
            .anchor(Anchor::TopRight)
            .trigger(aa_btn)
            .open(self.panel == Panel::Typography)
            .on_open_change(cx.listener(|v, open: &bool, _, cx| {
                v.panel = if *open {
                    Panel::Typography
                } else {
                    Panel::None
                };
                cx.notify();
            }))
            .child(typography_popover);

        let split_btn = {
            let b = Button::new("split-btn")
                .small()
                .icon(IconName::LayoutDashboard)
                .tooltip("Toggle split-pane comparison (Ctrl+Shift+S)");
            let b = if self.split_pane_open {
                b.outline()
            } else {
                b.ghost()
            };
            b.on_click(cx.listener(|v, _, _, cx| v.toggle_split_pane(cx)))
        };

        let right_controls = h_flex()
            .gap_1()
            .items_center()
            .child(find_btn)
            .child(
                Button::new("bm")
                    .small()
                    .ghost()
                    .icon(if is_bm {
                        IconName::StarFill
                    } else {
                        IconName::Star
                    })
                    .tooltip("Toggle bookmark (Ctrl+B)")
                    .on_click(on_bm),
            )
            .child(
                Button::new("highlight")
                    .small()
                    .ghost()
                    .label("Highlight")
                    .tooltip("Highlight selected text")
                    .on_click(on_highlight),
            )
            .child({
                let on_hl_dot = cx.listener(|v, _, _, cx| v.cycle_highlight_color(cx));
                highlight_dot(
                    "hl-col".to_string(),
                    &self.highlight_color,
                    true,
                    palette.border,
                    on_hl_dot,
                    window,
                    cx,
                )
            })
            .child(tts_btn)
            .child(Separator::vertical().h(px(16.0)).color(palette.border))
            .child(split_btn)
            .child(
                Button::new("hdr-theme-toggle")
                    .small()
                    .ghost()
                    .icon(if is_dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip("Switch Light / Dark theme (M)")
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.set_theme(if is_dark { "Light" } else { "Dark" }, cx);
                    })),
            )
            .child(aa_popover)
            .child(
                Button::new("zen-hdr")
                    .small()
                    .ghost()
                    .icon(IconName::Maximize)
                    .tooltip("Distraction-free Zen mode (Z)")
                    .on_click(cx.listener(|view, _, _, cx| view.toggle_zen_mode(cx))),
            )
            .child(more_btn);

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
                    .child(left_controls)
                    .child(header_title_el)
                    .child(right_controls),
            );

        // In-page search bar
        let find_bar = if self.show_find_bar {
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .px_3()
                .py_1p5()
                .bg(palette.surface)
                .border_b_1()
                .border_color(palette.border)
                .child(
                    Icon::new(IconName::Search)
                        .small()
                        .text_color(palette.muted),
                )
                .child(Input::new(&self.find_in_page_input).small().w(rems(15.0)))
                .child(
                    Button::new("find-hl")
                        .small()
                        .outline()
                        .label("Highlight")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.active_search_query =
                                v.find_in_page_input.read(cx).value().to_string();
                            v.load_current(cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("find-clear")
                        .small()
                        .ghost()
                        .label("Clear")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.active_search_query.clear();
                            v.load_current(cx);
                            cx.notify();
                        })),
                )
                .child(div().flex_1())
                .child(
                    Button::new("find-close")
                        .xsmall()
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip("Close find bar (Esc)")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.show_find_bar = false;
                            v.active_search_query.clear();
                            v.load_current(cx);
                            cx.notify();
                        })),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let dom2 = if self.two_page {
            self.cached_dom2
                .as_ref()
                .filter(|(idx, _)| *idx == self.current + 1)
                .map(|(_, dom)| dom.clone())
        } else {
            None
        };
        let view = cx.entity().clone();
        let on_link_click: crate::renderer::LinkClickCallback = std::sync::Arc::new({
            let view = view.clone();
            move |url: &str, window: &mut Window, cx: &mut App| {
                let url = url.to_string();
                view.update(cx, |v, cx| v.handle_link_click(&url, window, cx));
            }
        });
        let active_search = if self.active_search_query.trim().is_empty() {
            None
        } else {
            Some(self.active_search_query.as_str())
        };
        let viewport_h: f32 = {
            let h: f32 = window.viewport_size().height.into();
            (h - 110.0).max(260.0)
        };
        let fxl_max_w = self
            .book
            .as_ref()
            .and_then(|b| b.get_section(self.current).ok())
            .and_then(|s| match (s.viewport_width, s.viewport_height) {
                (Some(vw), Some(vh)) if vw > 0.0 && vh > 0.0 => {
                    Some((viewport_h * (vw as f32 / vh as f32)).clamp(240.0, max_width))
                }
                _ => None,
            })
            .unwrap_or(max_width);
        let tts_hl = self.tts_active_snippet.as_deref();
        let computed_total_pages = std::cell::Cell::new(self.total_pages);
        let render_page = |id: String,
                           section_idx: usize,
                           page_idx_override: Option<usize>,
                           dom: Option<&ebook_rs::EbookDomTree>,
                           fallback_html: String| {
            let page_div = div()
                .min_w(px(0.0))
                .max_w(px(fxl_max_w))
                .w_full()
                .h_full()
                .px(px(margin))
                .text_size(px(font_size))
                .line_height(px(font_size * line_height))
                .font_family(crate::renderer::resolve_font_family(&self.font_family))
                .text_align(TextAlign::Left)
                .overflow_hidden();

            if let Some(dom) = dom {
                let sec_annotations: Vec<Annotation> = self
                    .annotations
                    .iter()
                    .filter(|a| a.section == section_idx)
                    .cloned()
                    .collect();
                let scoped_id = format!("{id}-s{section_idx}");
                let cfg = RenderConfig {
                    id_prefix: &scoped_id,
                    order_base: (section_idx as u64 + 1) * 100_000,
                    theme: &self.theme,
                    palette,
                    base_font_size: font_size,
                    line_height,
                    font_family: &self.font_family,
                    text_align: &self.text_align,
                    rtl_mode: self.rtl_mode,
                    hyphenation: self.hyphenation,
                    book_lang: &self.book_lang,
                    column_px,
                    annotations: &sec_annotations,
                    active_search,
                    tts_highlight: tts_hl,
                    image_cache: &self.image_cache,
                    on_link_click: on_link_click.clone(),
                    selection_anchor: &self.selection_anchor,
                    last_link_pos: &self.last_link_pos,
                };
                let cache_key = PreparedRenderCacheKey {
                    id_prefix: scoped_id.clone(),
                    theme: self.theme.clone(),
                    font_size_bits: font_size.to_bits(),
                    line_height_bits: line_height.to_bits(),
                    font_family: self.font_family.clone(),
                    text_align: self.text_align.clone(),
                    rtl_mode: self.rtl_mode,
                    bionic_reading: self.bionic_reading,
                    hyphenation: self.hyphenation,
                    column_px_bits: column_px.to_bits(),
                    active_search: active_search.map(str::to_string),
                    tts_highlight: tts_hl.map(str::to_string),
                    annotations_sig: sec_annotations
                        .iter()
                        .filter(|a| a.is_highlight())
                        .map(|a| {
                            (
                                a.color.clone(),
                                a.quote.clone(),
                                a.style.clone(),
                                a.block_index,
                                a.char_range,
                            )
                        })
                        .collect(),
                };
                let rendered = {
                    let mut cache = self.prepared_render_cache.borrow_mut();
                    let prepared_ref = if let Some((existing_key, _)) = cache.get(&section_idx)
                        && existing_key == &cache_key
                    {
                        &cache.get(&section_idx).unwrap().1
                    } else {
                        let prepared = PreparedDom::build(dom, &cfg);
                        cache.insert(section_idx, (cache_key, prepared));
                        &cache.get(&section_idx).unwrap().1
                    };
                    if let Some(p_idx) = page_idx_override {
                        let (el, total_p) = prepared_ref.render_page(
                            p_idx,
                            column_px,
                            viewport_h,
                            &cfg.palette,
                            &cfg.on_link_click,
                            cfg.selection_anchor,
                            cfg.last_link_pos,
                        );
                        computed_total_pages.set(total_p);
                        el
                    } else {
                        prepared_ref.render_virtualized(
                            cur_scroll_y,
                            viewport_h,
                            column_px,
                            &cfg.palette,
                            &cfg.on_link_click,
                            cfg.selection_anchor,
                            cfg.last_link_pos,
                        )
                    }
                };
                if page_idx_override.is_some() {
                    page_div.py_2().child(rendered)
                } else if section_idx == self.current {
                    page_div
                        .relative()
                        .child(
                            div()
                                .id(SharedString::from(format!("{id}-scroll")))
                                .w_full()
                                .h_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll_handle)
                                .py_2()
                                .child(rendered),
                        )
                        .child(Scrollbar::vertical(&self.scroll_handle))
                } else {
                    page_div.child(
                        div()
                            .id(SharedString::from(format!("{id}-scroll")))
                            .w_full()
                            .h_full()
                            .overflow_y_scrollbar()
                            .py_2()
                            .child(rendered),
                    )
                }
            } else {
                page_div.child(
                    TextView::html(id.clone(), fallback_html)
                        .selectable(true)
                        .scrollable(true)
                        .on_link_click({
                            let view = view.clone();
                            move |url, _event, window, cx| {
                                let url = url.to_string();
                                view.update(cx, |v, cx| v.handle_link_click(&url, window, cx));
                            }
                        }),
                )
            }
        };
        let margin_prev = div().flex().items_center().px_1().child(
            Button::new("edge-prev")
                .small()
                .ghost()
                .icon(if self.rtl_mode {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronLeft
                })
                .tooltip("Previous section (\u{2190})")
                .on_click(cx.listener(|v, _, _, cx| v.prev(cx))),
        );
        let margin_next = div().flex().items_center().px_1().child(
            Button::new("edge-next")
                .small()
                .ghost()
                .icon(if self.rtl_mode {
                    IconName::ChevronLeft
                } else {
                    IconName::ChevronRight
                })
                .tooltip("Next section (\u{2192})")
                .on_click(cx.listener(|v, _, _, cx| v.next(cx))),
        );

        let content = h_flex()
            .min_w(px(0.0))
            .flex_grow(1.0)
            .flex_shrink(1.0)
            .h_full()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, window, cx| {
                    v.focus_handle.focus(window, cx);
                }),
            )
            .child(margin_prev)
            .child(if self.paginated_mode && self.two_page {
                let left_p = self.current_page;
                let right_p = self.current_page + 1;
                let p1 = render_page(
                    "content".to_string(),
                    self.current,
                    Some(left_p),
                    self.cached_dom.as_ref(),
                    html.clone(),
                );
                let total_p = computed_total_pages.get();
                let right_el = if right_p < total_p {
                    render_page(
                        "content-r".to_string(),
                        self.current,
                        Some(right_p),
                        self.cached_dom.as_ref(),
                        String::new(),
                    )
                } else {
                    div().flex_1().h_full()
                };
                self.total_pages = total_p;
                h_flex()
                    .min_w(px(0.0))
                    .flex_1()
                    .h_full()
                    .gap_4()
                    .overflow_hidden()
                    .child(p1)
                    .child(Separator::vertical().color(palette.border))
                    .child(right_el)
                    .into_any_element()
            } else if self.paginated_mode {
                let p1 = render_page(
                    "content".to_string(),
                    self.current,
                    Some(self.current_page),
                    self.cached_dom.as_ref(),
                    html.clone(),
                );
                self.total_pages = computed_total_pages.get();
                div()
                    .min_w(px(0.0))
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .justify_center()
                    .child(p1)
                    .into_any_element()
            } else if self.two_page {
                h_flex()
                    .min_w(px(0.0))
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .child(render_page(
                        "content".to_string(),
                        self.current,
                        None,
                        self.cached_dom.as_ref(),
                        html.clone(),
                    ))
                    .child(render_page(
                        "content2".to_string(),
                        self.current + 1,
                        None,
                        dom2.as_ref(),
                        String::new(),
                    ))
                    .into_any_element()
            } else {
                div()
                    .min_w(px(0.0))
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .justify_center()
                    .child(render_page(
                        "content".to_string(),
                        self.current,
                        None,
                        self.cached_dom.as_ref(),
                        html.clone(),
                    ))
                    .into_any_element()
            })
            .child(margin_next);

        let total_sections_count = self.book.as_ref().map(|b| b.sections().len()).unwrap_or(0);
        let split_view = if self.split_pane_open && total_sections_count > 0 {
            let split_sec = self.split_section.min(total_sections_count - 1);
            let split_html = self
                .book
                .as_ref()
                .and_then(|b| b.get_section(split_sec).ok())
                .map(|s| s.raw_html)
                .unwrap_or_default();
            let split_dom = self.book.as_ref().and_then(|b| {
                b.get_section(split_sec).ok().map(|s| {
                    prepare_section_dom(
                        &s.raw_html,
                        b,
                        &s.full_path,
                        sanitize_theme_for(&self.theme),
                        self.bionic_reading,
                    )
                })
            });
            let split_header = h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .px_3()
                .py_1()
                .bg(palette.surface)
                .border_b_1()
                .border_color(palette.border)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.muted)
                        .child(format!(
                            "Compare \u{00b7} Sec {}/{}",
                            split_sec + 1,
                            total_sections_count
                        )),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            Button::new("split-prev")
                                .xsmall()
                                .ghost()
                                .icon(IconName::ChevronLeft)
                                .tooltip("Previous comparison section")
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.split_section = v.split_section.saturating_sub(1);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("split-sync")
                                .xsmall()
                                .ghost()
                                .label("Sync")
                                .tooltip("Jump comparison pane to current section")
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.split_section = v.current;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("split-next")
                                .xsmall()
                                .ghost()
                                .icon(IconName::ChevronRight)
                                .tooltip("Next comparison section")
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.split_section =
                                        (v.split_section + 1).min(total_sections_count - 1);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("split-close")
                                .xsmall()
                                .ghost()
                                .icon(IconName::Close)
                                .tooltip("Close split pane")
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.split_pane_open = false;
                                    cx.notify();
                                })),
                        ),
                );
            let compare_pane = v_flex()
                .size_full()
                .bg(palette.bg)
                .border_l_1()
                .border_color(palette.border)
                .child(split_header)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .flex()
                        .justify_center()
                        .child(render_page(
                            "compare-pane".to_string(),
                            split_sec,
                            None,
                            split_dom.as_ref(),
                            split_html,
                        )),
                );
            h_resizable("reader-compare-split")
                .child(resizable_panel().child(content))
                .child(
                    resizable_panel()
                        .size(px(380.0))
                        .size_range(px(220.0)..px(700.0))
                        .child(compare_pane),
                )
                .into_any_element()
        } else {
            content.into_any_element()
        };

        let sidebar_w = self.sidebar_width;
        let sidebar_panel = div()
            .size_full()
            .bg(palette.surface)
            .overflow_hidden()
            .child(
                v_flex().size_full().child(sidebar_buttons).child(
                    div()
                        .id("sidebar-scroll")
                        .flex_1()
                        .overflow_y_scrollbar()
                        .child(sidebar),
                ),
            );

        let body = if self.zen_mode || !self.sidebar_open {
            h_flex()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .overflow_hidden()
                .child(split_view)
                .into_any_element()
        } else {
            div()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .overflow_hidden()
                .child(
                    h_resizable("reader-split")
                        .child(
                            resizable_panel()
                                .size(px(sidebar_w))
                                .size_range(px(180.0)..px(480.0))
                                .child(sidebar_panel),
                        )
                        .child(resizable_panel().child(split_view)),
                )
                .into_any_element()
        };

        let on_key = cx.listener(|view, event: &KeyDownEvent, window, cx| {
            let key = event.keystroke.key.to_ascii_lowercase();
            let ctrl = event.keystroke.modifiers.control;
            let alt = event.keystroke.modifiers.alt;

            if key == "escape" {
                if view.command_palette_open {
                    view.command_palette_open = false;
                    view.focus_handle.focus(window, cx);
                    cx.notify();
                } else if view.footnote_popover.is_some() {
                    view.footnote_popover = None;
                    view.focus_handle.focus(window, cx);
                    cx.notify();
                } else if view.show_find_bar {
                    view.show_find_bar = false;
                    view.active_search_query.clear();
                    view.load_current(cx);
                    view.focus_handle.focus(window, cx);
                    cx.notify();
                } else if view.zen_mode {
                    view.zen_mode = false;
                    cx.notify();
                } else if view.panel != Panel::None {
                    view.panel = Panel::None;
                    view.focus_handle.focus(window, cx);
                    cx.notify();
                } else if !view.show_library {
                    window.set_window_title("eParna");
                    view.go_library(cx);
                }
                return;
            } else if view.command_palette_open {
                match key.as_str() {
                    "arrowup" | "up" => {
                        view.command_palette_selected =
                            view.command_palette_selected.saturating_sub(1);
                        cx.notify();
                        return;
                    }
                    "arrowdown" | "down" => {
                        let cp_q = view
                            .command_palette_input
                            .read(cx)
                            .value()
                            .trim()
                            .to_ascii_lowercase();
                        let len = view.command_palette_entries(&cp_q).len();
                        if len > 0 {
                            view.command_palette_selected =
                                (view.command_palette_selected + 1).min(len - 1);
                        }
                        cx.notify();
                        return;
                    }
                    "enter" => {
                        let cp_q = view
                            .command_palette_input
                            .read(cx)
                            .value()
                            .trim()
                            .to_ascii_lowercase();
                        let entries = view.command_palette_entries(&cp_q);
                        let sel = view
                            .command_palette_selected
                            .min(entries.len().saturating_sub(1));
                        if let Some((_, _, entry)) = entries.into_iter().nth(sel) {
                            view.execute_cp_entry(entry, window, cx);
                            view.focus_handle.focus(window, cx);
                        }
                        return;
                    }
                    _ => {}
                }
            }
            if ctrl {
                match key.as_str() {
                    "o" => {
                        if let Some(path) = pick_ebook_file() {
                            view.open_file(path, window, cx);
                        }
                    }
                    "f" => {
                        view.show_find_bar = true;
                        cx.notify();
                    }
                    "b" => view.toggle_bookmark(window, cx),
                    "c" => view.copy_selection(window, cx),
                    "p" => {
                        view.panel = if view.panel == Panel::Typography {
                            Panel::None
                        } else {
                            Panel::Typography
                        };
                        cx.notify();
                    }
                    "\\" => {
                        view.sidebar_open = !view.sidebar_open;
                        cx.notify();
                    }
                    "l" => {
                        window.set_window_title("eParna");
                        view.go_library(cx);
                    }
                    "k" if !view.show_library => {
                        view.command_palette_open = !view.command_palette_open;
                        cx.notify();
                    }
                    _ => {}
                }
            } else if alt {
                if key == "arrowleft" || key == "left" {
                    view.jump_back(cx);
                }
            } else {
                match key.as_str() {
                    "right" | "arrowright" | "j" => view.next(cx),
                    "left" | "arrowleft" | "k" => view.prev(cx),
                    "pagedown" => view.page_down(cx),
                    "pageup" => view.page_up(cx),
                    "backspace" if !view.show_library => view.jump_back(cx),
                    "z" if !view.show_library => view.toggle_zen_mode(cx),
                    "p" if !view.show_library => {
                        view.panel = if view.panel == Panel::Typography {
                            Panel::None
                        } else {
                            Panel::Typography
                        };
                        cx.notify();
                    }
                    " " | "space" => {
                        if event.keystroke.modifiers.shift {
                            view.page_up(cx);
                        } else {
                            view.page_down(cx);
                        }
                    }
                    "home" => view.jump(0, cx),
                    "end" => {
                        if let Some(b) = &view.book {
                            let last = b.sections().len().saturating_sub(1);
                            view.jump(last, cx);
                        }
                    }
                    "f11" => view.toggle_fullscreen(window, cx),
                    "?" | "f1" => view.show_shortcuts_modal(window, cx),
                    "/" if event.keystroke.modifiers.shift => view.show_shortcuts_modal(window, cx),
                    "+" | "=" => view.adjust_font_size(1.0, cx),
                    "-" | "_" => view.adjust_font_size(-1.0, cx),
                    "m" if !view.show_library => view.cycle_theme(cx),
                    "r" if !view.show_library => view.toggle_rtl(cx),
                    "v" if !view.show_library => view.toggle_tts(window, cx),
                    "t" if !view.show_library => {
                        view.sidebar_open = true;
                        view.sidebar_mode = SidebarMode::Contents;
                        cx.notify();
                    }
                    "s" if !view.show_library => {
                        view.sidebar_open = true;
                        view.sidebar_mode = SidebarMode::Search;
                        cx.notify();
                    }
                    "a" if !view.show_library => {
                        view.sidebar_open = true;
                        view.sidebar_mode = SidebarMode::Annotations;
                        cx.notify();
                    }
                    "d" if !view.show_library => {
                        view.sidebar_open = true;
                        view.sidebar_mode = SidebarMode::Dictionary;
                        cx.notify();
                    }
                    "b" if !view.show_library => view.toggle_bookmark(window, cx),
                    _ => {}
                }
            }
        });

        let mut status_left_line = if self.paginated_mode {
            format!(
                "{status_left}  \u{00b7}  Page {}/{}",
                (self.current_page + 1).min(self.total_pages.max(1)),
                self.total_pages.max(1)
            )
        } else {
            status_left
        };
        if !self.selection_status.is_empty() {
            status_left_line = format!("{status_left_line}  \u{00b7}  {}", self.selection_status);
        }

        let total_secs = self.book.as_ref().map(|b| b.sections().len()).unwrap_or(0);
        let scrubber_preview = std::sync::Arc::new({
            let total_secs = total_secs.max(1);
            move |pct: f32| {
                let sec_num =
                    (((pct / 100.0) * total_secs as f32).floor() as usize + 1).min(total_secs);
                format!("Sec {sec_num}/{total_secs} \u{00b7} {pct:.1}%")
            }
        });
        let scrubber_seek = std::sync::Arc::new({
            let view = view.clone();
            move |pct: f32, _window: &mut Window, cx: &mut App| {
                view.update(cx, |v, cx| v.jump_to_percentage(pct, cx));
            }
        });
        let accent_color: Hsla = cx.theme().primary;

        let bottom_bar = v_flex()
            .w_full()
            .flex_shrink_0()
            .bg(palette.surface)
            .border_t_1()
            .border_color(palette.border)
            .px_3()
            .py_1()
            .gap_1()
            .child(ProgressScrubber {
                id: ElementId::Name("prog-scrubber".into()),
                progress,
                ticks: self.chapter_ticks.clone(),
                track_color: palette.border,
                fill_color: accent_color,
                tick_color: palette.muted,
                thumb_color: accent_color,
                preview_bg: palette.surface,
                preview_fg: palette.fg,
                preview_border: palette.border,
                format_preview: scrubber_preview,
                on_seek: scrubber_seek,
            })
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(palette.muted)
                            .child(status_left_line),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_center()
                            .text_xs()
                            .text_color(palette.muted)
                            .child(status_center),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .justify_end()
                            .gap_0p5()
                            .items_center()
                            .child(
                                Button::new("prev")
                                    .xsmall()
                                    .ghost()
                                    .icon(if self.rtl_mode {
                                        IconName::ChevronRight
                                    } else {
                                        IconName::ChevronLeft
                                    })
                                    .tooltip("Previous section (\u{2190})")
                                    .on_click(on_prev),
                            )
                            .child(
                                Button::new("pos-jump")
                                    .xsmall()
                                    .ghost()
                                    .label(format!("{progress:.1}%"))
                                    .tooltip("Open command palette (Ctrl+K)")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.command_palette_open = !v.command_palette_open;
                                        if v.command_palette_open {
                                            v.command_palette_input
                                                .focus_handle(cx)
                                                .focus(window, cx);
                                        } else {
                                            v.focus_handle.focus(window, cx);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("next")
                                    .xsmall()
                                    .ghost()
                                    .icon(if self.rtl_mode {
                                        IconName::ChevronLeft
                                    } else {
                                        IconName::ChevronRight
                                    })
                                    .tooltip("Next section (\u{2192})")
                                    .on_click(on_next),
                            ),
                    ),
            );

        let book_tabs_bar = if self.open_tabs.len() > 1 {
            let mut tb = TabBar::new("book-tabs")
                .small()
                .w_full()
                .bg(palette.surface)
                .border_b_1()
                .border_color(palette.border)
                .selected_index(self.active_tab.min(self.open_tabs.len() - 1))
                .on_click(cx.listener(|v, &idx, window, cx| {
                    if idx < v.open_tabs.len() && idx != v.active_tab {
                        v.active_tab = idx;
                        let p = v.open_tabs[idx].path.clone();
                        v.open_file(p, window, cx);
                    }
                }));
            for (i, tab) in self.open_tabs.iter().enumerate() {
                let close_btn = Button::new(("close-btab", i))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip("Close tab")
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.close_book_tab(i, window, cx);
                    }));
                tb = tb.child(Tab::new().label(truncate(&tab.title, 26)).suffix(close_btn));
            }
            tb.into_any_element()
        } else {
            div().into_any_element()
        };

        let mut root = if self.zen_mode && !self.command_palette_open {
            v_flex()
                .relative()
                .size_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .bg(bg)
                .text_color(fg)
                .track_focus(&self.focus_handle)
                .key_context("ReaderView")
                .on_action(cx.listener(|v, _: &BookInfo, window, cx| {
                    if let Some(body) = v.book_info_body() {
                        v.show_modal("Book info", body, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ShowXRay, window, cx| {
                    v.open_xray_dialog(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ValidateBook, window, cx| {
                    if let Some(body) = v.validation_body() {
                        v.show_modal("Validation", body, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ShowCitations, window, cx| {
                    if let Some(body) = v.citations_body() {
                        v.show_modal("Citations (BibTeX, APA, MLA, Chicago)", body, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &OpenExport, window, cx| {
                    v.open_export_dialog(window, cx);
                }))
                .on_action(cx.listener(|v, _: &OptimizeEpub, window, cx| {
                    v.optimize_epub(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ExportNotes, window, cx| {
                    v.export_annotations(window, cx);
                }))
                .on_action(cx.listener(|v, _: &CopySelection, window, cx| {
                    v.copy_selection(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ToggleRtl, _, cx| {
                    v.toggle_rtl(cx);
                }))
                .on_action(cx.listener(|v, _: &OpenFile, window, cx| {
                    if let Some(path) = pick_ebook_file() {
                        v.open_file(path, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ToggleFullscreen, window, cx| {
                    v.toggle_fullscreen(window, cx);
                }))
                .on_action(cx.listener(|_, _: &NewWindow, _, cx| {
                    let options = window_options();
                    cx.spawn(async move |_, cx| {
                        let _ = cx
                            .open_window(options, |window, cx| {
                                let view = cx.new(|cx| ReaderView::new(window, cx));
                                cx.new(|cx| Root::new(view, window, cx))
                            })
                            .await;
                    })
                    .detach();
                }))
                .on_action(cx.listener(|v, _: &ExportSync, window, cx| {
                    v.export_sync_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ImportSync, window, cx| {
                    v.import_sync_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ExportKoreader, window, cx| {
                    v.export_koreader_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ImportKoreader, window, cx| {
                    v.import_koreader_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ShowShortcuts, window, cx| {
                    v.show_shortcuts_modal(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ToggleFindBar, _, cx| {
                    v.show_find_bar = !v.show_find_bar;
                    cx.notify();
                }))
                .on_action(cx.listener(|v, _: &ToggleBookmark, window, cx| {
                    v.toggle_bookmark(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ToggleCommandPalette, window, cx| {
                    if !v.show_library {
                        v.command_palette_open = !v.command_palette_open;
                        if v.command_palette_open {
                            v.command_palette_input.focus_handle(cx).focus(window, cx);
                        } else {
                            v.focus_handle.focus(window, cx);
                        }
                        cx.notify();
                    }
                }))
                .on_action(cx.listener(|v, _: &ToggleZenMode, _, cx| {
                    if !v.show_library {
                        v.toggle_zen_mode(cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ToggleSidebar, _, cx| {
                    v.sidebar_open = !v.sidebar_open;
                    cx.notify();
                }))
                .on_action(cx.listener(|v, _: &ToggleSplitPane, _, cx| {
                    if !v.show_library {
                        v.toggle_split_pane(cx);
                    }
                }))
                .on_key_down(on_key)
                .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                    view.handle_dropped_paths(paths, window, cx);
                }))
                .child(div().flex_1().size_full().overflow_hidden().child(body))
                .child(
                    div()
                        .absolute()
                        .top_2()
                        .right_3()
                        .rounded_md()
                        .bg(palette.surface)
                        .border_1()
                        .border_color(palette.border)
                        .shadow_sm()
                        .child(
                            Button::new("exit-zen")
                                .xsmall()
                                .ghost()
                                .label("Exit Zen (Esc)")
                                .on_click(cx.listener(|v, _, _, cx| v.toggle_zen_mode(cx))),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_2()
                        .right_4()
                        .px_2()
                        .py_0p5()
                        .rounded_md()
                        .bg(palette.surface)
                        .border_1()
                        .border_color(palette.border)
                        .text_xs()
                        .text_color(palette.muted)
                        .child(format!("{progress:.0}%")),
                )
        } else {
            v_flex()
                .relative()
                .size_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .bg(bg)
                .text_color(fg)
                .track_focus(&self.focus_handle)
                .key_context("ReaderView")
                .on_action(cx.listener(|v, _: &BookInfo, window, cx| {
                    if let Some(body) = v.book_info_body() {
                        v.show_modal("Book info", body, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ShowXRay, window, cx| {
                    v.open_xray_dialog(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ValidateBook, window, cx| {
                    if let Some(body) = v.validation_body() {
                        v.show_modal("Validation", body, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ShowCitations, window, cx| {
                    if let Some(body) = v.citations_body() {
                        v.show_modal("Citations (BibTeX, APA, MLA, Chicago)", body, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &OpenExport, window, cx| {
                    v.open_export_dialog(window, cx);
                }))
                .on_action(cx.listener(|v, _: &OptimizeEpub, window, cx| {
                    v.optimize_epub(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ExportNotes, window, cx| {
                    v.export_annotations(window, cx);
                }))
                .on_action(cx.listener(|v, _: &CopySelection, window, cx| {
                    v.copy_selection(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ToggleRtl, _, cx| {
                    v.toggle_rtl(cx);
                }))
                .on_action(cx.listener(|v, _: &OpenFile, window, cx| {
                    if let Some(path) = pick_ebook_file() {
                        v.open_file(path, window, cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ToggleFullscreen, window, cx| {
                    v.toggle_fullscreen(window, cx);
                }))
                .on_action(cx.listener(|_, _: &NewWindow, _, cx| {
                    let options = window_options();
                    cx.spawn(async move |_, cx| {
                        let _ = cx
                            .open_window(options, |window, cx| {
                                let view = cx.new(|cx| ReaderView::new(window, cx));
                                cx.new(|cx| Root::new(view, window, cx))
                            })
                            .await;
                    })
                    .detach();
                }))
                .on_action(cx.listener(|v, _: &ExportSync, window, cx| {
                    v.export_sync_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ImportSync, window, cx| {
                    v.import_sync_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ExportKoreader, window, cx| {
                    v.export_koreader_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ImportKoreader, window, cx| {
                    v.import_koreader_action(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ShowShortcuts, window, cx| {
                    v.show_shortcuts_modal(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ToggleFindBar, _, cx| {
                    v.show_find_bar = !v.show_find_bar;
                    cx.notify();
                }))
                .on_action(cx.listener(|v, _: &ToggleBookmark, window, cx| {
                    v.toggle_bookmark(window, cx);
                }))
                .on_action(cx.listener(|v, _: &ToggleCommandPalette, window, cx| {
                    if !v.show_library {
                        v.command_palette_open = !v.command_palette_open;
                        if v.command_palette_open {
                            v.command_palette_input.focus_handle(cx).focus(window, cx);
                        } else {
                            v.focus_handle.focus(window, cx);
                        }
                        cx.notify();
                    }
                }))
                .on_action(cx.listener(|v, _: &ToggleZenMode, _, cx| {
                    if !v.show_library {
                        v.toggle_zen_mode(cx);
                    }
                }))
                .on_action(cx.listener(|v, _: &ToggleSidebar, _, cx| {
                    v.sidebar_open = !v.sidebar_open;
                    cx.notify();
                }))
                .on_action(cx.listener(|v, _: &ToggleSplitPane, _, cx| {
                    if !v.show_library {
                        v.toggle_split_pane(cx);
                    }
                }))
                .on_key_down(on_key)
                .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                    view.handle_dropped_paths(paths, window, cx);
                }))
                .child(header)
                .child(book_tabs_bar)
                .child(find_bar)
                .child(body)
                .child(bottom_bar)
        };

        // Floating selection action bar (anchored above selection when bounds are known)
        let sel_preview = if !self.command_palette_open {
            Self::selected_text(window, cx)
        } else {
            String::new()
        };
        if !sel_preview.is_empty() {
            let mut sel_bar = h_flex()
                .gap_1p5()
                .items_center()
                .px_2p5()
                .py_1()
                .rounded_full()
                .bg(palette.surface)
                .border_1()
                .border_color(palette.border)
                .shadow_md()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            for color_name in ["yellow", "green", "blue", "pink", "purple"] {
                let c = color_name.to_string();
                let selected = self.highlight_color == color_name;
                let on_fsel = cx.listener(move |v, _, window, cx| {
                    v.highlight_color = c.clone();
                    v.highlight_selection(window, cx);
                });
                sel_bar = sel_bar.child(highlight_dot(
                    format!("fsel-{color_name}"),
                    color_name,
                    selected,
                    palette.fg,
                    on_fsel,
                    window,
                    cx,
                ));
            }
            for &(style_id, style_lbl) in &[
                ("highlight", "Fill"),
                ("underline", "Line"),
                ("squiggly", "Wave"),
            ] {
                let s_owned = style_id.to_string();
                let active = self.highlight_style == style_id;
                let btn = Button::new(format!("fsel-st-{style_id}"))
                    .xsmall()
                    .label(style_lbl);
                let btn = if active { btn.outline() } else { btn.ghost() };
                sel_bar = sel_bar.child(btn.on_click(cx.listener(move |v, _, window, cx| {
                    v.highlight_style = s_owned.clone();
                    v.highlight_selection(window, cx);
                })));
            }
            let sel_for_lookup = sel_preview.clone();
            sel_bar = sel_bar
                .child(Separator::vertical().h(px(14.0)).color(palette.border))
                .child(
                    Button::new("fsel-copy")
                        .xsmall()
                        .ghost()
                        .label("Copy")
                        .on_click(cx.listener(|v, _, window, cx| v.copy_selection(window, cx))),
                )
                .child(
                    Button::new("fsel-lookup")
                        .xsmall()
                        .ghost()
                        .label("Define")
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let w = sel_for_lookup.split_whitespace().next().unwrap_or("");
                            if !w.is_empty() {
                                v.sidebar_open = true;
                                v.lookup_word(w, cx);
                            }
                        })),
                )
                .child(
                    Button::new("fsel-tts")
                        .xsmall()
                        .ghost()
                        .label("Speak")
                        .on_click(cx.listener(|v, _, window, cx| v.toggle_tts(window, cx))),
                );

            let anchored_pos = self
                .selection_anchor
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|a| a.bounds));
            if let Some(b) = anchored_pos {
                let vp = window.viewport_size();
                let vw: f32 = vp.width.into();
                let top_y: f32 = b.origin.y.into();
                let left_x: f32 = b.origin.x.into();
                let bar_y = (top_y - 44.0).max(52.0);
                let bar_x = left_x.clamp(12.0, (vw - 440.0).max(12.0));
                root = root.child(
                    div()
                        .absolute()
                        .top(px(bar_y))
                        .left(px(bar_x))
                        .child(sel_bar),
                );
            } else {
                root = root.child(
                    div()
                        .absolute()
                        .bottom(rems(3.5))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(sel_bar),
                );
            }
        }

        // Inline anchored footnote popover
        if let Some((fn_title, fn_body, fn_pos)) = self.footnote_popover.clone() {
            let vp = window.viewport_size();
            let vw: f32 = vp.width.into();
            let vh: f32 = vp.height.into();
            let (px_x, px_y) = if let Some(pt) = fn_pos {
                let x: f32 = pt.x.into();
                let y: f32 = pt.y.into();
                (
                    x.clamp(16.0, (vw - 376.0).max(16.0)),
                    (y + 18.0).clamp(56.0, (vh - 240.0).max(56.0)),
                )
            } else {
                (((vw - 360.0) / 2.0).max(16.0), (vh - 240.0).max(56.0))
            };
            let title_exp = fn_title.clone();
            let body_exp = fn_body.clone();
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, _, cx| {
                            v.footnote_popover = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        v_flex()
                            .absolute()
                            .top(px(px_y))
                            .left(px(px_x))
                            .w(rems(22.5))
                            .max_h(rems(14.0))
                            .p_3()
                            .gap_2()
                            .rounded_lg()
                            .bg(palette.surface)
                            .text_color(palette.fg)
                            .border_1()
                            .border_color(palette.border)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(fn_title),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(
                                                Button::new("fn-pop-expand")
                                                    .xsmall()
                                                    .ghost()
                                                    .label("Expand")
                                                    .on_click(cx.listener(
                                                        move |v, _, window, cx| {
                                                            v.footnote_popover = None;
                                                            v.show_modal(
                                                                &title_exp,
                                                                body_exp.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("fn-pop-close")
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Close)
                                                    .tooltip("Close footnote")
                                                    .on_click(cx.listener(|v, _, _, cx| {
                                                        v.footnote_popover = None;
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .id("fn-pop-scroll")
                                    .flex_1()
                                    .overflow_y_scrollbar()
                                    .text_xs()
                                    .line_height(rems(1.125))
                                    .child(fn_body),
                            ),
                    ),
            );
        }

        // Command Palette overlay (Ctrl+K)
        if self.command_palette_open {
            let cp_q = self
                .command_palette_input
                .read(cx)
                .value()
                .trim()
                .to_ascii_lowercase();
            let entries = self.command_palette_entries(&cp_q);
            let selected = self
                .command_palette_selected
                .min(entries.len().saturating_sub(1));
            let cp_items: Vec<AnyElement> = entries
                .into_iter()
                .enumerate()
                .map(|(idx_row, (id, label, entry))| {
                    let b = Button::new(id)
                        .small()
                        .w_full()
                        .justify_start()
                        .label(label);
                    let b = if idx_row == selected {
                        b.outline()
                    } else {
                        b.ghost()
                    };
                    b.on_click(cx.listener(move |v, _, window, cx| {
                        v.execute_cp_entry(entry.clone(), window, cx);
                        v.focus_handle.focus(window, cx);
                    }))
                    .into_any_element()
                })
                .collect();

            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(cx.theme().foreground.opacity(0.25))
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(rems(4.5))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, window, cx| {
                            v.command_palette_open = false;
                            v.focus_handle.focus(window, cx);
                            cx.notify();
                        }),
                    )
                    .child(
                        v_flex()
                            .w(rems(32.5))
                            .max_h(rems(28.75))
                            .gap_2()
                            .rounded_lg()
                            .bg(palette.bg)
                            .text_color(palette.fg)
                            .border_1()
                            .border_color(palette.border)
                            .p_3()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Command palette (Ctrl+K)"),
                                    )
                                    .child(
                                        Button::new("cp-close")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::Close)
                                            .tooltip("Close (Esc)")
                                            .on_click(cx.listener(|v, _, window, cx| {
                                                v.command_palette_open = false;
                                                v.focus_handle.focus(window, cx);
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(Input::new(&self.command_palette_input))
                            .child(
                                div()
                                    .id("cp-list-scroll")
                                    .flex_1()
                                    .overflow_y_scrollbar()
                                    .child(if cp_items.is_empty() {
                                        empty_state(
                                            IconName::Search,
                                            "No matching commands",
                                            "Try a chapter name, section number, percentage (e.g. 50%), or action.",
                                            palette,
                                        )
                                    } else {
                                        v_flex().gap_1().children(cp_items).into_any_element()
                                    }),
                            ),
                    ),
            );
        }

        if let Some(busy) = &self.busy_message {
            root = root.child(busy_toast(busy, palette));
        }

        root.into_any_element()
    }
}

fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(60.0), px(40.0)),
            size: size(px(1000.0), px(600.0)),
        })),
        window_min_size: Some(size(px(420.0), px(320.0))),
        ..TitleBar::window_options()
    }
}

fn main() {
    let worker = std::thread::Builder::new()
        .name("eparna-main".into())
        .stack_size(256 * 1024 * 1024)
        .spawn(run_app)
        .expect("failed to spawn main thread");
    let _ = worker.join();
}

fn run_app() {
    dev_log::init();
    let _single_instance = single_instance::SingleInstance::new("com.svstark.eparna").ok();
    if let Some(ref inst) = _single_instance
        && !inst.is_single()
        && std::env::args().nth(1).is_none()
    {
        dev_log!("another instance is already running; exiting");
        return;
    }
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            actions::bind_default_keys(cx);
            let options = window_options();
            cx.spawn(async move |cx| {
                cx.open_window(options, |window, cx| {
                    let view = cx.new(|cx| ReaderView::new(window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                })
                .await
                .expect("open window");
            })
            .detach();
        });
}
