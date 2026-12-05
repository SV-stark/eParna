mod config;
mod css_cascade;
mod export;
mod html_utils;
mod library;
mod models;
mod network;
mod renderer;
mod stardict;
mod ui_helpers;

use base64::Engine as _;
use ebook_rs::SearchResult;
use gpui_kit::base::{TextSelection, h_flex, v_flex};
use gpui_kit::component::{
    Icon, IconName, Root, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    progress::Progress,
    scroll::{ScrollableElement, Scrollbar},
    select::{Select, SelectEvent, SelectState},
    separator::Separator,
    spinner::Spinner,
    tab::{Tab, TabBar},
    tag::Tag,
    text::TextView,
    theme::{Theme, ThemeMode},
};
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::config::{load_state, save_state};
use crate::export::{
    build_sync_state, export_book_bytes, format_annotations_markdown, format_annotations_w3c_json,
    format_book_info, format_citations, format_validation, is_supported_output_format,
    merge_sync_state, optimize_book_epub3, sanitize_filename,
};
use crate::html_utils::*;
use crate::library::*;
use crate::models::*;
use crate::network::*;
use crate::renderer::{
    ImageCache, LinkPosSlot, PreparedDom, ProgressScrubber, RenderConfig, SelectionAnchorSlot,
    is_palette_dark,
};
use crate::stardict::StarDict;
use crate::ui_helpers::*;

fn pick_ebook_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Ebook", SUPPORTED_EXTENSIONS)
        .pick_file()
}

fn notify_simple(window: &mut Window, cx: &mut Context<ReaderView>, title: &str, message: String) {
    use gpui_kit::component::WindowExt;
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

struct ReaderView {
    state: PersistedState,
    show_library: bool,

    book: Option<std::sync::Arc<ebook_rs::Book>>,
    book_pool: std::sync::Arc<ebook_rs::BookPool>,
    book_path: Option<PathBuf>,
    current: usize,
    html: String,

    toc_items: Vec<TocItem>,
    landmarks: Vec<LandmarkItem>,
    toc_state: Option<Entity<SelectState<Vec<String>>>>,
    active_toc_index: Option<usize>,

    sidebar_mode: SidebarMode,
    search_input: Entity<InputState>,
    goto_input: Entity<InputState>,
    search_results: Vec<SearchResult>,

    bookmarks: Vec<usize>,
    bookmark_state: Option<Entity<SelectState<Vec<String>>>>,

    annotations: Vec<Annotation>,
    annotation_input: Entity<InputState>,

    font_size: f32,
    line_height: f32,
    margin: f32,
    max_width: f32,
    justify: bool,
    text_align: String,
    font_family: String,
    two_page: bool,
    theme: String,
    dark: bool,
    custom_bg: String,
    custom_fg: String,
    custom_bg_input: Entity<InputState>,
    custom_fg_input: Entity<InputState>,

    library_search_input: Entity<InputState>,
    library_sort: usize,
    library_favorites_only: bool,
    opds_url_input: Entity<InputState>,
    opds_entries: Vec<(String, String)>,
    opds_status: String,
    opds_expanded: bool,

    dictionary_input: Entity<InputState>,
    dictionary_result: String,
    stardict: Option<StarDict>,
    stardict_name: String,
    dict_registry: ebook_rs::DictionaryRegistry,
    ade_pages: Vec<ebook_rs::AdePageEntry>,
    bionic_reading: bool,
    paginated_mode: bool,
    current_page: usize,
    total_pages: usize,
    hyphenation: bool,
    book_lang: String,
    loaded_font_books: HashSet<String>,
    prewarmed_dom: std::sync::Arc<std::sync::Mutex<Option<(usize, ebook_rs::EbookDomTree)>>>,

    search_regex: bool,
    search_case_sensitive: bool,
    toc_search_input: Entity<InputState>,
    toc_matches: Vec<(String, String, usize)>,
    covers: HashMap<String, String>,
    covers_backfilled: bool,

    selection_status: String,
    reading_start: std::time::Instant,

    panel: Panel,
    modal: Option<Modal>,
    xray_modal: Option<ebook_rs::XRayIndex>,
    footnote_popover: Option<(String, String, Option<Point<Pixels>>)>,

    passphrase_pending: Option<PathBuf>,
    passphrase_input: Entity<InputState>,
    passphrase_error: String,
    passphrase_modal: bool,

    fullscreen: bool,

    // In-page search & highlighting
    find_in_page_input: Entity<InputState>,
    show_find_bar: bool,
    active_search_query: String,

    // Manga & Arabic/Hebrew Right-to-Left (RTL) reading flow
    rtl_mode: bool,

    // Highlight color selection: yellow, green, blue, pink, purple
    highlight_color: String,
    highlight_style: String,
    selection_anchor: SelectionAnchorSlot,
    last_link_pos: LinkPosSlot,

    // Library shelf filter: 0 = All, 1 = Reading, 2 = Favorites, 3 = Finished, 4 = Want to Read
    library_shelf_filter: usize,

    // Distraction-free / Zen mode
    zen_mode: bool,

    // Navigation history stack for jump-back (e.g. after following footnotes or links)
    nav_history: Vec<usize>,

    // Per-section / per-column cached render state
    cached_word_count: usize,
    cached_progress: f32,
    cached_book_progress: Option<ebook_rs::BookProgress>,
    cached_footnotes: Vec<ebook_rs::footnote::Footnote>,
    pending_scroll_fraction: Option<f32>,
    busy_message: Option<String>,
    command_palette_open: bool,
    command_palette_input: Entity<InputState>,
    section_start_pct: f32,
    section_end_pct: f32,
    chapter_ticks: Vec<f32>,
    scroll_handle: ScrollHandle,
    cached_constrained_html: String,
    cached_column_px: f32,
    cached_dom: Option<ebook_rs::EbookDomTree>,
    cached_dom2: Option<(usize, ebook_rs::EbookDomTree)>,
    prepared_render_cache:
        std::cell::RefCell<HashMap<usize, (PreparedRenderCacheKey, PreparedDom)>>,
    image_cache: ImageCache,

    // Resizable & collapsible sidebar, export format picker, synced gpui-kit theme mode
    sidebar_open: bool,
    sidebar_width: f32,
    export_modal: bool,
    synced_dark_mode: Option<bool>,
    focus_handle: FocusHandle,
    tts_engine: Option<tts::Tts>,
    tts_speaking: bool,
    tts_rate: f32,
    tts_text: String,
    tts_active_snippet: Option<String>,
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
                                view.load_covers_from_disk();
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }
        }
        self.load_covers_from_disk();
    }

    fn load_covers_from_disk(&mut self) {
        for r in &self.state.recent {
            if r.cover.is_empty() || self.covers.contains_key(&r.cover) {
                continue;
            }
            let p = PathBuf::from(&r.cover);
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("png");
            let mime = match ext {
                "jpg" | "jpeg" => "image/jpeg",
                "gif" => "image/gif",
                "webp" => "image/webp",
                "bmp" => "image/bmp",
                "svg" => "image/svg+xml",
                _ => "image/png",
            };
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            self.covers
                .insert(r.cover.clone(), format!("data:{};base64,{}", mime, b64));
        }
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
            cx.new(|cx| InputState::new(window, cx).placeholder("Search in book..."));
        let goto_input = cx.new(|cx| InputState::new(window, cx).placeholder("Section #"));
        let opds_url_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("OPDS catalog URL"));
        let library_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter library..."));
        let dictionary_input = cx.new(|cx| InputState::new(window, cx).placeholder("Word..."));
        let toc_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in TOC..."));
        let annotation_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Add a note..."));
        let passphrase_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Passphrase..."));
        let custom_bg_input = cx.new(|cx| InputState::new(window, cx).placeholder("#ffffff"));
        let custom_fg_input = cx.new(|cx| InputState::new(window, cx).placeholder("#202020"));
        let find_in_page_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in current chapter..."));
        let command_palette_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Jump to chapter, landmark, theme, or action...")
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
            two_page: st.two_page,
            theme: st.theme.clone(),
            dark: st.dark,
            custom_bg: st.custom_bg.clone(),
            custom_fg: st.custom_fg.clone(),
            custom_bg_input,
            custom_fg_input,
            state: st,
            show_library: true,
            book: None,
            book_pool: std::sync::Arc::new(ebook_rs::BookPool::new(ebook_rs::BookPoolConfig {
                max_entries: 8,
                max_bytes: 256 * 1024 * 1024,
                idle_ttl: Some(std::time::Duration::from_secs(900)),
            })),
            book_path: None,
            current: 0,
            html: String::new(),
            toc_items: Vec::new(),
            landmarks: Vec::new(),
            toc_state: None,
            active_toc_index: None,
            sidebar_mode: SidebarMode::Contents,
            search_input,
            goto_input,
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
            stardict: None,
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
            passphrase_modal: false,
            toc_matches: Vec::new(),
            covers: HashMap::new(),
            covers_backfilled: false,
            selection_status: String::new(),
            reading_start: std::time::Instant::now(),
            panel: Panel::None,
            modal: None,
            xray_modal: None,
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
            export_modal: false,
            synced_dark_mode: None,
            focus_handle: cx.focus_handle(),
            tts_engine: None,
            tts_speaking: false,
            tts_rate: 1.0,
            tts_text: String::new(),
            tts_active_snippet: None,
        };

        view.focus_handle.focus(window, cx);

        if view.show_library {
            view.load_covers(cx);
        }
        if let Some(arg) = std::env::args().nth(1) {
            view.open_file(PathBuf::from(arg), window, cx);
        }
        view
    }

    fn scan_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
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
            "Scanning Folder",
            format!("Scanning {} in the background...", folder.display()),
        );

        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let scanned = bg
                .spawn(async move { scan_folder_books(folder, existing_paths, existing_hashes) })
                .await;
            let _ = view.update_in(cx, |view, window, cx| {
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

    fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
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
        self.busy_message = Some(format!("Opening {label}…"));
        cx.notify();

        let bg = cx.background_executor().clone();
        let path_bg = path.clone();
        let passphrase_bg = passphrase.clone();
        let pool_bg = std::sync::Arc::clone(&self.book_pool);
        cx.spawn_in(window, async move |view, cx| {
            let parsed = bg
                .spawn(async move {
                    let key_str = path_bg.to_string_lossy().to_string();
                    let pool_key = if let Some(pp) = &passphrase_bg {
                        format!("{key_str}#pp={}", simple_hash(pp))
                    } else {
                        key_str.clone()
                    };
                    let book = pool_bg.get_or_load_with(&pool_key, || {
                        let book_result: Result<ebook_rs::Book, ebook_rs::EbookError> =
                            if let Some(pp) = &passphrase_bg {
                                ebook_rs::Book::from_file_with_passphrase(&path_bg, pp)
                            } else {
                                open_book_path(&path_bg)
                            };
                        let mut book = book_result?;
                        book.layout_mut().asset_delivery =
                            ebook_rs::AssetDeliveryStrategy::InlinedStyle;
                        if book.locations().total_locations == 0 {
                            book.generate_locations(1000);
                        }
                        Ok(book)
                    })?;
                    let key = key_str;
                    let cover = cache_cover_to_disk(&book, &key);
                    let file_size = std::fs::metadata(&path_bg).map(|m| m.len()).unwrap_or(0);
                    let content_hash = if file_size <= 32 * 1024 * 1024 {
                        book.fingerprint().content_hash
                    } else {
                        String::new()
                    };
                    let items = build_toc_items(&book);
                    let landmarks = build_landmark_items(&book);
                    let ade_pages = book.ade_page_map();
                    let total = book.sections().len();
                    let step = (total / 40).max(1);
                    let chapter_ticks: Vec<f32> = (1..total)
                        .step_by(step)
                        .map(|idx| {
                            let pct = book
                                .to_readium_locator(idx, 0)
                                .ok()
                                .map(|l| (l.locations.total_progression * 100.0) as f32)
                                .unwrap_or_else(|| (idx as f32 / total.max(1) as f32) * 100.0);
                            (pct / 100.0).clamp(0.0, 1.0)
                        })
                        .collect();
                    Ok::<_, ebook_rs::EbookError>((
                        book,
                        cover,
                        content_hash,
                        items,
                        landmarks,
                        ade_pages,
                        chapter_ticks,
                    ))
                })
                .await;

            let _ = view.update_in(cx, |view, window, cx| {
                view.busy_message = None;
                match parsed {
                    Ok((book, cover, content_hash, items, landmarks, ade_pages, chapter_ticks)) => {
                        view.finish_open_book(
                            path,
                            book,
                            cover,
                            content_hash,
                            items,
                            landmarks,
                            ade_pages,
                            chapter_ticks,
                            window,
                            cx,
                        );
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        match e {
                            ebook_rs::EbookError::DrmProtected(_) if passphrase.is_none() => {
                                view.passphrase_pending = Some(path.clone());
                                view.passphrase_error = msg;
                                view.passphrase_modal = true;
                            }
                            _ if passphrase.is_some() => {
                                view.passphrase_error = msg;
                                view.passphrase_modal = true;
                            }
                            _ => {
                                notify_simple(window, cx, "Open failed", msg);
                            }
                        }
                    }
                }
                cx.notify();
            });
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
        window.set_window_title(&format!("{} — eParna", title));

        // Detect Manga / Comic Right-to-Left (RTL) reading flow and book language
        self.rtl_mode = book.metadata().direction == ebook_rs::PageProgressionDirection::Rtl;
        self.book_lang = book
            .detect_language()
            .unwrap_or_else(|| book.metadata().language().to_string());

        let author = book.metadata().creator().to_string();
        let format = detect_format_label(&path);
        let total = book.sections().len();
        let key = path.to_string_lossy().to_string();
        if !self.loaded_font_books.contains(&key) {
            self.loaded_font_books.insert(key.clone());
            let mut font_blobs: Vec<std::borrow::Cow<'static, [u8]>> = Vec::new();
            let mut total_bytes = 0usize;
            for item in book.manifest().values() {
                let lower = item.full_path.to_ascii_lowercase();
                if (lower.ends_with(".ttf") || lower.ends_with(".otf"))
                    && let Ok((bytes, _)) = book.get_resource_bytes(&item.full_path)
                    && !bytes.is_empty()
                    && total_bytes + bytes.len() <= 32 * 1024 * 1024
                {
                    total_bytes += bytes.len();
                    font_blobs.push(std::borrow::Cow::Owned(bytes));
                    if font_blobs.len() >= 24 {
                        break;
                    }
                }
            }
            if !font_blobs.is_empty() {
                let _ = cx.text_system().add_fonts(font_blobs);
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
            let prewarmed = self
                .prewarmed_dom
                .lock()
                .ok()
                .and_then(|mut g| g.take())
                .filter(|(idx, _)| *idx == self.current)
                .map(|(_, d)| d);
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
                    if let Some(dom) = prewarmed
                        && !self.bionic_reading
                        && sanitize_theme_for(&self.theme).is_none()
                    {
                        self.cached_dom = Some(dom);
                    } else {
                        let inlined_svg =
                            inline_svg_images(&sec.processed_html, book, &sec.full_path);
                        let sanitize_opts = ebook_rs::SanitizeOptions {
                            remap_colors_for_theme: sanitize_theme_for(&self.theme),
                            ..Default::default()
                        };
                        let sanitized = ebook_rs::sanitize_xhtml(&inlined_svg, &sanitize_opts);
                        let final_html = if self.bionic_reading {
                            ebook_rs::transform_bionic_reading(&sanitized)
                        } else {
                            sanitized
                        };
                        self.cached_dom = Some(ebook_rs::EbookDomTree::parse(&final_html));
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
                            let inlined =
                                inline_svg_images(&sec.processed_html, &book_bg, &sec.full_path);
                            let sanitized = ebook_rs::sanitize_xhtml(
                                &inlined,
                                &ebook_rs::SanitizeOptions::default(),
                            );
                            let dom = ebook_rs::EbookDomTree::parse(&sanitized);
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
                                *slot = Some((next_sec, dom));
                            }
                        }
                    })
                    .detach();
            }
            if self.two_page
                && let Ok(sec2) = book.get_section(self.current + 1)
            {
                let inlined2 = inline_svg_images(&sec2.processed_html, book, &sec2.full_path);
                let sanitize_opts = ebook_rs::SanitizeOptions {
                    remap_colors_for_theme: sanitize_theme_for(&self.theme),
                    ..Default::default()
                };
                let sanitized2 = ebook_rs::sanitize_xhtml(&inlined2, &sanitize_opts);
                let final_html2 = if self.bionic_reading {
                    ebook_rs::transform_bionic_reading(&sanitized2)
                } else {
                    sanitized2
                };
                self.cached_dom2 = Some((
                    self.current + 1,
                    ebook_rs::EbookDomTree::parse(&final_html2),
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
        if let Some(sd) = &self.stardict
            && let Some(def) = sd.lookup(word)
        {
            self.dictionary_result = def;
            self.sidebar_mode = SidebarMode::Dictionary;
            cx.notify();
            return;
        }

        self.sidebar_mode = SidebarMode::Dictionary;
        self.dictionary_result = format!("Looking up “{}”...", word);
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
        self.xray_modal = None;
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

    fn render_library(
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

        let header =
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .pb_3()
                .border_b_1()
                .border_color(palette.border)
                .child(
                    h_flex()
                        .id("lib-about")
                        .cursor_pointer()
                        .items_center()
                        .gap_2p5()
                        .on_click(cx.listener(|v, _, _, cx| v.show_about_modal(cx)))
                        .child(div().w(px(32.0)).h(px(32.0)).overflow_hidden().child(
                            TextView::html(
                                "app-logo",
                                format!(
                                    "<img src=\"{}\" width=\"32\" height=\"32\"/>",
                                    app_icon_data_uri()
                                ),
                            ),
                        ))
                        .child(
                            v_flex()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("eParna"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(palette.muted)
                                        .child(header_subtitle),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("lib-theme-toggle")
                                .small()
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
                                .small()
                                .outline()
                                .icon(IconName::FolderOpen)
                                .label("Scan folder\u{2026}")
                                .on_click(on_scan),
                        )
                        .child(
                            Button::new("openlib")
                                .small()
                                .primary()
                                .icon(IconName::BookOpen)
                                .label("Open file\u{2026}")
                                .on_click(on_open),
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
                    .child(Input::new(&self.library_search_input).small().w(px(220.0)))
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
            for (i, r) in in_progress.iter().take(4).enumerate() {
                let id = format!("cont{i}");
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

        let mut shown = 0usize;
        if is_list_view {
            // ---- List View Layout -----------------------------------------------
            let mut list_col = v_flex().gap_2().w_full();
            for (i, r) in recent.iter().enumerate() {
                if self.library_favorites_only && !r.favorite {
                    continue;
                }
                match self.library_shelf_filter {
                    1 if r.status == "finished" || r.status == "want" => continue,
                    2 if !r.favorite => continue,
                    3 if r.status != "finished" && !(r.total > 0 && r.section + 1 >= r.total) => {
                        continue;
                    }
                    4 if r.status != "want" => continue,
                    _ => {}
                }
                if !q.is_empty()
                    && !r.title.to_lowercase().contains(&q)
                    && !r.author.to_lowercase().contains(&q)
                    && !r.path.to_lowercase().contains(&q)
                {
                    continue;
                }
                shown += 1;
                let id = format!("list-bk{i}");
                let pct = book_pct(r);
                let on_open_book = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, window, cx| {
                        view.open_file(PathBuf::from(p.clone()), window, cx);
                    })
                };
                let on_remove = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, _w, cx| view.remove_recent(p.clone(), cx))
                };
                let on_fav = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, _w, cx| view.toggle_favorite(p.clone(), cx))
                };
                let on_status = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, _w, cx| view.cycle_book_status(p.clone(), cx))
                };
                let status_badge = match r.status.as_str() {
                    "finished" => "Done",
                    "want" => "Want",
                    _ => "Reading",
                };

                let on_open_row = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, window, cx| {
                        view.open_file(PathBuf::from(p.clone()), window, cx);
                    })
                };
                let fmt_label = if r.format.is_empty() {
                    "EBOOK".to_string()
                } else {
                    r.format.to_uppercase()
                };
                list_col = list_col.child(
                    h_flex()
                        .w_full()
                        .p_2p5()
                        .gap_3()
                        .rounded_lg()
                        .bg(palette.surface)
                        .border_1()
                        .border_color(palette.border)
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
                                    cover_for(&self.covers, r),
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
                                                .text_size(px(11.0))
                                                .text_color(palette.muted)
                                                .child(format!(
                                                    "{} min read · {} sections",
                                                    r.reading_time_secs / 60,
                                                    r.total
                                                )),
                                        ),
                                ),
                        )
                        .child(Tag::secondary().xsmall().child(fmt_label))
                        .child(
                            h_flex()
                                .w(px(128.0))
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Progress::new(format!("{id}-p")).value(pct)),
                                )
                                .child(
                                    div()
                                        .w(px(32.0))
                                        .text_size(px(11.0))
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
                                        .tooltip("Cycle reading status")
                                        .on_click(on_status),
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
                                .child(
                                    Button::new(format!("{id}-rm"))
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Close)
                                        .tooltip("Remove from library")
                                        .on_click(on_remove),
                                ),
                        ),
                );
            }
            if shown > 0 {
                scroll_body = scroll_body.child(list_col);
            }
        } else {
            // ---- Grid View Layout -----------------------------------------------
            let mut grid = h_flex().gap_3().flex_wrap();
            for (i, r) in recent.iter().enumerate() {
                if self.library_favorites_only && !r.favorite {
                    continue;
                }
                match self.library_shelf_filter {
                    1 if r.status == "finished" || r.status == "want" => continue,
                    2 if !r.favorite => continue,
                    3 if r.status != "finished" && !(r.total > 0 && r.section + 1 >= r.total) => {
                        continue;
                    }
                    4 if r.status != "want" => continue,
                    _ => {}
                }
                if !q.is_empty()
                    && !r.title.to_lowercase().contains(&q)
                    && !r.author.to_lowercase().contains(&q)
                    && !r.path.to_lowercase().contains(&q)
                {
                    continue;
                }
                shown += 1;
                let id = format!("bk{i}");
                let pct = book_pct(r);
                let on_open_book = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, window, cx| {
                        view.open_file(PathBuf::from(p.clone()), window, cx);
                    })
                };
                let on_remove = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, _w, cx| view.remove_recent(p.clone(), cx))
                };
                let on_fav = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, _w, cx| view.toggle_favorite(p.clone(), cx))
                };
                let on_status = {
                    let p = r.path.clone();
                    cx.listener(move |view, _ev, _w, cx| view.cycle_book_status(p.clone(), cx))
                };
                let is_missing = !std::path::Path::new(&r.path).exists();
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
                            .on_click(cx.listener(move |view, _ev, window, cx| {
                                if let Some(new_path) = pick_ebook_file() {
                                    let new_str = new_path.to_string_lossy().to_string();
                                    if relink_recent_book(&mut view.state, &old_p, new_str) {
                                        view.save_state();
                                        notify_simple(
                                            window,
                                            cx,
                                            "Book Relinked",
                                            format!("{}", new_path.display()),
                                        );
                                        cx.notify();
                                    }
                                }
                            })),
                    );
                }
                grid = grid.child(grid_tile(
                    BookTileMeta {
                        id: id.clone(),
                        cover: cover_for(&self.covers, r),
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
                                .child(
                                    Button::new(format!("{id}-rm"))
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Close)
                                        .tooltip("Remove from library")
                                        .on_click(on_remove),
                                ),
                        )
                        .into_any_element(),
                ));
            }
            if shown > 0 {
                scroll_body = scroll_body.child(grid);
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
                view.opds_status = "Fetching OPDS catalog...".into();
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
            for (title, href) in self.opds_entries.clone() {
                let href2 = href.clone();
                let title_name = title.clone();
                let on_open_entry = cx.listener(move |view, _ev, window, cx| {
                    if href2.is_empty() {
                        return;
                    }
                    let href = href2.clone();
                    let title = title_name.clone();
                    view.opds_status = format!("Downloading '{}'...", title);
                    cx.notify();
                    let clean_title = title
                        .chars()
                        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                        .collect::<String>();
                    let bg = cx.background_executor().clone();
                    cx.spawn_in(window, async move |view, cx| {
                        let dl_res = bg
                            .spawn(async move {
                                let bytes = download_opds_book(&href)?;
                                let hash = simple_hash(&href);
                                let tmp =
                                    std::env::temp_dir().join(format!("{clean_title}_{hash}.epub"));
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
                    Button::new(format!("opds{}", title))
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
            .p_4()
            .gap_4()
            .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                view.handle_dropped_paths(paths, window, cx);
            }))
            .child(header)
            .child(
                div()
                    .id("library-scroll")
                    .flex_1()
                    .overflow_y_scrollbar()
                    .child(scroll_body),
            );

        if let Some(ov) = self.render_modal_overlay(palette, cx) {
            root = root.child(ov);
        }

        if let Some(busy) = &self.busy_message {
            root = root.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .absolute()
                    .bottom(px(20.0))
                    .right(px(20.0))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border)
                    .shadow_md()
                    .text_xs()
                    .text_color(palette.fg)
                    .child(Spinner::new().small())
                    .child(busy.clone()),
            );
        }

        root.into_any_element()
    }

    fn remove_recent(&mut self, path: String, cx: &mut Context<Self>) {
        self.state.recent.retain(|r| r.path != path);
        self.save_state();
        cx.notify();
    }

    fn toggle_favorite(&mut self, path: String, cx: &mut Context<Self>) {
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

    fn show_modal(&mut self, title: &str, body: String, cx: &mut Context<Self>) {
        self.modal = Some(Modal {
            title: title.into(),
            body,
            image: None,
        });
        self.panel = Panel::None;
        cx.notify();
    }

    fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        cx.notify();
    }

    fn handle_link_click(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Some(src) = url.strip_prefix("img:") {
            self.modal = Some(Modal {
                title: "Image".into(),
                body: String::new(),
                image: Some(src.to_string()),
            });
            cx.notify();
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
            self.passphrase_modal = false;
            self.open_file_inner(path, Some(pp), window, cx);
            cx.notify();
        }
    }

    fn cancel_passphrase(&mut self, cx: &mut Context<Self>) {
        self.passphrase_pending = None;
        self.passphrase_error.clear();
        self.passphrase_modal = false;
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
    fn stop_tts(&mut self) {
        if let Some(engine) = &mut self.tts_engine {
            let _ = engine.stop();
        }
        self.tts_speaking = false;
        self.tts_active_snippet = None;
    }

    fn apply_tts_rate(engine: &mut tts::Tts, mult: f32) {
        let normal = engine.normal_rate();
        let min = engine.min_rate();
        let max = engine.max_rate();
        let rate = if mult <= 1.0 {
            let t = ((mult - 0.5) / 0.5).clamp(0.0, 1.0);
            min + t * (normal - min)
        } else {
            let t = ((mult - 1.0) / 1.5).clamp(0.0, 1.0);
            normal + t * (max - normal)
        };
        let _ = engine.set_rate(rate);
    }

    fn toggle_tts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tts_speaking {
            self.stop_tts();
            cx.notify();
            return;
        }
        let selected = Self::selected_text(window, cx);
        let text = if !selected.is_empty() {
            selected
        } else {
            self.tts_text.trim().to_string()
        };
        if text.is_empty() {
            notify_simple(
                window,
                cx,
                "Read Aloud",
                "No text to speak in this section.".into(),
            );
            return;
        }
        if self.tts_engine.is_none() {
            match tts::Tts::default() {
                Ok(engine) => self.tts_engine = Some(engine),
                Err(e) => {
                    notify_simple(window, cx, "TTS Unavailable", format!("{e}"));
                    return;
                }
            }
        }
        if let Some(engine) = &mut self.tts_engine {
            Self::apply_tts_rate(engine, self.tts_rate);
            let snippet = text
                .split(['.', '!', '?', '\n'])
                .map(str::trim)
                .find(|s| s.len() >= 4)
                .map(|s| s.chars().take(120).collect::<String>());
            if let Err(e) = engine.speak(text, true) {
                self.tts_speaking = false;
                self.tts_active_snippet = None;
                notify_simple(window, cx, "TTS Error", format!("{e}"));
            } else {
                self.tts_speaking = true;
                self.tts_active_snippet = snippet;
            }
        }
        cx.notify();
    }

    fn adjust_tts_rate(&mut self, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.tts_rate = (self.tts_rate + delta).clamp(0.5, 2.5);
        if let Some(engine) = &mut self.tts_engine {
            Self::apply_tts_rate(engine, self.tts_rate);
        }
        if self.tts_speaking {
            self.stop_tts();
            self.toggle_tts(window, cx);
        } else {
            cx.notify();
        }
    }

    fn toggle_zen_mode(&mut self, cx: &mut Context<Self>) {
        self.zen_mode = !self.zen_mode;
        cx.notify();
    }
    fn cycle_font(&mut self, cx: &mut Context<Self>) {
        const FONTS: [&str; 10] = [
            "sans-serif",
            "serif",
            "monospace",
            "system-ui",
            "Georgia",
            "Bookerly",
            "Palatino",
            "OpenDyslexic",
            "Cascadia Code",
            "Courier New",
        ];
        let i = FONTS
            .iter()
            .position(|f| *f == self.font_family)
            .unwrap_or(0);
        self.font_family = FONTS[(i + 1) % FONTS.len()].to_string();
        self.sync_state();
        cx.notify();
    }
    fn set_theme(&mut self, theme: &str, cx: &mut Context<Self>) {
        self.theme = theme.to_string();
        self.dark = is_dark_theme(&self.theme);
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
    fn toggle_rtl(&mut self, cx: &mut Context<Self>) {
        self.rtl_mode = !self.rtl_mode;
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
    fn cycle_book_status(&mut self, path: String, cx: &mut Context<Self>) {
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
    fn show_about_modal(&mut self, cx: &mut Context<Self>) {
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
        self.show_modal("About eParna", about, cx);
    }

    fn show_shortcuts_modal(&mut self, cx: &mut Context<Self>) {
        let help = "\
Keyboard Shortcuts:

Navigation:
  → / PgDown / Space   Next section (or Previous in Manga RTL)
  ← / PgUp / Shift+Spc Previous section (or Next in Manga RTL)
  Alt + ← / Backspace  Jump back to previous location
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

        self.show_modal("Keyboard Shortcuts", help.into(), cx);
    }
    fn toggle_two_page(&mut self, cx: &mut Context<Self>) {
        self.two_page = !self.two_page;
        if self.two_page {
            if self.cached_dom2.is_none()
                && let Some(book) = &self.book
                && let Ok(sec2) = book.get_section(self.current + 1)
            {
                let inlined2 = inline_svg_images(&sec2.processed_html, book, &sec2.full_path);
                self.cached_dom2 =
                    Some((self.current + 1, ebook_rs::EbookDomTree::parse(&inlined2)));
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
        self.export_modal = false;
        let book_clone = std::sync::Arc::clone(book);
        let label_s = label.to_string();
        self.busy_message = Some(format!("Exporting {label_s}…"));
        cx.notify();
        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let res = bg
                .spawn(async move {
                    let bytes = export_book_bytes(&book_clone, &path).map_err(|e| e.to_string())?;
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
        self.busy_message = Some("Exporting book…".into());
        cx.notify();
        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let res = bg
                .spawn(async move {
                    let bytes = export_book_bytes(&book_clone, &path).map_err(|e| e.to_string())?;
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
        self.busy_message = Some("Optimizing EPUB 3…".into());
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
                            "{} ({n} bytes · saved {} B, {} deduped assets, {} purged CSS rules)",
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
    fn render_modal_overlay(
        &self,
        palette: ThemePalette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let m = self.modal.as_ref()?;
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(rgba(0x00000088))
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, _, cx| v.close_modal(cx)),
                )
                .child(
                    v_flex()
                        .w(px(720.0))
                        .max_h(px(560.0))
                        .gap_3()
                        .rounded_lg()
                        .bg(palette.bg)
                        .text_color(palette.fg)
                        .border_1()
                        .border_color(palette.border)
                        .p_4()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(16.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(m.title.clone()),
                                )
                                .child(
                                    Button::new("modal-x")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Close)
                                        .tooltip("Close (Esc)")
                                        .on_click(cx.listener(|v, _, _, cx| v.close_modal(cx))),
                                ),
                        )
                        .child(if let Some(src) = &m.image {
                            if let Some(im) =
                                crate::renderer::decode_data_uri_image(src, &self.image_cache)
                            {
                                div()
                                    .flex_1()
                                    .max_h(px(440.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .overflow_hidden()
                                    .child(
                                        img(ImageSource::Image(im))
                                            .max_w(px(660.0))
                                            .max_h(px(420.0))
                                            .object_fit(ObjectFit::ScaleDown),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_1()
                                    .max_h(px(440.0))
                                    .child(
                                        TextView::html(
                                            "modal-image",
                                            format!("<img src='{}' style='max-width:100%' />", src),
                                        )
                                        .scrollable(true),
                                    )
                                    .into_any_element()
                            }
                        } else {
                            div()
                                .id("modal-body-scroll")
                                .flex_1()
                                .max_h(px(440.0))
                                .overflow_y_scrollbar()
                                .p_3()
                                .rounded_md()
                                .bg(palette.surface)
                                .border_1()
                                .border_color(palette.border)
                                .text_size(px(12.5))
                                .line_height(px(19.0))
                                .font_family(crate::renderer::resolve_font_family("monospace"))
                                .text_color(palette.fg)
                                .child(gpui_kit::base::SelectableText::new(
                                    "modal-body-text",
                                    m.body.clone(),
                                ))
                                .into_any_element()
                        })
                        .child(
                            h_flex().justify_end().child(
                                Button::new("modal-close")
                                    .primary()
                                    .label("Close")
                                    .on_click(cx.listener(|v, _, _, cx| v.close_modal(cx))),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Render for ReaderView {
    #[allow(refining_impl_trait)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let bg_in = self.custom_bg_input.read(cx).value().to_string();
        if bg_in != self.custom_bg {
            self.custom_bg = bg_in;
        }
        let fg_in = self.custom_fg_input.read(cx).value().to_string();
        if fg_in != self.custom_fg {
            self.custom_fg = fg_in;
        }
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
                Some(window),
                cx,
            );
        }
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
                    status_time_parts.push(format!("{rem_words} words · ~{ch_mins}m left in ch."));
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
                    status_time_parts.push(format!("{rem_words} words · ~{sec_mins}m left in ch."));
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
        let status_left = status_left_parts.join("  ·  ");
        let status_center = status_time_parts.join("  ·  ");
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

        let on_open = cx.listener(|view, _ev, window, cx| {
            if let Some(path) = pick_ebook_file() {
                view.open_file(path, window, cx);
            }
        });
        let on_prev = cx.listener(|view, _ev, _w, cx| view.prev(cx));
        let on_next = cx.listener(|view, _ev, _w, cx| view.next(cx));
        let on_search = cx.listener(|view, _ev, _w, cx| view.do_search(cx));
        let on_bm = cx.listener(|view, _ev, window, cx| view.toggle_bookmark(window, cx));
        let on_add_note = cx.listener(|view, _ev, window, cx| view.add_annotation(window, cx));
        let on_highlight =
            cx.listener(|view, _ev, window, cx| view.highlight_selection(window, cx));
        let on_copy = cx.listener(|view, _ev, window, cx| view.copy_selection(window, cx));
        let on_lib = cx.listener(|view, _ev, window, cx| {
            window.set_window_title("eParna");
            view.go_library(cx);
        });
        let on_fs = cx.listener(|view, _ev, window, cx| view.toggle_fullscreen(window, cx));

        let sidebar = match self.sidebar_mode {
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
                                    .text_size(px(10.0))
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
                            format!("· {}", truncate(&item.label, max_chars))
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
                    color_row = color_row.child(highlight_dot(
                        format!("col-{color_name}"),
                        color_name,
                        selected,
                        palette.fg,
                        cx.listener(move |v, _, _, cx| {
                            v.highlight_color = c.clone();
                            cx.notify();
                        }),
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
                                                            "Sec {} · {kind_label}",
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
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.show_modal(
                                        &format!("Footnote {label}"),
                                        text_clone.clone(),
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
                                .child(
                                    if !self.dict_registry.is_empty() || self.stardict.is_some() {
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
                                    },
                                ),
                        )
                        .child(
                            Button::new("load_stardict")
                                .xsmall()
                                .outline()
                                .label("Load dict\u{2026}")
                                .tooltip("Load StarDict (.ifo) or FreeDict TEI (.tei, .xml)")
                                .on_click(cx.listener(|view, _, window, cx| {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .add_filter("Dictionaries", &["ifo", "tei", "xml"])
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
                                        if ext == "tei" || ext == "xml" {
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
                                        } else if let Some(parent) = path.parent()
                                            && let Ok(provider) =
                                                ebook_rs::StarDictProvider::from_dir(parent, &stem)
                                        {
                                            view.dict_registry.register(provider);
                                            view.stardict_name = stem.clone();
                                            notify_simple(
                                                window,
                                                cx,
                                                "Dictionary loaded",
                                                format!("Loaded StarDict {stem}"),
                                            );
                                        } else {
                                            match StarDict::load(&path) {
                                                Ok(sd) => {
                                                    view.stardict_name = stem;
                                                    view.stardict = Some(sd);
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "Dictionary loaded",
                                                        format!("Loaded {}", view.stardict_name),
                                                    );
                                                }
                                                Err(e) => {
                                                    notify_simple(
                                                        window,
                                                        cx,
                                                        "Dict load failed",
                                                        e,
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
                        format!("Searching Wikipedia for \u{201c}{}\u{201d}...", word);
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
                    view.dictionary_result = format!("Translating \u{201c}{}\u{201d}...", text);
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
        };

        let sb_selected_idx = match self.sidebar_mode {
            SidebarMode::Contents => 0,
            SidebarMode::Bookmarks => 1,
            SidebarMode::Annotations => 2,
            SidebarMode::Search => 3,
            SidebarMode::Footnotes => 4,
            SidebarMode::Dictionary => 5,
        };
        let sb_title = match self.sidebar_mode {
            SidebarMode::Contents => format!("Contents · {}", self.toc_items.len()),
            SidebarMode::Bookmarks => format!("Bookmarks · {}", self.bookmarks.len()),
            SidebarMode::Annotations => format!("Notes · {}", self.annotations.len()),
            SidebarMode::Search => {
                if self.search_results.is_empty() {
                    "Search".to_string()
                } else {
                    format!("Search · {}", self.search_results.len())
                }
            }
            SidebarMode::Footnotes => format!("Footnotes · {}", self.cached_footnotes.len()),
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
                .child(div().text_sm().text_color(palette.muted).child("·"))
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

        let aa_btn = {
            let b = Button::new("aa")
                .small()
                .icon(IconName::ALargeSmall)
                .tooltip("Appearance & typography (P)");
            let b = if self.panel == Panel::Typography {
                b.outline()
            } else {
                b.ghost()
            };
            b.on_click(cx.listener(|view, _, _, cx| {
                view.panel = if view.panel == Panel::Typography {
                    Panel::None
                } else {
                    Panel::Typography
                };
                cx.notify();
            }))
        };

        let more_btn = {
            let b = Button::new("more")
                .small()
                .icon(IconName::Ellipsis)
                .tooltip("Book actions & navigation");
            let b = if self.panel == Panel::Actions {
                b.outline()
            } else {
                b.ghost()
            };
            b.on_click(cx.listener(|view, _, _, cx| {
                view.panel = if view.panel == Panel::Actions {
                    Panel::None
                } else {
                    Panel::Actions
                };
                cx.notify();
            }))
        };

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
            .child(highlight_dot(
                "hl-col".to_string(),
                &self.highlight_color,
                true,
                palette.border,
                cx.listener(|v, _, _, cx| v.cycle_highlight_color(cx)),
            ))
            .child(tts_btn)
            .child(Separator::vertical().h(px(16.0)).color(palette.border))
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
            .child(aa_btn)
            .child(
                Button::new("zen-hdr")
                    .small()
                    .ghost()
                    .icon(IconName::Maximize)
                    .tooltip("Distraction-free Zen mode (Z)")
                    .on_click(cx.listener(|view, _, _, cx| view.toggle_zen_mode(cx))),
            )
            .child(more_btn);

        let header = h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .gap_3()
            .px_3()
            .py_1p5()
            .bg(palette.surface)
            .border_b_1()
            .border_color(palette.border)
            .child(left_controls)
            .child(header_title_el)
            .child(right_controls);

        let mut theme_grid = h_flex().gap_2().flex_wrap();
        for &(theme_name, short_label) in THEME_PRESETS {
            let selected = self.theme == theme_name;
            let name_owned = theme_name.to_string();
            let swatch_palette = theme_palette_for(theme_name, &self.custom_bg, &self.custom_fg);
            theme_grid = theme_grid.child(theme_swatch(
                format!("th-sw-{theme_name}"),
                short_label,
                swatch_palette,
                selected,
                palette.fg,
                cx.listener(move |v, _, _, cx| v.set_theme(&name_owned, cx)),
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
            .w(px(352.0))
            .max_h(px(560.0))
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
            )
            .child(theme_grid);

        if self.theme == "Custom" {
            typography_popover = typography_popover.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().text_color(palette.muted).child("Bg"))
                    .child(Input::new(&self.custom_bg_input).xsmall().w(px(108.0)))
                    .child(div().text_xs().text_color(palette.muted).child("Fg"))
                    .child(Input::new(&self.custom_fg_input).xsmall().w(px(108.0))),
            );
        }

        typography_popover = typography_popover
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
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(palette.muted)
                                    .child(self.font_family.clone()),
                            )
                            .child(
                                Button::new("tf-cycle")
                                    .xsmall()
                                    .outline()
                                    .label("Next font")
                                    .on_click(cx.listener(|v, _, _, cx| v.cycle_font(cx))),
                            ),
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
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_font_size(-1.0, cx)))
                    .into_any_element(),
                Button::new("fs-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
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
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_line_height(-0.1, cx)))
                    .into_any_element(),
                Button::new("lh-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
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
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_margin(-4.0, cx)))
                    .into_any_element(),
                Button::new("mg-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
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
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_width(-40.0, cx)))
                    .into_any_element(),
                Button::new("mw-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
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
                    .on_click(cx.listener(|v, _, _, cx| v.adjust_wpm(-20, cx)))
                    .into_any_element(),
                Button::new("wpm-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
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
                    .on_click(cx.listener(|v, _, window, cx| v.adjust_tts_rate(-0.1, window, cx)))
                    .into_any_element(),
                Button::new("tts-inc")
                    .xsmall()
                    .outline()
                    .icon(IconName::Plus)
                    .on_click(cx.listener(|v, _, window, cx| v.adjust_tts_rate(0.1, window, cx)))
                    .into_any_element(),
            ));

        let actions_popover = v_flex()
            .w(px(268.0))
            .gap_1p5()
            .p_3()
            .rounded_lg()
            .bg(palette.surface)
            .text_color(palette.fg)
            .border_1()
            .border_color(palette.border)
            .shadow_lg()
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.muted)
                    .child("NAVIGATE"),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(Input::new(&self.goto_input).small().flex_1())
                    .child(
                        Button::new("go")
                            .small()
                            .outline()
                            .label("Go")
                            .on_click(cx.listener(|v, _ev, _w, cx| {
                                let s = v.goto_input.read(cx).value().trim().to_string();
                                if s.ends_with('%') {
                                    if let Ok(pct) = s.trim_end_matches('%').trim().parse::<f32>()
                                        && let Some(book) = &v.book
                                    {
                                        let total = book.sections().len();
                                        if total > 0 {
                                            let idx =
                                                ((pct / 100.0) * (total as f32)).round() as usize;
                                            v.jump(idx.min(total.saturating_sub(1)), cx);
                                        }
                                    }
                                } else if let Ok(n) = s.parse::<usize>() {
                                    v.jump(n.saturating_sub(1), cx);
                                }
                                v.panel = Panel::None;
                                cx.notify();
                            })),
                    ),
            )
            .child(Separator::horizontal().color(palette.border))
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.muted)
                    .child("BOOK"),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        Button::new("info")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Info)
                            .label("Book info\u{2026}")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::None;
                                if let Some(body) = v.book_info_body() {
                                    v.show_modal("Book info", body, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("xray")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Search)
                            .label("X-Ray entities\u{2026}")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::None;
                                if let Some(book) = &v.book {
                                    v.xray_modal = Some(book.build_xray(40));
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("validate")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Check)
                            .label("Validate structure\u{2026}")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::None;
                                if let Some(body) = v.validation_body() {
                                    v.show_modal("Validation", body, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("citations")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::FileText)
                            .label("Citations\u{2026}")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::None;
                                if let Some(body) = v.citations_body() {
                                    v.show_modal("Citations (BibTeX, APA, MLA, Chicago)", body, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("exportbook")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::BookOpen)
                            .label("Export / Convert\u{2026}")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::None;
                                v.export_modal = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("optimizeepub")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::RotateCw)
                            .label("Optimize EPUB\u{2026}")
                            .on_click(cx.listener(|v, _, window, cx| {
                                v.panel = Panel::None;
                                v.optimize_epub(window, cx);
                            })),
                    )
                    .child(
                        Button::new("export")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::FileText)
                            .label("Export notes\u{2026}")
                            .on_click(cx.listener(|v, _, window, cx| {
                                v.panel = Panel::None;
                                v.export_annotations(window, cx);
                            })),
                    ),
            )
            .child(Separator::horizontal().color(palette.border))
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.muted)
                    .child("READING & WINDOW"),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        Button::new("copy-act")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Copy)
                            .label("Copy selection")
                            .on_click(on_copy),
                    )
                    .child(
                        Button::new("flow-act")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .label(if self.rtl_mode {
                                "Reading flow: RTL"
                            } else {
                                "Reading flow: LTR"
                            })
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.rtl_mode = !v.rtl_mode;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("open-act")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::FolderOpen)
                            .label("Open file\u{2026}")
                            .on_click(on_open),
                    )
                    .child(
                        Button::new("fs")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Maximize)
                            .label("Fullscreen (F11)")
                            .on_click(on_fs),
                    )
                    .child(
                        Button::new("newwin")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .label("New window")
                            .on_click(cx.listener(|_view, _ev, _window, cx| {
                                let options = window_options();
                                cx.open_window(options, |window, cx| {
                                    let view = cx.new(|cx| ReaderView::new(window, cx));
                                    cx.new(|cx| Root::new(view, window, cx))
                                })
                                .ok();
                            })),
                    )
                    .child(
                        Button::new("sync-export")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Copy)
                            .label("Export sync JSON\u{2026}")
                            .on_click(cx.listener(|v, _, window, cx| {
                                v.panel = Panel::None;
                                v.sync_state();
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name("eparna-sync.json")
                                    .add_filter("JSON", &["json"])
                                    .save_file()
                                {
                                    let sync = build_sync_state(&v.state);
                                    match serde_json::to_string_pretty(&sync)
                                        .map_err(|e| e.to_string())
                                        .and_then(|s| {
                                            std::fs::write(&path, s).map_err(|e| e.to_string())
                                        }) {
                                        Ok(()) => notify_simple(
                                            window,
                                            cx,
                                            "Sync Exported",
                                            format!("{}", path.display()),
                                        ),
                                        Err(e) => {
                                            notify_simple(window, cx, "Sync Export Failed", e)
                                        }
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sync-import")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::FolderOpen)
                            .label("Import sync JSON\u{2026}")
                            .on_click(cx.listener(|v, _, window, cx| {
                                v.panel = Panel::None;
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("JSON", &["json"])
                                    .pick_file()
                                {
                                    match std::fs::read_to_string(&path)
                                        .map_err(|e| e.to_string())
                                        .and_then(|s| {
                                            serde_json::from_str::<ebook_rs::SyncState>(&s)
                                                .map_err(|e| e.to_string())
                                        }) {
                                        Ok(remote) => {
                                            let count = merge_sync_state(&mut v.state, &remote);
                                            v.save_state();
                                            notify_simple(
                                                window,
                                                cx,
                                                "Sync Merged",
                                                format!("Updated {count} book(s)"),
                                            );
                                        }
                                        Err(e) => {
                                            notify_simple(window, cx, "Sync Import Failed", e)
                                        }
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sc-modal")
                            .small()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Info)
                            .label("Keyboard shortcuts (?)")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::None;
                                v.show_shortcuts_modal(cx);
                            })),
                    ),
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
                .child(Input::new(&self.find_in_page_input).small().w(px(240.0)))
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

        let floating_popover: Option<AnyElement> = match self.panel {
            Panel::Typography => Some(
                div()
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, _, cx| {
                            v.panel = Panel::None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(50.0))
                            .right(px(12.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(typography_popover),
                    )
                    .into_any_element(),
            ),
            Panel::Actions => Some(
                div()
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, _, cx| {
                            v.panel = Panel::None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(50.0))
                            .right(px(12.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(actions_popover),
                    )
                    .into_any_element(),
            ),
            Panel::None => None,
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
            move |url: &str, _window: &mut Window, cx: &mut App| {
                let url = url.to_string();
                view.update(cx, |v, cx| v.handle_link_click(&url, cx));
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
                            move |url, _event, _window, cx| {
                                let url = url.to_string();
                                view.update(cx, |v, cx| v.handle_link_click(&url, cx));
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

        let sidebar_w = self.sidebar_width;
        let sidebar_panel = div()
            .w(px(sidebar_w))
            .min_w(px(sidebar_w))
            .max_w(px(sidebar_w))
            .flex_shrink(0.0)
            .h_full()
            .border_r_1()
            .border_color(palette.border)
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
            h_flex().flex_1().size_full().min_w(px(0.0)).child(content)
        } else {
            h_flex()
                .flex_1()
                .size_full()
                .min_w(px(0.0))
                .child(sidebar_panel)
                .child(content)
        };

        let on_key = cx.listener(|view, event: &KeyDownEvent, window, cx| {
            let key = event.keystroke.key.to_ascii_lowercase();
            let ctrl = event.keystroke.modifiers.control;
            let alt = event.keystroke.modifiers.alt;

            if key == "escape" {
                if view.command_palette_open {
                    view.command_palette_open = false;
                    cx.notify();
                } else if view.passphrase_modal {
                    view.cancel_passphrase(cx);
                } else if view.export_modal {
                    view.export_modal = false;
                    cx.notify();
                } else if view.xray_modal.is_some() {
                    view.xray_modal = None;
                    cx.notify();
                } else if view.footnote_popover.is_some() {
                    view.footnote_popover = None;
                    cx.notify();
                } else if view.modal.is_some() {
                    view.close_modal(cx);
                } else if view.show_find_bar {
                    view.show_find_bar = false;
                    view.active_search_query.clear();
                    view.load_current(cx);
                    cx.notify();
                } else if view.zen_mode {
                    view.zen_mode = false;
                    cx.notify();
                } else if view.panel != Panel::None {
                    view.panel = Panel::None;
                    cx.notify();
                } else if !view.show_library {
                    window.set_window_title("eParna");
                    view.go_library(cx);
                }
                return;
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
                    "?" | "f1" => view.show_shortcuts_modal(cx),
                    "/" if event.keystroke.modifiers.shift => view.show_shortcuts_modal(cx),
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

        let overlay: Option<AnyElement> =
            if self.export_modal {
                const EXPORT_GROUPS: &[(&str, &[(&str, &str)])] = &[
                    (
                        "E-Readers",
                        &[
                            ("EPUB 3", "epub"),
                            ("Kobo KEPUB", "kepub.epub"),
                            ("Amazon KFX", "kfx"),
                            ("Kindle MOBI", "mobi"),
                            ("Kindle AZW3", "azw3"),
                        ],
                    ),
                    (
                        "Documents",
                        &[
                            ("PDF", "pdf"),
                            ("Word DOCX", "docx"),
                            ("OpenDocument ODT", "odt"),
                            ("Rich Text RTF", "rtf"),
                            ("PowerPoint PPTX", "pptx"),
                            ("FictionBook 2", "fb2"),
                        ],
                    ),
                    (
                        "Markup & Web",
                        &[
                            ("Markdown", "md"),
                            ("Plain Text", "txt"),
                            ("HTML5", "html"),
                            ("HTMLZ", "htmlz"),
                            ("TXTZ", "txtz"),
                            ("OEB Package", "oeb"),
                            ("ZIP Bundle", "zip"),
                        ],
                    ),
                    (
                        "Academic & Technical",
                        &[
                            ("LaTeX (.tex)", "tex"),
                            ("Typst (.typ)", "typ"),
                            ("AsciiDoc (.adoc)", "adoc"),
                            ("Org-mode (.org)", "org"),
                            ("reST (.rst)", "rst"),
                        ],
                    ),
                    (
                        "Legacy & AI",
                        &[
                            ("Microsoft Reader (.lit)", "lit"),
                            ("PalmDB (.pdb)", "pdb"),
                            ("PMLZ", "pmlz"),
                            ("Rocket eBook (.rb)", "rb"),
                            ("Psion TCR", "tcr"),
                            ("RAG Chunks (.json)", "json"),
                            ("WebPub Manifest (.webpub.json)", "webpub.json"),
                        ],
                    ),
                ];
                let mut groups_col = v_flex().gap_3();
                for &(group_name, formats) in EXPORT_GROUPS {
                    let mut row = h_flex().gap_2().flex_wrap();
                    for &(label, ext) in formats {
                        if !is_supported_output_format(ext) {
                            continue;
                        }
                        let lbl = label.to_string();
                        let ext_s = ext.to_string();
                        row = row.child(
                            Button::new(format!("exp-fmt-{ext}"))
                                .outline()
                                .label(label)
                                .on_click(cx.listener(move |v, _, window, cx| {
                                    v.export_book_as(&lbl, &ext_s, window, cx);
                                })),
                        );
                    }
                    groups_col = groups_col.child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.muted)
                                    .child(group_name.to_uppercase()),
                            )
                            .child(row),
                    );
                }
                Some(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x00000088))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|v, _, _, cx| {
                                v.export_modal = false;
                                cx.notify();
                            }),
                        )
                        .child(
                            v_flex()
                                .w(px(640.0))
                                .max_h(px(560.0))
                                .gap_3()
                                .rounded_lg()
                                .bg(palette.bg)
                                .text_color(palette.fg)
                                .border_1()
                                .border_color(palette.border)
                                .p_4()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(px(16.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child("Export / Convert Book"),
                                        )
                                        .child(
                                            Button::new("exp-modal-x")
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::Close)
                                                .tooltip("Close (Esc)")
                                                .on_click(cx.listener(|v, _, _, cx| {
                                                    v.export_modal = false;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("exp-modal-scroll")
                                        .flex_1()
                                        .overflow_y_scrollbar()
                                        .child(groups_col),
                                )
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            Button::new("exp-all-dialog")
                                                .ghost()
                                                .label("Custom filename\u{2026}")
                                                .on_click(cx.listener(|v, _, window, cx| {
                                                    v.export_modal = false;
                                                    v.export_book_dialog(window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("exp-modal-close")
                                                .ghost()
                                                .label("Cancel")
                                                .on_click(cx.listener(|v, _, _, cx| {
                                                    v.export_modal = false;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        .into_any_element(),
                )
            } else if let Some(xray) = &self.xray_modal {
                let mut list = v_flex().gap_2();
                if xray.entities.is_empty() {
                    list = list.child(empty_state(
                        IconName::Search,
                        "No recurring entities",
                        "No recurring characters, places, or key terms were detected in this book.",
                        palette,
                    ));
                } else {
                    for (i, entity) in xray.entities.iter().enumerate() {
                        let mut ch_row = h_flex().gap_1().flex_wrap().items_center();
                        for &sec_idx in entity.chapters.iter().take(6) {
                            ch_row = ch_row.child(
                                Button::new(format!("xray-{i}-sec-{sec_idx}"))
                                    .xsmall()
                                    .outline()
                                    .label(format!("Sec {}", sec_idx + 1))
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.xray_modal = None;
                                        v.jump(sec_idx, cx);
                                    })),
                            );
                        }
                        let mut card = v_flex()
                            .w_full()
                            .p_2p5()
                            .gap_1p5()
                            .rounded_md()
                            .bg(palette.surface)
                            .border_1()
                            .border_color(palette.border)
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(entity.name.clone()),
                                            )
                                            .child(
                                                Tag::secondary()
                                                    .xsmall()
                                                    .child(entity.kind.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(palette.muted)
                                            .child(format!("{} mentions", entity.count)),
                                    ),
                            );
                        let excerpt = entity.first_appearance.excerpt.trim();
                        if !excerpt.is_empty() {
                            card = card.child(
                                div()
                                    .text_xs()
                                    .text_color(palette.muted)
                                    .child(format!("\"{excerpt}\"")),
                            );
                        }
                        if !entity.chapters.is_empty() {
                            card = card.child(ch_row);
                        }
                        list = list.child(card);
                    }
                }
                Some(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x00000088))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|v, _, _, cx| {
                                v.xray_modal = None;
                                cx.notify();
                            }),
                        )
                        .child(
                            v_flex()
                                .w(px(640.0))
                                .max_h(px(560.0))
                                .gap_3()
                                .rounded_lg()
                                .bg(palette.bg)
                                .text_color(palette.fg)
                                .border_1()
                                .border_color(palette.border)
                                .p_4()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child("X-Ray Entities"),
                                                )
                                                .child(Tag::secondary().xsmall().child(format!(
                                                    "{} total",
                                                    xray.total_entities
                                                ))),
                                        )
                                        .child(
                                            Button::new("xray-modal-x")
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::Close)
                                                .tooltip("Close (Esc)")
                                                .on_click(cx.listener(|v, _, _, cx| {
                                                    v.xray_modal = None;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("xray-modal-scroll")
                                        .flex_1()
                                        .overflow_y_scrollbar()
                                        .child(list),
                                ),
                        )
                        .into_any_element(),
                )
            } else if self.modal.is_some() {
                self.render_modal_overlay(palette, cx)
            } else if self.passphrase_modal {
                Some(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x00000088))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|v, _, _, cx| v.cancel_passphrase(cx)),
                        )
                        .child(
                            v_flex()
                                .w(px(420.0))
                                .gap_3()
                                .rounded_lg()
                                .bg(palette.bg)
                                .text_color(palette.fg)
                                .border_1()
                                .border_color(palette.border)
                                .p_4()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .text_size(px(16.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Passphrase required"),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(palette.muted)
                                        .child(self.passphrase_error.clone()),
                                )
                                .child(Input::new(&self.passphrase_input))
                                .child(h_flex().justify_end().gap_2().children([
                                    Button::new("pp-cancel").ghost().label("Cancel").on_click(
                                        cx.listener(|v, _, _, cx| v.cancel_passphrase(cx)),
                                    ),
                                    Button::new("pp-submit").primary().label("Open").on_click(
                                        cx.listener(|v, _, window, cx| {
                                            v.submit_passphrase(window, cx)
                                        }),
                                    ),
                                ])),
                        )
                        .into_any_element(),
                )
            } else {
                None
            };

        let mut status_left_line = if self.paginated_mode {
            format!(
                "{status_left}  ·  Page {}/{}",
                (self.current_page + 1).min(self.total_pages.max(1)),
                self.total_pages.max(1)
            )
        } else {
            status_left
        };
        if !self.selection_status.is_empty() {
            status_left_line = format!("{status_left_line}  ·  {}", self.selection_status);
        }

        let total_secs = self.book.as_ref().map(|b| b.sections().len()).unwrap_or(0);
        let scrubber_preview = std::sync::Arc::new({
            let total_secs = total_secs.max(1);
            move |pct: f32| {
                let sec_num =
                    (((pct / 100.0) * total_secs as f32).floor() as usize + 1).min(total_secs);
                format!("Sec {sec_num}/{total_secs} · {pct:.1}%")
            }
        });
        let scrubber_seek = std::sync::Arc::new({
            let view = view.clone();
            move |pct: f32, _window: &mut Window, cx: &mut App| {
                view.update(cx, |v, cx| v.jump_to_percentage(pct, cx));
            }
        });
        let accent_color: Hsla = if is_palette_dark(&self.theme, &palette) {
            rgb(0x60a5fa).into()
        } else {
            rgb(0x2563eb).into()
        };

        let bottom_bar = v_flex()
            .w_full()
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
                            .text_size(px(11.0))
                            .text_color(palette.muted)
                            .child(status_left_line),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_center()
                            .text_size(px(11.0))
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
                                    .tooltip("Go to section or percentage")
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.panel = if v.panel == Panel::Actions {
                                            Panel::None
                                        } else {
                                            Panel::Actions
                                        };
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

        let mut root = if self.zen_mode
            && self.modal.is_none()
            && self.xray_modal.is_none()
            && !self.passphrase_modal
            && !self.export_modal
            && !self.command_palette_open
        {
            v_flex()
                .relative()
                .size_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .bg(bg)
                .text_color(fg)
                .track_focus(&self.focus_handle)
                .on_key_down(on_key)
                .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                    view.handle_dropped_paths(paths, window, cx);
                }))
                .child(div().flex_1().size_full().overflow_hidden().child(body))
                .child(
                    div().absolute().top_2().right_3().child(
                        Button::new("exit-zen")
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
                        .text_size(px(11.0))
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
                .on_key_down(on_key)
                .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                    view.handle_dropped_paths(paths, window, cx);
                }))
                .child(header)
                .child(find_bar)
                .child(body)
                .child(bottom_bar)
        };

        if let Some(pop) = floating_popover
            && !self.zen_mode
            && overlay.is_none()
            && !self.command_palette_open
        {
            root = root.child(pop);
        }

        // Floating selection action bar (anchored above selection when bounds are known)
        let sel_preview = if overlay.is_none() && !self.command_palette_open {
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
                sel_bar = sel_bar.child(highlight_dot(
                    format!("fsel-{color_name}"),
                    color_name,
                    selected,
                    palette.fg,
                    cx.listener(move |v, _, window, cx| {
                        v.highlight_color = c.clone();
                        v.highlight_selection(window, cx);
                    }),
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
                        .bottom(px(54.0))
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
                            .w(px(360.0))
                            .max_h(px(220.0))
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
                                                    .on_click(cx.listener(move |v, _, _, cx| {
                                                        v.footnote_popover = None;
                                                        v.show_modal(
                                                            &title_exp,
                                                            body_exp.clone(),
                                                            cx,
                                                        );
                                                    })),
                                            )
                                            .child(
                                                Button::new("fn-pop-close")
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Close)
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
                                    .line_height(px(18.0))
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
            let mut cp_items: Vec<AnyElement> = Vec::new();
            let mut count = 0usize;

            for (i, lm) in self.landmarks.iter().enumerate() {
                if count >= 14 {
                    break;
                }
                if cp_q.is_empty() || lm.label.to_ascii_lowercase().contains(&cp_q) {
                    let idx = lm.section_index;
                    cp_items.push(
                        Button::new(format!("cp-lm-{i}"))
                            .ghost()
                            .label(format!("Landmark: {}", truncate(&lm.label, 48)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.command_palette_open = false;
                                v.jump(idx, cx);
                            }))
                            .into_any_element(),
                    );
                    count += 1;
                }
            }
            for (i, item) in self.toc_items.iter().enumerate() {
                if count >= 14 {
                    break;
                }
                if cp_q.is_empty() || item.label.to_ascii_lowercase().contains(&cp_q) {
                    let idx = item.section_index;
                    cp_items.push(
                        Button::new(format!("cp-toc-{i}"))
                            .ghost()
                            .label(format!("Chapter: {}", truncate(&item.label, 48)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.command_palette_open = false;
                                v.active_toc_index = Some(i);
                                v.jump(idx, cx);
                            }))
                            .into_any_element(),
                    );
                    count += 1;
                }
            }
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
                if count >= 14 {
                    break;
                }
                if cp_q.is_empty() || format!("theme {t}").to_ascii_lowercase().contains(&cp_q) {
                    let theme_name = t.to_string();
                    cp_items.push(
                        Button::new(format!("cp-th-{t}"))
                            .ghost()
                            .label(format!("Theme: {t}"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.command_palette_open = false;
                                v.set_theme(&theme_name, cx);
                            }))
                            .into_any_element(),
                    );
                    count += 1;
                }
            }
            let actions: &[(&str, &str)] = &[
                ("zen", "Action: Toggle Zen Mode"),
                ("twopage", "Action: Toggle Two-Page Spread"),
                ("tts", "Action: Toggle Read Aloud"),
                ("info", "Action: Book Info & Analytics"),
                ("citations", "Action: Academic Citations"),
                ("validate", "Action: Validate EPUB"),
                ("optimize", "Action: Optimize EPUB 3"),
                ("export", "Action: Export Book…"),
                ("library", "Action: Back to Library"),
            ];
            for &(act_id, act_label) in actions {
                if count >= 14 {
                    break;
                }
                if cp_q.is_empty() || act_label.to_ascii_lowercase().contains(&cp_q) {
                    cp_items.push(
                        Button::new(format!("cp-act-{act_id}"))
                            .ghost()
                            .label(act_label)
                            .on_click(cx.listener(move |v, _, window, cx| {
                                v.command_palette_open = false;
                                match act_id {
                                    "zen" => v.toggle_zen_mode(cx),
                                    "twopage" => v.toggle_two_page(cx),
                                    "tts" => v.toggle_tts(window, cx),
                                    "info" => {
                                        if let Some(body) = v.book_info_body() {
                                            v.show_modal("Book Info", body, cx);
                                        }
                                    }
                                    "citations" => {
                                        if let Some(body) = v.citations_body() {
                                            v.show_modal(
                                                "Citations (BibTeX, APA, MLA, Chicago)",
                                                body,
                                                cx,
                                            );
                                        }
                                    }
                                    "validate" => {
                                        if let Some(body) = v.validation_body() {
                                            v.show_modal("EPUB Validation", body, cx);
                                        }
                                    }
                                    "optimize" => v.optimize_epub(window, cx),
                                    "export" => {
                                        v.export_modal = true;
                                        cx.notify();
                                    }
                                    "library" => {
                                        window.set_window_title("eParna");
                                        v.go_library(cx);
                                    }
                                    _ => {}
                                }
                            }))
                            .into_any_element(),
                    );
                    count += 1;
                }
            }

            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x00000088))
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(72.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, _, cx| {
                            v.command_palette_open = false;
                            cx.notify();
                        }),
                    )
                    .child(
                        v_flex()
                            .w(px(520.0))
                            .max_h(px(460.0))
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
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Command Palette (Ctrl+K)"),
                                    )
                                    .child(
                                        Button::new("cp-close")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::Close)
                                            .tooltip("Close (Esc)")
                                            .on_click(cx.listener(|v, _, _, cx| {
                                                v.command_palette_open = false;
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
                                    .child(v_flex().gap_1().children(cp_items)),
                            ),
                    ),
            );
        }

        if let Some(ov) = overlay {
            root = root.child(ov);
        }

        if let Some(busy) = &self.busy_message {
            root = root.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .absolute()
                    .bottom(px(48.0))
                    .right(px(16.0))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border)
                    .shadow_md()
                    .text_xs()
                    .text_color(palette.fg)
                    .child(Spinner::new().small())
                    .child(busy.clone()),
            );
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
        ..Default::default()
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
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let options = window_options();
            cx.spawn(async move |cx| {
                cx.open_window(options, |window, cx| {
                    let view = cx.new(|cx| ReaderView::new(window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                })
                .expect("open window");
            })
            .detach();
        });
}
