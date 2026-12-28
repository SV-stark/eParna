# Changelog

All notable changes to **eParna Reader** are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.13.1] - 2026-12-28

### Added
- **GPUI Kit 1.2.0 Component Adoption (`src/dialogs.rs`, `src/main.rs`)**:
  - Added a `92×92` `RadialBarChart` daily-goal & reading breakdown ring (with `accessibility_label`) to `open_reading_stats_dialog()`.
  - Adopted `StatusBar` and `LiveRegion` (`reader-status-left-live`, `reader-status-center-live`) for the bottom reading status bar so assistive technology announces chapter, search, and TTS updates.

### Fixed
- **macOS CI & Release Timeouts (`.github/workflows/ci.yml`, `.github/workflows/release.yml`)**:
  - Added `timeout-minutes: 45` on CI `clippy`, `test`, and `build` jobs and `timeout-minutes: 60` on Release `build-local-artifacts` to prevent `macos-latest` (`aarch64-apple-darwin`) runner cancellations.

## [0.13.0] - 2026-12-28

### Added
- **Bloodrust Performance, Verification & Agent Setup (`bloodrust.toml`, `llms.txt`, `.github/workflows/bloodrust.yml`)**:
  - Added `bloodrust.toml` with `[budgets]`, `[build]`, `[bench]`, `[oracle]` (`cargo test --locked`), `[gate]`, and `[pgo]`.
  - Added root `llms.txt` documenting build/test/verify commands, profiles, `#![forbid(unsafe_code)]` discipline, and `cargo bloodrust` verification.
  - Added `.github/workflows/bloodrust.yml` CI workflow running `cache-audit --strict --json`, `gate --json`, and `score --json`.
  - Generated verified proof receipt (`bloodrust-proof.json`, `bloodrust-proof.md`).
  - Bloodrust score jumped from **`6 / 100` (`Baseline`)** to **`74 / 100` (`Crimson`)** (`meets_bloodrust_criteria: true`; `83 / 100` with Windows MSVC `lld-link.exe` counted).

### Changed & Improved
- **Dependencies (`Cargo.toml`, `Cargo.lock`)**:
  - Upgraded `gpui-kit` (`1.0.0` → **`1.2.0`**) and `ebook-rs` (`0.23.1` → **`0.24.0`**).
  - Updated 46 locked packages via `cargo update` (including `gpui-base 1.2.0`, `gpui-component* 1.2.0`, `gpui-kit-assets 1.2.0`, `gpui-fast* 0.1.25`, `flate2 1.2.0`, `ureq 3.6.1`, `tokio 1.55.1`, `thiserror 2.0.27`, `zbus 5.19.1 / 6.9.0`, `proc-macro2 1.0.113`, `syn 3.0.12`, `cc 1.16.0`).
  - Verified `hyphenation 0.8.4` only exposes `embed_all` and `embed_en-us`; retained `embed_all` to preserve multilingual hyphenation.
- **Profiles, Lints & CI (`Cargo.toml`, `.github/workflows/ci.yml`)**:
  - Added `[profile.dev]` (`debug = "line-tables-only"`), added `codegen-units = 1` and `strip = true` to `[profile.release]` and `[profile.dist]`, added opt-in `[profile.bloodrust]` (`lto = "fat"`, `codegen-units = 1`, `panic = "unwind"`, `strip = true`), and set `[lints.rust] unsafe_code = "forbid"`.
  - Switched `.github/workflows/ci.yml`'s `build` job to `cargo build --locked --profile dist` (ThinLTO) to reduce PR/main CI build times.
- **Hot-Path Allocation Reduction (`src/css_cascade.rs`, `src/export.rs`)**:
  - Rewrote `insert_soft_hyphens()` to slice words directly from `&str` and write straight into `out`, eliminating per-word heap allocations.
  - Replaced `out.push_str(&format!(...))` calls in `src/export.rs` (X-Ray formatting, Markdown annotation export, book info summary) with zero-alloc `write!`/`writeln!`.

## [0.12.0] - 2026-12-24

### Added
- **Seamless Chapter-to-Chapter Continuous Scroll (`src/main.rs`)**:
  - Added `.on_scroll(...)` (`ScrollEvent`) boundary crossing in single-column Scroll mode with a `400ms` cooldown (`last_continuous_turn`), advancing to the top of `section + 1` at the bottom and stepping back to the bottom of `section - 1` (`pending_scroll_fraction = Some(1.0)`) at the top.
- **TTS Voice Picker, Pause/Resume & Sleep Timer (`src/tts_controller.rs`, `src/main.rs`)**:
  - Added `toggle_tts_pause()`, `cycle_tts_voice()` (persisted to `state.tts_voice_name`), and epoch-guarded `cycle_tts_sleep_timer()` (`Off / 15m / 30m / 60m`), exposed under **TTS controls** in the Typography popover.
- **Reading Stats Dashboard & Daily Goals (`src/models.rs`, `src/dialogs.rs`, `src/library_view.rs`)**:
  - Added `ReadingStats`, `compute_reading_stats()`, persisted `daily_goal_mins` (default `30`), a Library header **Stats** button, and `open_reading_stats_dialog()` showing book counts, total time, annotations, bookmarks, `-10m / +10m` goal adjustment, and top 5 most-read books.
- **Auto-Scroll Mode (`src/main.rs`)**:
  - Added `toggle_auto_scroll()` and `adjust_auto_scroll_speed()` (`10–200 px/s`, persisted to `state.auto_scroll_speed`) with a smooth `60ms` background tick loop and Typography popover controls.
- **Configurable Reader Preferences & Per-Book Overrides (`src/models.rs`, `src/main.rs`)**:
  - Added persisted `continuous_scroll` toggle (`Off` / `On`) and `BookDisplayOverride` (`per_book_overrides`) to save, restore on open, or clear layout/typography settings per book.

### Changed & Improved
- **Dependencies & CI (`Cargo.toml`, `Cargo.lock`, `deny.toml`, `.github/workflows/ci.yml`)**:
  - Updated 42 dependencies via `cargo update` (including `gpui-kit` `1.0.0` -> `1.1.0`, `gpui-fast*` `0.1.23` -> `0.1.24`, `tokio` `1.54.2` -> `1.55.0`, `uuid` `1.29.3` -> `1.30.0`, `zbus` `6.7.0` -> `6.8.0`).
  - Upgraded `ebook-rs` from `0.22.0` to `0.23.1` and migrated API calls (`section()`, `resource_bytes()`, `tts_tokens()`, `section_by_href()`, `section_and_offset_by_cfi()`, `enable_lazy()`, `enable_mmap()`, `with_optimize_epub()`, `CaseSensitivity`, and `to_w3c_json*()` error mapping).
  - Removed stale `office_oxide` comments in `deny.toml` and `.github/workflows/ci.yml`, and added a cross-platform `cargo test --locked --all-features` matrix job to CI.
- **Networking & Persistence Hardening (`src/network.rs`, `src/config.rs`, `src/dev_log.rs`)**:
  - Switched HTTP requests to shared `LazyLock<ureq::Agent>` instances (`HTTP_AGENT`, `DOWNLOAD_AGENT`) with explicit connect, response, and global timeouts, body size limits (`8 MiB` API / `128 MiB` downloads), `http://`/`https://` URL scheme validation, `%20` path-segment encoding (`url_encode_path`), and surfaced HTTP/timeout errors.
  - Extracted `atomic_write()` in `src/config.rs` so `save_library_index()` writes atomically and logs errors; unified `legacy_config_path()` to use `directories::BaseDirs::config_dir()`.
  - Recovered from poisoned log mutexes in `src/dev_log.rs` so debug logs continue after a panic.
- **Logic & Robustness Fixes (`src/command_palette.rs`, `src/library.rs`, `src/html_utils.rs`, `src/scrubber.rs`, `src/models.rs`, `src/sidebar.rs`, `src/css_cascade.rs`, `src/dialogs.rs`, `src/export.rs`, `src/library_view.rs`, `src/actions.rs`, `src/main.rs`)**:
  - Fixed Command Palette input normalization, percentage jump clamping/scaling (`total - 1`), and empty-query section caps so themes and actions remain reachable.
  - Deduplicated hashes before indexing in `scan_folder_with_index()`, added canonical-path symlink cycle protection, normalized path separators (`\` -> `/`), and clamped `book_pct()` to `0..=100%`.
  - Added tag-boundary checks (`is_tag_boundary`) in `src/html_utils.rs`, made `strip_element()` ASCII case-insensitive, fixed multi-codepoint Unicode case folding in `highlight_in_html()`, and escaped single quotes in image lightbox/clickable-image `href` attributes (`src/html_utils.rs`, `src/dialogs.rs`).
  - Guarded `ProgressScrubber` progress and hover percentages with `.is_finite()` to prevent `NaN` layout geometry.
  - Restricted `href_to_index()` suffix matching to `/` path-segment boundaries and updated `relink_recent_book()` to merge annotations and deduplicate/sort bookmarks on path collision.
  - Added bounds checks before annotation removal and switched TOC/annotation/search jumps in `src/sidebar.rs` to `view.jump(...)` to preserve Back navigation history.
  - Made `!important` stripping case-insensitive and whitespace-tolerant in `src/css_cascade.rs`.
  - Hardened `sanitize_filename()` against Windows reserved device names and trailing dots/spaces, switched `build_sync_state()` annotation IDs to content hashes instead of shifting slice indices, deduplicated export format dispatch via `export_book_bytes_inner()`, and updated the stale `ebook-rs 0.21.0` doc comment in `src/export.rs`.
  - Inferred OPDS download temp-file extensions from URLs, guarded empty title stems, and included entry indices in OPDS button `ElementId`s in `src/library_view.rs`.
  - Switched keybindings in `src/actions.rs` from `ctrl-*` to `secondary-*` with a shared `mod_key()` display helper used in `show_shortcuts_modal()` and the empty-bookmarks hint.
  - Fixed remaining UTF-8 mojibake (`â€¦` -> `…`, `â†’` -> `→`, `â† ` -> `←`) and removed non-test `.unwrap()` calls in `src/main.rs` (`cache.entry()`) and `src/renderer.rs`.
- **Modularity & Performance (`src/reader_export.rs`, `src/reader_nav.rs`, `src/renderer_syntax.rs`, `src/renderer_tests.rs`, `src/library_view.rs`, `src/main.rs`)**:
  - Extracted `src/reader_export.rs`, `src/reader_nav.rs`, `src/renderer_syntax.rs`, and `src/renderer_tests.rs` out of `src/main.rs` and `src/renderer.rs`.
  - Cached missing-file checks off the UI thread via `ReaderView::missing_paths` and `refresh_missing_paths()`, replacing UI-thread `Path::exists()` calls in `src/library_view.rs`.

## [0.11.2] - 2026-12-18

### Added
- **Native Window Chrome (`src/main.rs`, `src/library_view.rs`)**:
  - Integrated `gpui_kit::component::TitleBar` and `TitleBar::window_options()` for native window chrome and drag regions in both Library and Reader views (hidden in Zen mode).
- **Library Quick Look, Context Menu & Keyboard Navigation (`src/dialogs.rs`, `src/library_view.rs`, `src/main.rs`)**:
  - Added a `Sheet`-based Quick Look preview (`open_quick_look_sheet`, `Space` / eye button) showing cover art, metadata, progress, reading time, and file path.
  - Added right-click `ContextMenu` (`PopupMenuItem`) actions on Library rows and cards, plus arrow-key / `Enter` / `Space` keyboard navigation.
- **Multi-Book Tabs, Split-Pane Comparison & Reading Profiles (`src/main.rs`, `src/ui_helpers.rs`, `src/actions.rs`, `src/command_palette.rs`)**:
  - Added in-window multi-book `TabBar` with per-tab close buttons (`OpenBookTab`, `close_book_tab`).
  - Added a resizable `h_resizable` Split-Pane comparison view (`ToggleSplitPane`, `Ctrl+Shift+S`, Command Palette `split`).
  - Added one-click **Reading Profiles** (`Novel`, `Academic`, `Night`, `Focus`) in the Appearance & Typography popover.
- **Dev-Only Diagnostics (`src/dev_log.rs`, `src/main.rs`)**:
  - Added `#[cfg(debug_assertions)]` panic hook and session logger writing to `eparna-dev.log` in the app config directory (compiled out in release builds).

### Changed & Improved
- Upgraded `ebook-rs` to `0.22.0` and enabled lazy EPUB hydration (`.lazy(true)`) in `open_book_path` (`src/library.rs`).
- Staged secondary book metadata (`ade_page_map`, `chapter_ticks`, `content_hash`, and `save_library_index`) off the UI thread after switching to the reader view (`src/main.rs`).
- Switched Library cover thumbnails in `cover_art` (`src/ui_helpers.rs`, `src/library.rs`) to native `gpui_kit::img(PathBuf)` instead of base64 `TextView::html`, and virtualized Library Grid View with `v_virtual_list` (`src/library_view.rs`).
- Added missing-file detection and `Locate…` relink affordance to Library List View (`src/library_view.rs`).
- Audited UI against `gpui-kit` Coding and Design Guides: fixed UTF-8 mojibake (`·`, `—`, `…`), replaced index-based grid `ElementId`s with path hashes, switched layout tokens to `rems`/`cx.theme().primary`, added keyboard activation to swatches/dots, added tooltips and Command Palette focus restoration, and set `[profile.dev.package."*"] opt-level = 2` in `Cargo.toml`.

## [0.11.1] - 2026-12-16

### Added
- **Searchable System & Embedded Font Picker (`src/ui_helpers.rs`, `src/main.rs`)**:
  - Replaced the fixed 10-font cycle button in the Typography popover with a searchable `Select` populated from `cx.text_system().all_font_names()` and generic CSS families, refreshing automatically when embedded EPUB fonts are loaded.
- **Dictionary-Based Hyphenation (`src/css_cascade.rs`)**:
  - Integrated `hyphenation` (`0.8.4`, `embed_all`) for Knuth-Liang soft-hyphenation across 20+ languages mapped from `book_lang`.
- **Syntax Highlighting with `syntect` (`src/renderer.rs`)**:
  - Added `syntect` (`5.3.0`) highlighting (`base16-ocean.dark` / `InspiredGitHub`) for `<pre><code>` blocks with fallback to `SyntaxHighlightEngine` for unrecognized languages.
- **Headless GPUI UI Integration Tests (`src/ui_helpers.rs`, `src/command_palette.rs`)**:
  - Enabled `gpui-kit/test-support` in `[dev-dependencies]` and added headless `#[gpui_kit::test]` coverage for theme swatches, highlight dots, `collect_font_families`, `Select`, and empty states.
- **Dev Tooling & Single-Instance Guard (`Cargo.toml`, `src/main.rs`)**:
  - Exposed optional `inspector` and `profiler` pass-through features on `gpui-kit`.
  - Added `single-instance` (`0.3.3`) guard in `run_app()` to prevent duplicate blank instances when no CLI file argument is passed.

### Changed & Improved
- Upgraded `gpui-kit` from `0.13.0` to `1.0.0` (`default-features = false`, `gpui-fast` only) and updated `rust-version` to `1.95`.
- Standardized config and cover cache paths in `src/config.rs` using `directories::BaseDirs`.
- Modularized `src/scrubber.rs`, `src/command_palette.rs`, and `src/tts_controller.rs` out of `src/renderer.rs` and `src/main.rs`.

## [0.11.0] - 2026-12-12

### Added
- **Renderer CSS & Virtualization (`src/css_cascade.rs`, `src/renderer.rs`)**:
  - Added `@media` rule unwrapping for non-print media (`screen` / `all`) while skipping `@media print` and other at-rules.
  - Added `::before` and `::after` `content` pseudo-element rendering (`PseudoKind`, `matching_pseudo_content`, `decode_css_content` with CSS Unicode hex escape decoding) inside `DomWalker::collect_inline_into_flow`.
  - Added `VirtualHeightsCache` on `PreparedDom::render_virtualized` to cache per-`column_px` measured node heights across `> 80`-block chapters.
- **Modularized UI & Dialogs (`src/library_view.rs`, `src/sidebar.rs`, `src/dialogs.rs`)**:
  - Extracted `ReaderView::render_library` into `src/library_view.rs`, `ReaderView::render_sidebar` into `src/sidebar.rs`, and modal/dialog builders into `src/dialogs.rs`.

### Changed & Improved
- Upgraded `ebook-rs` to `0.21.2` and refreshed 27 dependencies in `Cargo.lock`.
- Audited and aligned `ebook-rs 0.21.2` API usage, embedded font loading, `gpui-kit` UI patterns, and custom HTML renderer behavior; removed unused `src/stardict.rs`.

## [0.10.0] - 2026-12-05

### Added
- **Foliate-Level Custom GPUI Renderer (`src/css_cascade.rs`, `src/renderer.rs`, `src/main.rs`, `src/models.rs`)**:
  - **True Paginated Spread Engine & Widow/Orphan Control**: `PreparedDom::paginate` and `render_page` slice chapters into exact viewport-height pages (1-up and 2-up spreads), splitting `EbookTextBlock` cleanly with `>= 2`-line widow/orphan protection and heading keep-with-next; added a `Reading mode` (`Scroll` / `Paginated`) toggle in the Typography popover.
  - **Book-Grade Typography**: Added `Justify` alignment option, language-aware soft hyphenation (`insert_soft_hyphens`), embedded publisher `.ttf`/`.otf` font loading via `cx.text_system().add_fonts(...)`, optical `<sup>`/`<sub>`, `<ruby>`/`<rt>` furigana, `font-variant: small-caps`, and Drop Caps (`dropcap` / `drop-cap` / `first-letter` / `lettrine`).
  - **Stronger CSS Cascade & Floats**: Added `CssRuleSet` (`<style>` extraction with descendant, `>`, `+`, `:first-child`, and specificity ordering) and `float: left/right` figure/image pairing.
  - **Anchored Overlays, Exact Range Highlights & Styles**: Added exact `(block_index, char_range)` annotation matching, `"highlight"` (fill) / `"underline"` / `"squiggly"` (`UnderlineStyle { wavy: true }`) styles, cursor-anchored floating selection toolbar (`Fill` / `Line` / `Wave`), and inline anchored footnote popover.
  - **Rich Content (Inline SVG, MathML, FXL & Live TTS Sync)**: Direct `<svg>` rendering (`ImageFormat::Svg`), MathML layout (`<mfrac>`, `<msup>`, `<msub>`, `<msubsup>`, `<msqrt>`, `<mi>`, `<mn>`, `<mo>`), fixed-layout (FXL) viewport aspect-ratio scaling, and live TTS snippet highlighting.
  - **Frame-Time & Memory Polish**: Viewport virtualization (`PreparedDom::render_virtualized`) for `> 80`-block chapters and background pre-warming of `section + 1` (DOM + data-URI images).
- **`ebook-rs 0.21.0` Reader Features (`src/main.rs`, `src/export.rs`, `src/models.rs`)**:
  - Added X-Ray modal (`XRayIndex`), ADE page-map display (`AdePageEntry`), `BookPool` caching, CRDT `SyncState` merge, `DictionaryRegistry`, `Cfi::from_spine_range`, and Bionic Reading toggle.

### Changed & Improved
- Upgraded `ebook-rs` to `0.21.0`, `gpui-kit` to `0.12.0`, `gpui-fast` to `0.1.20`, `rfd` to `0.18.0`, updated `rust-version` to `1.92`, and refreshed the dependency lockfile.

## [0.9.3] - 2026-11-27

### Added
- **Floating Selection Action Bar & Command Palette (`Ctrl+K`)**:
  - Selecting text now displays a floating bottom-center action bar with 5 highlight color dots, **Copy**, **Define** (Dictionary lookup), and **Speak** (TTS).
  - Added a searchable **Command Palette** (`Ctrl+K`) for jumping to Landmarks, Chapters, Themes, and Reader Actions.
- **Paged Stepping, Exact Scroll Persistence, Drag-and-Drop & Missing-File Recovery**:
  - Added `page_down` / `page_up` viewport stepping (`Space` / `PageDown` / `Shift+Space` / `PageUp`) before advancing sections.
  - Persisted exact mid-chapter `scroll_fraction`, `sidebar_open`, and `sidebar_width` across restarts and scrubber seeks.
  - Added drag-and-drop file/OEB-folder opening onto both the Library and Reader views.
  - Library tiles now detect missing files on disk and provide a **Locate…** button (`relink_recent_book`) that updates the path while preserving annotations and bookmarks.
- **EPUB 3 Landmarks, Syntax Highlighting & Semantic HTML**:
  - Surfaced `book.landmarks()` in the Contents sidebar (`LandmarkItem`).
  - Added `SyntaxHighlightEngine::parse_code` highlighting for `<pre><code>` blocks and semantic styling for `<figure>`, `<figcaption>`, `<dl>`, `<dt>`, `<dd>`, `<details>`, and `<summary>`.
- **W3C Web Annotations, WebPub Manifest & Readium Search JSON**:
  - Added W3C Web Annotation JSON-LD export with `SpecificResource` `source` IRI (`AnnotationManager::to_w3c_json_with_source`), Readium WebPub Manifest (`.webpub.json`) export, and Readium Search JSON (`Book::to_readium_search_json`) export from the Search sidebar.

### Changed & Improved
- **Upgraded `ebook-rs` to `v0.20.0`** (from `v0.19.3`):
  - Removed deprecated `zstd` C dependency; wired `Book::from_mmap` for files `> 16 MiB`, `Book::book_progress`, `Book::position_from_progression`, `Book::book_reading_time_minutes`, `Book::get_tts_tokens`, and `Book::supported_output_formats`.
- **Async Background I/O & Zero Per-Frame Overhead**:
  - Moved book opening, cover backfilling, multi-format exports, and EPUB 3 optimization onto `cx.background_executor()` with a non-blocking status pill.
  - Cached footnotes (`cached_footnotes`), `chapter_ticks`, and two-page spread DOM (`cached_dom2`) outside `render()`, and skipped unused fallback HTML generation when `EbookDomTree` succeeds.

### Fixed
- **Custom GPUI Renderer Text Selection**:
  - Gave each `EbookTextBlock` its own retained `TextSelectionHandle` + `refresh_window_on_change` via `window.with_element_state` so cross-paragraph drag selection, double/triple-click, and `Ctrl+C` copy work reliably.
  - Scoped element IDs by `section_idx`, added `IBeam` / `PointingHand` cursors, moved link-click tracking into retained element state, aligned multi-line selection quads to `layout.bounds()`, and made `find_ci_ranges` Unicode case-folding safe.

## [0.9.2] - 2026-11-24

### Added
- **OS Built-In Text-to-Speech (TTS)** (`tts` crate `0.26`):
  - Added **Speak / Stop TTS** button in the reader header (`V` shortcut) and **TTS speed** (`0.5x`–`2.5x`) in the Typography popover; speaks selected text or the current section and stops automatically on navigation.
- **Interactive Reading Progress Scrubber (`ProgressScrubber`)**:
  - Added click-and-drag seeking across the book, chapter boundary tick marks, hover/drag preview tooltip (`Sec X/Y · Z.Z%`), and live intra-chapter scroll tracking (`ScrollHandle` + `Scrollbar`) with remaining words and reading time in the chapter.
- **About eParna Dialog**:
  - Made the Library header logo and title clickable to open the **About eParna** dialog, sharing `render_modal_overlay` across Library and Reader views.

### Fixed
- **Typography, Alignment & Custom Theme**:
  - Mapped generic CSS font families (`sans-serif`, `serif`, `monospace`, `system-ui`) to native platform fonts (`resolve_font_family`) and prevented publisher CSS from overriding the reader's chosen typeface.
  - Replaced the non-functional Justify toggle with `Default` / `Left` / `Center` / `Right` alignment and applied reader line-height consistently.
  - Added luminance-based dark-mode detection (`is_palette_dark`) so dark `"Custom"` themes properly adapt `gpui-kit` chrome and publisher CSS.
- **Keyboard Navigation & Modals**:
  - Added `FocusHandle` tracking (`track_focus`) and lowercase GPUI key names (`left`, `right`, `pageup`, `pagedown`, `backspace`, `space`, `home`, `end`, `f1`, `f11`) so keyboard navigation and shortcuts work reliably.
  - Rendered **Book Info**, **Keyboard Shortcuts**, Validation, and Citations modals with monospace `SelectableText` to preserve column alignment, and decoded `data:` URI images natively in lightbox modals.
- **Library Cover Caching**:
  - Raised the cover cache size cap from 256 KiB to **3 MiB**, added `.svg` cover MIME support, and added automatic one-time backfill for existing library entries missing covers.

## [0.9.1] - 2026-11-24

### Added
- **Custom Full-Fidelity GPUI eBook Renderer (`src/renderer.rs`, `src/main.rs`)**:
  - Replaced `TextView::html` in the main reading pane with a custom `EbookDomTree` → GPUI `div()` renderer that preserves CSS box borders (`border-top`, `border-bottom`, `border-left`, `border-right`), padding, margins, background colors, text alignment, text transforms, text indentation, lists (`ul`/`ol`/`li`), tables (`table`/`tr`/`th`/`td`), blockquotes, code blocks, and inline formatting (`b`/`i`/`u`/`s`/`sup`/`sub`/`code`/`mark`).
  - Implemented `EbookTextBlock` with shared `TextSelectionHandle` registration for cross-paragraph drag selection, `Ctrl+C`, highlights, notes, and dictionary lookup, plus `TextLayout::index_for_position` hit-testing for clickable footnotes and internal chapter links.
  - Added cached `data:` URI image decoding with click-to-lightbox support.
- **Microsoft Reader `.lit` Export (`ebook-rs` `v0.19.1`)**:
  - Added `Microsoft Reader (.lit)` to the Export / Convert modal (`Legacy & AI`) and save-dialog filters, with export and round-trip parsing tests in `src/export.rs`.

### Changed & Improved
- **Upgraded `ebook-rs` to `v0.19.3`** (from `v0.19.0`):
  - Configured `AssetDeliveryStrategy::InlinedStyle` on opened books (`src/main.rs`) so `ebook-rs` merges book stylesheets and runs `inline_stylesheet_rules` onto HTML elements before rendering.
  - Gains upstream `.lit` codec support (`0.19.1`) and MOBI/KF8/EPUB 3/FB2 parsing & export fixes.
- **Dependency Graph Update**: Ran `cargo update` locking 12 crates to their highest Rust 1.90 compatible versions (`ebook-rs 0.19.3`, `zip 9.8.2`, `gpui-fast-macros 0.1.19`, `hyper 1.13.0`, `hashbrown 0.17.2`, `ahash 0.8.13`, `anyhow 1.0.105`, etc.).

## [0.9.0] - 2026-11-21

### Added
- **Expanded Input Format Support (`ebook-rs` `v0.19.0`)**: Added file-picker, folder-scan, and Windows "Open with" support for HTML/XHTML, HTMLZ, TXTZ, OEB/OPF packages (including OEB directories), ZIP ebook bundles, PalmDB/PalmDOC/zTXT (`.pdb`), PMLZ, Rocket eBook (`.rb`), Psion TCR (`.tcr`), PowerPoint (`.pptx`), Typst (`.typ`/`.typst`), AsciiDoc (`.adoc`/`.asciidoc`), Org-mode (`.org`), reStructuredText (`.rst`), and LaTeX (`.tex`/`.latex`).
- **Unified Multi-Format Export / Convert (`Export / Convert…`)**: Replaced separate EPUB/KFX/TXT buttons with a categorized **Export / Convert Book** modal and unified save flow supporting all 21+ `ebook-rs` 0.19.0 output formats (EPUB 3, Kobo KEPUB, KFX, MOBI, AZW3, PDF, Markdown, TXT, HTML5, DOCX, ODT, RTF, FB2, PPTX, LaTeX, Typst, AsciiDoc, Org-mode, reStructuredText, HTMLZ, TXTZ, OEB, ZIP, PDB, PMLZ, RB, TCR) plus AI/RAG Chunks JSON (`.json`).
- **Lossless EPUB 3 Optimizer (`Optimize EPUB…`)**: Added one-click EPUB 3 optimization via `EpubOptimizer` that deduplicates assets, minifies HTML, purges unused CSS rules, and reports bytes saved.
- **Richer Book Info Modal**: Added Readium location counts, section reading analytics (word count, estimated reading time, difficulty score, top keywords), EPUB accessibility metadata, and content fingerprint hash.
- **Reader & Library UI Redesign**:
  - Made the reader sidebar collapsible (`Ctrl+\` or header `Sidebar` toggle, closed by default on book open; `t`/`s`/`a`/`d` auto-open the sidebar to the chosen tab).
  - Decluttered the reader header (showing book + current chapter title) and converted `Aa` (Typography) and `⋯` (Actions) into top-right floating popovers with click-outside dismissal so toggling them no longer shifts reading text.
  - Added 1-click visual theme swatches in the Typography popover and circular highlight color dots in the header and Annotations sidebar.
  - Added left/right margin section navigation arrows and an interactive bottom reading bar with clickable section/percentage jump.
  - Added click-outside backdrop dismissal to Export, Book Info/Citations/Validation/Lightbox, and Passphrase modals.
  - Made library grid cards, Continue Reading tiles, and list rows click-anywhere to open/resume with subtle hover borders and restrained secondary actions.

### Changed & Improved
- **Upgraded `ebook-rs` to `v0.19.0`** (from `v0.18.5`):
  - Gains upstream pure-Rust multi-format input/output codecs, `Book::export_format_bytes`, `Book::supported_output_formats`, KFX bidi/font-family/embedded-font/cover fidelity fixes (`0.18.6`–`0.18.7`), and OEB directory loading.
  - Added `detect_format_label` (`src/library.rs`) to label OEB directories as `oeb` and `.kepub.epub` files as `kepub`.
- **Dependency Graph Update**: Ran `cargo update` locking 36 crates to their highest Rust 1.90 compatible releases (including `gpui-fast 0.1.17`, `zip 9.8.1`, `zbus 6.5.0`, `regex 1.13.2`).

## [0.8.2] - 2026-11-16

### Added
- **Windows Executable Icon Embedding**: Added `build.rs` and `assets/eparna.rc` (using `embed-resource`) to embed `assets/icon.ico` directly into `eparna.exe` for Explorer, Task Manager, Start Menu, and "Open with" dialogs.
- **Windows Start Menu & "Open with" Registration**: Updated `wix/main.wxs` to create a Start Menu shortcut (`eParna`), set `ARPURLINFOABOUT`/`ARPCOMMENTS` metadata, and register `App Paths`, `Applications\eparna.exe`, `Capabilities` (`RegisteredApplications`), and `OpenWithProgids` for all supported formats (`.epub`, `.mobi`, `.azw3`, `.fb2`, `.pdf`, `.txt`, `.md`, `.docx`, `.odt`, `.rtf`, `.cbz`, `.lit`, `.kfx`, `.kepub`).

### Fixed
- **Hierarchical TOC Sub-Items Parsing & Display**: Replaced section-index deduplication in TOC loading with `TocItem` and `build_toc_items` (`src/models.rs`), preserving nested sub-items that target `#fragment` anchors within the same chapter; updated `href_to_index` to resolve `full_path` and reject empty paths; indented sub-items by depth in the Contents sidebar (`src/main.rs`) and highlighted only the active TOC entry.

## [0.8.1] - 2026-11-16

### Added
- **Expanded Unit Test Suite**: Added unit tests covering atomic state persistence, legacy `ePustak` migration, corrupt-state backup (`src/config.rs`), `Annotation`/`PersistedState` deserialization (`src/models.rs`), URL encoding and JSON dictionary parsing (`src/network.rs`), folder-scan deduplication and library helpers (`src/library.rs`), and Markdown annotation export (`src/export.rs`).
- **Refreshed Application Logo**: Replaced the app icon suite (`assets/icon.ico`, `assets/icons/icon.ico`, `wix/Product.ico`, and `assets/icons/*.png` from `16x16` to `512x512`) with a modernized layered-vector squircle design depicting an open book whose spine flows into a luminous teal leaf with a gold vein.
- **In-App & README Branding**: Embedded the new icon in the Library view header (`src/main.rs`) and at the top of `README.md`.

### Changed & Improved
- **Theme-Synced Palette & Visual Hierarchy**: Extended `src/ui_helpers.rs` with `ThemePalette` (`bg`, `fg`, `surface`, `border`, `muted`) across all 8 reading themes and synced `gpui_kit::component::theme::ThemeMode` (`Light` / `Dark`) so toolbars, sidebars, cards, and inputs stay visually cohesive.
- **Redesigned Reader Chrome & Bottom Status Bar**: Grouped the reader header into Left (`Library`, `Open`, `⤺ Back`), Center (book title), and Right (navigation, bookmark, highlight, `Find`, `Zen`, `Aa`, `⋯`, `?`) with tooltips, and moved the reading progress bar and statistics to a quiet bottom status bar.
- **Library Screen Polish**: Replaced `"● ..."` text prefixes with active/inactive shelf button variants, removed the duplicate `Favorites` header toggle, added a scrollable library body with an empty-state action card, and replaced missing-cover emoji placeholders with typographic cover cards showing title and format.
- **True Modal Overlays & Scrollable, Resizable Sidebar**: Rendered info/citation/validation/lightbox and passphrase modals as centered dimmed-backdrop overlays with `Escape`-first dismissal; added scrollable sidebar tabs, `−`/`+` sidebar width controls (`180–440px`), full untruncated TOC chapter lists, and outline-highlighted active items.
- **Zen Mode Polish**: Replaced the persistent Zen header bar with a floating top-right `Exit Zen (Esc)` button and a subtle bottom-right progress percentage indicator.
- **Non-Blocking Networking & Folder Scanning**: Moved all `ureq` HTTP calls (dictionary lookup, Wikipedia summary, translation, OPDS feed fetch, and OPDS book download) and recursive `scan_folder` library indexing off the UI thread onto GPUI's `background_executor`; wired OPDS book downloads to open the downloaded book automatically.
- **Per-Frame Render Caching**: Cached section word count, Readium CFI progress percentage, and column-constrained HTML in `ReaderView` so `render()` no longer re-parses sections or re-scans HTML on every frame.
- **Modularized Architecture**: Extracted `src/network.rs`, `src/library.rs`, `src/export.rs`, and `src/ui_helpers.rs` from `src/main.rs` for cleaner separation of concerns.
- **Atomic State Persistence & Safe Recovery**: Updated `save_state_to` (`src/config.rs`) to write via a temporary file and atomic rename, and updated `load_state_from` to back up unparseable `state.json` files to `state.json.corrupt` instead of silently discarding them.
- **Dictionary & Scan Fixes**: Switched dictionary API queries (`src/network.rs`) to URL-encoded lookups with `serde_json` parsing (preserving part-of-speech labels and escaped quotes), and added content-hash deduplication to `scan_folder` (`src/library.rs`).
- **Upgraded `gpui-kit` to `v0.10.0`** (with the `gpui-fast` backend feature).
- **Upgraded `ebook-rs` to `v0.18.5`** (from `v0.18.0`):
  - Switched `open_file_inner`, `save_as_epub`, and `save_as_kfx` to structured `ebook_rs::EbookError` handling, matching `EbookError::DrmProtected` directly for LCP passphrase prompts and surfacing open-failure notifications.
  - Updated `book.media_overlays` field access to `book.media_overlays()` for encapsulated `Book` fields.
  - Removed redundant `<title>` stripping in `prepare_section_html` (`src/html_utils.rs`).
  - Gains upstream full-fidelity KFX reading/export (`CONT` v2 / `ENTY` v1), EPUB 3 export conformance fixes, PDF indirect `/Kids` page-tree resolution, and bounded FIFO lazy-hydration caching.

## [0.8.0] - 2026-11-03

### Changed & Architecture
- **Migrated to `gpui-fast` + `gpui-kit 0.9.0` Architecture**:
  - Upgraded `gpui-kit` to `0.9.0` with the `gpui-fast` backend feature enabled.
  - Leverages GPUI Fast's high-performance layout, rendering, and memory optimizations for silky smooth reading and UI interaction.
  - Retains full cross-platform compatibility across Windows, macOS, and Linux.
- **Dependency Graph Update & Security Hardening**:
  - Ran full `cargo update` bringing locked dependencies to their highest Rust 1.90 compatible releases.
  - Upgraded `ureq` to `3.5.1`, `zip` to `9.2.2`, `zstd` to `0.13.4`, and `zstd-safe` to `7.4.0`.
  - Cleaned up obsolete `zstd` security advisories (RUSTSEC-2026-0391, RUSTSEC-2026-0398, RUSTSEC-2026-0403) from `deny.toml`.
- **Dynamic Application Versioning**:
  - Replaced hardcoded User-Agent version strings with dynamic compile-time `env!("CARGO_PKG_VERSION")`.

## [0.7.5] - 2026-10-30

### Added
- **New Application Icon & Windows ICO**: Multi-resolution `.ico` icon (`assets/icon.ico`, `assets/icons/icon.ico`, `wix/Product.ico`) and updated PNG suite depicting an open codex with an elegant quill feather nestled between its pages.
- **Distraction-Free / Zen Reading Mode**: Toggle with `Z`, toolbar header, or Actions panel to strip away all chrome and panels for a pure, serene reading surface.
- **Navigation History & Jump Back**: Stack-based location history with `Alt+←` or `Backspace` shortcut and toolbar button to immediately jump back after following footnotes, hyperlinks, or TOC jumps.
- **Persistent Bookmarks Sidebar**: Bookmarks now persist across sessions in `PersistedState`; enhanced sidebar lists chapter names, section links, deletion controls, and an active section bookmark status indicator.
- **OLED Black Theme**: Added pure pitch #000000 dark theme with soft high-contrast typography, saving battery and eliminating glare on OLED displays.
- **Configurable Reading Speed (WPM)**: Added in-app stepper (80–800 WPM) in the typography panel to fine-tune time-remaining estimations per chapter and whole book.
- **Plain Text (.txt) Book Exporter**: Added full-book plain text export in the Actions panel.
- **Go-to Percentage Navigation**: Go-to input now supports direct percentage jumps (e.g. `25%`, `50%`) as well as section numbers.
- **Amazon KFX (.kfx) Export**: Added native KFX export via `Book::export_kfx_bytes()` in the Actions panel, enabling export from any supported ebook format to clean Kindle Format 10 containers.
- **Academic Citation Exporter**: Added interactive Citations modal exporting BibTeX, APA (7th ed.), MLA (9th ed.), and Chicago (17th ed.) citations via `ebook-rs`.
- **Page Geometry & Viewport Dimensions**: Book Info now inspects and displays exact page dimensions (width × height pt) for PDF documents and Fixed-Layout EPUB sections.
- **Automatic Language Detection**: Book Info now displays trigram-based auto-detected language in addition to metadata language tags.
- **Structured Markdown & Table Styling**: Theme CSS resets now properly style tables, code blocks, and blockquotes across Dark, Sepia, Nord, Solarized, and E-Ink themes.

### Changed & Improved
- **Upgraded `ebook-rs` to `v0.18.0`**:
  - Pure in-memory PDF parsing via `unpdf 0.51` with zero disk spooling (no temporary file creation or deletion).
  - Rich PDF metadata extraction (real document title, author, subject, keywords).
  - Two-column reading-order reflow and structured Markdown extraction for PDF pages.
- **Dependency Graph Hardening & Pruning**:
  - Completely removed the `office_oxide = "=0.1.11"` transitive pin, pruning over 800 lines of heavy dependencies including `office_oxide`, `pdf_oxide`, `ttf-parser`, and vulnerable `zip 8.6.0`.
  - Updated `rustls-webpki` to `0.103.16` and `webpki-roots` to `1.0.11`.
  - Cleaned up obsolete advisories in `deny.toml`.

## [0.7.0] - 2026-10-27

### Added
- Manga & Comic RTL reading flow: auto-detects `PageProgressionDirection::Rtl`,
  inverts navigation keys and buttons, and provides status and toggle action.
- In-text visual highlights: persistent `<mark>` style highlight overlay
  rendered directly in the chapter text without breaking layout or tags.
- In-page search highlight and find bar (`Ctrl+F`) with query match highlighting
  and clear action.
- Dark mode & Sepia CSS reset immunity: overrides hardcoded dark publisher inline
  text styling for readability in dark and sepia modes.
- Library view toggle: switch between visual cover grid and detailed tabular list
  view with thumbnail, reading progress, and quick actions.
- Expanded typeface collection: added `OpenDyslexic`, `Bookerly`, `Georgia`, and
  `Courier New`.
- Media overlay inspection: inspect SMIL audio read-along tracks in book metadata.
- Modular architecture: refactored monolithic codebase into `models`, `config`,
  `stardict`, `html_utils`, and `main`.

## [0.6.0] - 2026-10-19

### Added
- Keyboard shortcuts: `b` toggles a bookmark, `t`/`s`/`a` switch the sidebar
  to Contents/Search/Annotations (in addition to the existing arrows, Home/End,
  F11, +/-, Ctrl+O/F/B/C/L).
- Custom theme: a "Custom" theme option with user-chosen background and
  foreground hex colours (editable in the Typography panel).
- Custom theme: a "Custom" theme option with user-chosen background and
  foreground hex colours (editable in the Typography panel).
- Reading statistics: the status line now shows the current section's word
  count and the session reading time (minutes).
- Nested TOC display: child entries are indented in the TOC selector so the
  hierarchy survives the flat dropdown.
- Print page numbers: when the book has a page list, the current print page
  ("p. N") is shown in the status line.
- Image lightbox: clicking an image in the reading view opens a modal
  showing the full-size image (images are wrapped in `img:` links in
  `prepare_section_html` since GPUI has no dedicated image-click handler).
- Footnote pop-ups: clicking a footnote reference in the reading view opens
  a modal showing the note (via GPUI's `on_link_click` on the HTML
  `TextView`). Cross-document footnote links navigate to the target section.
- Dictionary: a "Lookup selection" button looks up the current text selection
  (useful for double-clicked words) in addition to the typed input.
- Offline StarDict dictionary support: a pure-Rust, MIT-licensed reader for
  the StarDict format (`.ifo`/`.idx`/`.dict` or `.dict.dz`), loaded via a
  "Load StarDict" button in the Dictionary sidebar. Lookup prefers the
  offline dictionary and falls back to the online dictionary API. (The
  `stardict` crate is GPL-2.0 and incompatible with eparna's MIT licence,
  so the format is parsed directly.)
- LCP/DRM passphrase prompt: opening a protected book now shows a modal
  asking for the passphrase and retries via
  `Book::from_bytes_with_passphrase` (ebook-rs 0.17.3). Previously the error
  was swallowed.

### Changed
- Reading progress is now char-accurate: the progress bar and the persisted
  CFI use the Readium location map (`locations_from_sections` /
  `percentage_from_cfi`) instead of a coarse section-count ratio. Resume uses
  `get_section_and_offset_by_cfi` so the in-section offset is preserved in
  the CFI (scroll-to-offset is deferred until GPUI exposes programmatic
  scroll for HTML views).
- Upgraded `ebook-rs` `0.17.1` → `0.17.3`: SVG-wrapped covers are now
  inlined upstream, `<title>` is stripped from `processed_html`, CSS is
  available as a merged `<style>` block (`AssetDeliveryStrategy::InlinedStyle`
  + `Book::get_merged_stylesheet`), the DOM layer gained a selector engine
  with computed styles (`EbookDomTree::query_selector_all` / `style_of`), LCP
  books can be opened with a passphrase
  (`from_bytes_with_title_and_passphrase`), and CFI offsets are preserved
  (`Book::get_section_and_offset_by_cfi` / `Book::resolve_cfi`). The
  eparna-side SVG/`<title>` workarounds in `prepare_section_html` are now
  redundant but harmless.
- Bumped MSRV from `1.85` → `1.90` (edition 2024; `ebook-rs 0.17.3`
  requires Rust 1.88 and the locked graph, e.g. `ordered-float 5.5.0`,
  requires Rust 1.90). `rust-version` in `Cargo.toml`, the README install
  note, and `cargo-deny` are kept in sync.
- `zip` moved `7.4.0` → `9.0.5` in the direct dependency (ebook-rs 0.17.3),
  deduplicating the `pdf_oxide`/`office_oxide` transitive graph. The
  RUSTSEC-2026-0367/0368/0369 ignores are retained because `office_oxide
  0.1.11` (pinned for `pdf_oxide 0.3.78`) still pulls `zip 8.6.0`.

## [0.5.0] - 2026-10-19

### Added
- Text selection in the reading view (drag to select), with **Copy** / `Ctrl+C`
  to copy the selection and **Highlight** to save it as an annotation.
- Highlights capture the selected passage; notes now quote whatever is
  selected, so a note is readable against the text it refers to.
- Annotations are exported as Markdown (`annotations.md`, replacing the old
  plain-text `annotations.txt`) with block-quoted passages.
- Clicking an annotation in the sidebar jumps back to its section.
- Reading position is now persisted as a Readium CFI
  (`Book::to_readium_locator` / `get_section_by_cfi`), so resume survives a
  re-parse or a re-converted copy instead of drifting to the wrong section.
- KFX and KEPUB added to the file-picker filters; `ebook-rs` already
  auto-detected them (`KfxBook::is_kfx`).

### Changed
- **Toolbar restructured.** The primary bar now carries only the reading
  actions (Open, Library, ‹ ›, Bookmark, Highlight, Copy) together with the
  `n/N (pct%)` readout, an **Aa** typography toggle and a **⋯** actions
  toggle. Everything else moved into two collapsible second bars, so the
  toolbar stopped being a wall of twenty-odd buttons.
- The typography bar uses labelled `− value +` steppers (Size, Line height,
  Margin, Text width) plus Typeface / Theme / Pages cycles and
  **Reset to defaults**. The actions bar holds Book info, Validate book,
  Save as EPUB, Export notes, go-to-section, Fullscreen and New window.
  Long reports (book info, validation) now open in a scrollable modal
  instead of a transient toast.
- **Library redesigned.** The duplicated "Recent books" heading is gone; the
  page is now a cover-forward view with a "Continue reading" row of wide
  tiles for books in progress, followed by an `All books (N)` grid of
  fixed-size tiles showing cover, title, author and format with a progress
  bar and Open/Resume, favourite and remove actions. Library search now
  matches the author as well as the title.
- Sidebar mode buttons are laid out two per row, and the status line reads
  `title · author · n/N sections`.
- Version bumped to 0.5.0.

### Fixed
- Cover pages now render. Many EPUBs set their cover as
  `<svg><image xlink:href="cover.jpeg"/></svg>`, which the HTML renderer cannot
  draw; such `<image>` elements are now rewritten to `<img>` with the resource
  inlined as a `data:` URI.
- The document head no longer leaks into the page: a book whose XHTML carries
  `<title>Unknown</title>` was showing the word "Unknown" as the first line of
  every section, because the renderer treats every element's text as body copy.
  `<head>` and `<title>` blocks are now stripped before rendering.
- The first-run window no longer opens larger than the screen. GPUI's default
  inherits the display's *device* size while window bounds are logical, which
  on HiDPI displays made the window wider and taller than the screen and put
  the right-hand end of the toolbar permanently off-screen.
- Wide book content can no longer blow the layout out: the content and
  sidebar panes are given an explicit zero minimum width, so a long line of
  text no longer forces the whole window wider than its bounds.
- Opening a book from the library no longer overwrites the CFI the reader
  just resolved, so **Resume** returns to the saved passage.
- Images that carry no explicit size are constrained to the text column, so
  full-bleed figures no longer overflow the page.

### Notes
- The claim that gpui-kit had no text-selection support was wrong: `TextView`
  exposes `.selectable(true)` and `gpui::TextSelection::selected_text()`.
- DRM (Readium LCP) is still unsupported and is now documented as a known gap:
  `ebook-rs` returns `EbookError::DrmProtected` when a container contains
  `META-INF/license.lcpl`, so no passphrase path is reachable from outside.
- Code signing remains outstanding; it needs a purchased certificate
  (SSL.com or Azure Artifact Signing) and repository secrets.

## [0.4.0] - 2026-10-18

### Added
- Regex in-book search (`Regex: on/off`) with a configurable result cap.
- Deep table-of-contents search with breadcrumbs ("Find in TOC").
- Richer book info: author, publisher, language, dates, subjects, identifier,
  rights and description.
- Structural validation report ("Validate").
- Cover thumbnails in the library (cached under the app data directory).
- Library deduplication by content hash: reopening the same book from another
  path updates the existing entry instead of adding a duplicate.
- "Save as EPUB" conversion for any supported format.
- Enabled additional `ebook-rs` features: `pdf`, `parallel`, `mmap`, `zstd`
  (PDF parsing, parallel ZIP export, memory-mapped I/O, Zstd state caching).
- Automated cross-platform releases with [cargo-dist](https://axodotdev.github.io/cargo-dist/)
  (`.github/workflows/release.yml`): Windows MSI, macOS PKG (arm64 + x64),
  Linux tarball, `curl|sh` / `irm|iex` installers, and SHA-256 checksums.
- Linux AppImage built by a dedicated job using `cargo-bundle` (cargo-dist has
  no AppImage support).
- CI workflow running `rustfmt`, `clippy -D warnings` and a release build on
  Linux, Windows and macOS.
- Application icon (SVG-free PNG set) used by the installers.

### Changed
- Version bumped to 0.4.0.
- Pinned `office_oxide` to `0.1.11`: `0.1.12` added a required `defined_names`
  field to `DocumentIR`, which broke `pdf_oxide 0.3.78`'s struct literal and
  prevented the `pdf` feature from compiling.

## [0.3.0] - 2026-10-18

### Added
- Footnotes panel listing footnotes for the current section.
- Two-page (side-by-side) reading layout.
- Dictionary lookup (dictionaryapi.dev) and Wikipedia summary lookup.
- OPDS catalog support: fetch a catalog, browse entries, download and open a book.
- Library filtering and sorting (Recent / Title / Path).
- Favourites (star) with a favourites-only library filter.
- Multiple reader windows ("New window").
- Reading percentage alongside the `n/total` section indicator.

### Changed
- Renamed the application from **ePustak** to **eParna** (from Sanskrit *पर्ण*,
  "leaf"). Crate/binary is now `eparna`; settings live in `%APPDATA%\eParna` and
  existing `%APPDATA%\ePustak` state is migrated automatically on first launch.
- App now runs on a worker thread with a large stack so unoptimized (debug)
  builds no longer overflow the default 1 MB stack while rendering.
- Added `ureq` HTTP client dependency for OPDS and lookup features.

## [0.2.0] - 2026-10-18

### Added
- Library view with recent books, reopen and removal.
- Table of contents selector for chapter jumps.
- Bookmarks with a dedicated selector.
- Annotations/notes per section with persistence.
- In-book full-text search with snippets and jump-to-result.
- Themes: Light, Dark, Sepia.
- Typography controls: font size, font family, line height, margins, max content width.
- Reading progress bar and section indicator.
- Fullscreen toggle.
- Persistent application state (recent books, annotations, settings).
- Keyboard shortcuts for navigation and common actions.
- Book info dialog and annotation export.
- Go-to-section input.

## [0.1.0] - 2026-10-18

### Added
- Initial release of the eParna Reader desktop application.
- Multi-format ebook loading via `ebook-rs` (EPUB, MOBI, AZW3, FB2, LIT, CBZ,
  PDF, ODT, DOCX, RTF, TXT, Markdown) with automatic format detection.
- GPU-accelerated UI built with `gpui-kit`, including a scrollable HTML content view.
- Native file picker (via `rfd`) for opening books.
- Command-line argument support to open a book on startup.
- Prev/Next section navigation with a live position indicator (`n/total`).
- Status bar showing book title and section count.
- Release profile tuned with LTO and `opt-level = 3` for fast startup and rendering.

### Known limitations
- Navigation is section-based; in-book search, bookmarks and table-of-contents jumping are not yet implemented.
- Rendering relies on `TextView` HTML support; complex CSS/layout may be simplified.