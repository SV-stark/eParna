use crate::models::{Annotation, PersistedState, RecentBook};
use std::path::Path;

/// Sanitize a book title for use as a default export filename stem.
pub fn sanitize_filename(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = s.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return "ebook".to_string();
    }
    let upper = trimmed.to_ascii_uppercase();
    let is_win_reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_win_reserved {
        format!("{trimmed}_")
    } else {
        trimmed.to_string()
    }
}

/// Export `book` to the format implied by `path`'s extension using `ebook-rs`
/// multi-format codecs, WebPub manifest (`.webpub.json`), or RAG chunks JSON for `.json`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn export_book_bytes(
    book: &ebook_rs::Book,
    path: &Path,
) -> Result<Vec<u8>, ebook_rs::EbookError> {
    export_book_bytes_with_options(book, path, &ebook_rs::ConversionOptions::default())
}

/// Build default [`ebook_rs::ConversionOptions`] for UI book exports.
pub fn default_export_options() -> ebook_rs::ConversionOptions {
    ebook_rs::ConversionOptions::new().with_optimize_epub()
}

/// Build default [`ebook_rs::TransformPipeline`] for UI book exports.
pub fn default_export_pipeline() -> ebook_rs::TransformPipeline {
    let mut pipeline = ebook_rs::TransformPipeline::new();
    pipeline.add(ebook_rs::SanitizeTransform::default());
    pipeline.add(ebook_rs::SmartTypographyTransform);
    pipeline.add(ebook_rs::StripEmptyParagraphsTransform);
    pipeline
}

fn export_book_bytes_inner(
    book: &ebook_rs::Book,
    path: &Path,
    options: &ebook_rs::ConversionOptions,
    pipeline: Option<&ebook_rs::TransformPipeline>,
) -> Result<Vec<u8>, ebook_rs::EbookError> {
    let lower_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if lower_name.ends_with(".kepub.epub") {
        return match pipeline {
            Some(p) => book.export_format_bytes_with_pipeline("kepub", options, p),
            None => book.export_format_bytes_with_options("kepub", options),
        };
    }
    if lower_name.ends_with(".webpub.json") {
        return book
            .to_webpub_json()
            .map(|s| s.into_bytes())
            .map_err(|e| ebook_rs::EbookError::Io(format!("Failed to export WebPub JSON: {e}")));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "json" {
        let chunks = book.to_rag_chunks(&ebook_rs::RagChunkConfig::default());
        return serde_json::to_vec_pretty(&chunks)
            .map_err(|e| ebook_rs::EbookError::Io(format!("Failed to serialize RAG JSON: {e}")));
    }
    match pipeline {
        Some(p) => book.export_format_bytes_with_pipeline(&ext, options, p),
        None => book.export_format_bytes_with_options(&ext, options),
    }
}

/// Export `book` to the format implied by `path`'s extension with custom
/// [`ebook_rs::ConversionOptions`].
#[cfg_attr(not(test), allow(dead_code))]
pub fn export_book_bytes_with_options(
    book: &ebook_rs::Book,
    path: &Path,
    options: &ebook_rs::ConversionOptions,
) -> Result<Vec<u8>, ebook_rs::EbookError> {
    export_book_bytes_inner(book, path, options, None)
}

/// Export `book` to the format implied by `path`'s extension after running a custom
/// [`ebook_rs::TransformPipeline`] and [`ebook_rs::ConversionOptions`].
#[cfg_attr(not(test), allow(dead_code))]
pub fn export_book_bytes_with_pipeline(
    book: &ebook_rs::Book,
    path: &Path,
    options: &ebook_rs::ConversionOptions,
    pipeline: &ebook_rs::TransformPipeline,
) -> Result<Vec<u8>, ebook_rs::EbookError> {
    export_book_bytes_inner(book, path, options, Some(pipeline))
}

/// Extract and format recurring entities, characters, and key terms via offline X-Ray.
#[cfg_attr(not(test), allow(dead_code))]
pub fn format_xray(book: &ebook_rs::Book) -> String {
    let index = book.build_xray(40);
    if index.entities.is_empty() {
        return "No recurring entities detected in this book.".to_string();
    }
    let mut out = format!(
        "Detected {} recurring entities (top {} shown):\n",
        index.total_entities,
        index.entities.len()
    );
    for entity in &index.entities {
        let chapters: Vec<String> = entity
            .chapters
            .iter()
            .take(8)
            .map(|c| (c + 1).to_string())
            .collect();
        let ch_summary = if entity.chapters.len() > 8 {
            format!("{}…", chapters.join(", "))
        } else {
            chapters.join(", ")
        };
        out.push_str(&format!(
            "\n• {} [{}] — {} mention(s) · sec {}\n",
            entity.name, entity.kind, entity.count, ch_summary
        ));
        let excerpt = entity.first_appearance.excerpt.trim();
        if !excerpt.is_empty() {
            out.push_str(&format!("  \"{excerpt}\"\n"));
        }
    }
    out.trim_end().to_string()
}

/// Check whether an export format identifier or compound extension is supported.
pub fn is_supported_output_format(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("kepub.epub")
        || ext.eq_ignore_ascii_case("json")
        || ext.eq_ignore_ascii_case("webpub.json")
        || ebook_rs::Book::supported_output_formats()
            .iter()
            .any(|f| f.eq_ignore_ascii_case(ext))
}

/// Export highlights, notes, and bookmarks as W3C Web Annotation JSON-LD.
pub fn format_annotations_w3c_json(
    book: &ebook_rs::Book,
    annotations: &[Annotation],
    bookmarks: &[usize],
) -> Result<String, String> {
    let mut mgr = ebook_rs::AnnotationManager::new();
    let cfi_for = |section: usize| -> String {
        book.to_readium_locator(section, 0)
            .ok()
            .and_then(|l| l.locations.cfi)
            .unwrap_or_else(|| format!("epubcfi(/6/{}!/4/2/1:0)", (section + 1) * 2))
    };
    for a in annotations {
        let hex = match a.color.as_str() {
            "green" => "#a5d6a7",
            "blue" => "#90caf9",
            "pink" => "#f48fb1",
            "purple" => "#ce93d8",
            _ => "#fff59d",
        };
        let quote_trimmed = a.quote.trim();
        let cfi = if !quote_trimmed.is_empty()
            && let Ok(sec) = book.section(a.section)
            && let Some(byte_pos) = sec.plain_text.find(quote_trimmed)
        {
            let start_char = sec.plain_text[..byte_pos].chars().count();
            let end_char = start_char + quote_trimmed.chars().count();
            ebook_rs::Cfi::from_spine_range(a.section, None, start_char, end_char).to_string()
        } else {
            cfi_for(a.section)
        };
        let selected = (!quote_trimmed.is_empty()).then_some(a.quote.as_str());
        let note = (!a.note.trim().is_empty()).then_some(a.note.as_str());
        mgr.create_highlight(&cfi, hex, selected, note);
    }
    for &sec in bookmarks {
        let cfi = cfi_for(sec);
        mgr.create_bookmark(&cfi, Some(&format!("Section {}", sec + 1)));
    }
    let source_iri = book
        .metadata()
        .identifier
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            let hash = book.fingerprint().content_hash;
            (!hash.is_empty()).then(|| format!("urn:book:{hash}"))
        });
    if let Some(src) = source_iri {
        mgr.to_w3c_json_with_source(&src).map_err(|e| e.to_string())
    } else {
        mgr.to_w3c_json().map_err(|e| e.to_string())
    }
}

/// Build a CRDT [`ebook_rs::SyncState`] snapshot from `state`.
pub fn build_sync_state(state: &PersistedState) -> ebook_rs::SyncState {
    let mut sync = ebook_rs::SyncState::new();
    let mut path_to_id: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    for r in &state.recent {
        let book_id = if !r.content_hash.is_empty() {
            r.content_hash.clone()
        } else {
            r.path.clone()
        };
        path_to_id.insert(r.path.clone(), book_id.clone());
        let updated_at_ms = r.opened.parse::<u64>().unwrap_or(0).saturating_mul(1000);
        let progression = if r.total > 0 {
            ((r.section as f64 + f64::from(r.scroll_fraction.clamp(0.0, 1.0))) / r.total as f64)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        sync.set_position(ebook_rs::ReadingPosition {
            book_id,
            spine_index: r.section,
            char_offset: 0,
            cfi: r.cfi.clone(),
            progression,
            updated_at_ms,
            device_id: "eParna".into(),
        });
    }

    for (path, anns) in &state.annotations {
        let book_id = path_to_id
            .get(path)
            .cloned()
            .unwrap_or_else(|| path.clone());
        for a in anns {
            let updated_at_ms = a.created.parse::<u64>().unwrap_or(0).saturating_mul(1000);
            let content_hash =
                crate::library::simple_hash(&format!("{}\0{}\0{}", a.created, a.quote, a.note));
            sync.upsert_annotation(ebook_rs::SyncedAnnotation {
                id: format!("{book_id}:{}:{content_hash:x}", a.section),
                book_id: book_id.clone(),
                cfi: format!("epubcfi(/6/{}!/4/2/1:0)", (a.section + 1) * 2),
                quote: a.quote.clone(),
                note: (!a.note.trim().is_empty()).then(|| a.note.clone()),
                color: (!a.color.trim().is_empty()).then(|| a.color.clone()),
                deleted: false,
                updated_at_ms,
                device_id: "eParna".into(),
            });
        }
    }

    sync
}

/// Merge a remote [`ebook_rs::SyncState`] into `state` using LWW CRDT rules,
/// returning the number of books whose reading position was updated.
pub fn merge_sync_state(state: &mut PersistedState, remote: &ebook_rs::SyncState) -> usize {
    let mut local = build_sync_state(state);
    local.merge(remote);

    let mut updated = 0usize;
    for r in &mut state.recent {
        let book_id = if !r.content_hash.is_empty() {
            r.content_hash.as_str()
        } else {
            r.path.as_str()
        };
        if let Some(pos) = local.positions.get(book_id) {
            let local_ts = r.opened.parse::<u64>().unwrap_or(0).saturating_mul(1000);
            if pos.updated_at_ms > local_ts || (pos.spine_index != r.section && pos.cfi != r.cfi) {
                if r.total > 0 {
                    r.section = pos.spine_index.min(r.total.saturating_sub(1));
                } else {
                    r.section = pos.spine_index;
                }
                if !pos.cfi.is_empty() {
                    r.cfi = pos.cfi.clone();
                }
                r.opened = (pos.updated_at_ms / 1000).to_string();
                updated += 1;
            }
        }
    }
    updated
}

/// Build a [`ebook_rs::KoreaderProgress`] payload for the book at `path`.
pub fn export_koreader_progress(
    state: &PersistedState,
    path: &str,
    device_name: &str,
) -> Option<ebook_rs::KoreaderProgress> {
    let r = state.recent.iter().find(|r| r.path == path)?;
    let book_id = if !r.content_hash.is_empty() {
        r.content_hash.clone()
    } else {
        r.path.clone()
    };
    let progression = if r.total > 0 {
        ((r.section + 1) as f64 / r.total as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cfi = if !r.cfi.is_empty() {
        r.cfi.clone()
    } else {
        ebook_rs::Cfi::from_spine_index(r.section, None, 0).to_string()
    };
    let pos = ebook_rs::ReadingPosition {
        book_id,
        spine_index: r.section,
        char_offset: 0,
        cfi,
        progression,
        updated_at_ms: r.opened.parse::<u64>().unwrap_or(0).saturating_mul(1000),
        device_id: device_name.to_string(),
    };
    Some(ebook_rs::KoreaderProgress::from_position(&pos, device_name))
}

/// Import a [`ebook_rs::KoreaderProgress`] payload into `state`, returning `true` if a matching book was updated.
pub fn import_koreader_progress(
    state: &mut PersistedState,
    kr: &ebook_rs::KoreaderProgress,
) -> bool {
    let pos = ebook_rs::ReadingPosition::from_koreader(kr);
    let mut remote = ebook_rs::SyncState::new();
    remote.set_position(pos);
    merge_sync_state(state, &remote) > 0
}

/// Convert an [`Annotation`] to an [`ebook_rs::Cfi`] range or point.
pub fn annotation_to_cfi(a: &Annotation) -> ebook_rs::Cfi {
    let (start_char, end_char) = a.char_range.unwrap_or((0, 0));
    if end_char > start_char {
        ebook_rs::Cfi::from_spine_range(a.section, None, start_char, end_char)
    } else {
        ebook_rs::Cfi::from_spine_index(a.section, None, start_char)
    }
}

/// Sort annotations in reading order using [`ebook_rs::Cfi::compare_paths`].
pub fn sort_annotations_by_cfi(annotations: &mut [Annotation]) {
    annotations.sort_by(|a, b| {
        let cfi_a = annotation_to_cfi(a);
        let cfi_b = annotation_to_cfi(b);
        ebook_rs::Cfi::compare_paths(&cfi_a.path, &cfi_b.path)
            .then_with(|| a.created.cmp(&b.created))
    });
}

/// Check whether two annotations overlap in reading position via [`ebook_rs::Cfi::overlaps`].
#[cfg_attr(not(test), allow(dead_code))]
pub fn annotations_overlap(a: &Annotation, b: &Annotation) -> bool {
    annotation_to_cfi(a).overlaps(&annotation_to_cfi(b))
}

/// Run the lossless EPUB 3 optimizer on a clone of `book` and return the
/// optimized EPUB bytes alongside the [`ebook_rs::OptimizationReport`].
pub fn optimize_book_epub3(
    book: &ebook_rs::Book,
) -> Result<(Vec<u8>, ebook_rs::OptimizationReport), ebook_rs::EbookError> {
    let mut cloned = book.clone();
    let report =
        ebook_rs::EpubOptimizer::optimize(&mut cloned, &ebook_rs::EpubOptimizerOptions::default());
    let bytes = cloned.export_epub3_bytes()?;
    Ok((bytes, report))
}

pub fn format_annotations_markdown(
    title: &str,
    author: &str,
    annotations: &[Annotation],
) -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("title: \"{}\"\n", title.replace('"', "\\\"")));
    if !author.is_empty() {
        out.push_str(&format!("author: \"{}\"\n", author.replace('"', "\\\"")));
    }
    out.push_str("tags:\n  - reading-notes\n  - eParna\n");
    out.push_str("---\n\n");
    out.push_str(&format!("# Reading Notes: {title}\n\n"));
    if annotations.is_empty() {
        out.push_str("_No annotations yet._\n");
        return out;
    }
    for (i, a) in annotations.iter().enumerate() {
        out.push_str(&format!("### Item #{}\n\n", i + 1));
        let badge = match a.color.as_str() {
            "green" => "Green",
            "blue" => "Blue",
            "pink" => "Pink",
            "purple" => "Purple",
            _ => "Yellow",
        };
        out.push_str(&format!(
            "*Section {} · {} · Color: {} · Date: {}*\n\n",
            a.section + 1,
            if a.is_highlight() {
                "Highlight"
            } else {
                "Note"
            },
            badge,
            a.created
        ));
        if !a.quote.trim().is_empty() {
            for line in a.quote.trim().lines() {
                out.push_str("> ");
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }
        if !a.note.trim().is_empty() {
            out.push_str(&format!("**Note:** {}\n\n", a.note));
        }
    }
    out
}

pub fn format_citations(book: &ebook_rs::Book) -> String {
    let mut out = String::new();
    out.push_str("=== BibTeX ===\n");
    out.push_str(&book.to_bibtex());
    out.push_str("\n\n=== APA (7th ed.) ===\n");
    out.push_str(&book.to_apa());
    out.push_str("\n\n=== MLA (9th ed.) ===\n");
    out.push_str(&book.to_mla());
    out.push_str("\n\n=== Chicago (17th ed.) ===\n");
    out.push_str(&book.to_chicago());
    out
}

pub fn format_validation(book: &ebook_rs::Book) -> String {
    let report = book.validate();
    let mut out = format!(
        "{} · {} error(s), {} warning(s), {} note(s)\n",
        if report.is_valid { "Valid" } else { "Invalid" },
        report.errors_count,
        report.warnings_count,
        report.info_count
    );
    if report.errors.is_empty() {
        out.push_str("\nNo structural problems found.");
        return out;
    }
    for e in report.errors.iter().take(50) {
        out.push_str(&format!(
            "\n[{:?}] {} — {}\n",
            e.severity, e.code, e.message
        ));
    }
    out
}

pub fn format_book_info(
    book: &ebook_rs::Book,
    current_section: usize,
    rtl_mode: bool,
    recent_entry: Option<&RecentBook>,
) -> String {
    let m = book.metadata();
    let mut out = format!("{}\n", m.title);
    if !m.creators.is_empty() {
        out.push_str(&format!("{}\n", m.creators.join(", ")));
    }
    if let Some(p) = m.publisher() {
        out.push_str(&format!("{p}\n"));
    }
    out.push_str(&format!("{} sections\n", book.sections().len()));

    if book.locations().total_locations > 0 {
        out.push_str(&format!(
            "Readium locations: {}\n",
            book.locations().total_locations
        ));
    }
    let ade_count = book.ade_page_count();
    if ade_count > 0 {
        out.push_str(&format!("ADE synthetic pages: {ade_count}\n"));
    }
    let total_mins = book.book_reading_time_minutes(None);
    if total_mins > 0.0 {
        let rounded = total_mins.round() as u32;
        if rounded >= 60 {
            out.push_str(&format!(
                "Estimated reading time: ~{}h {}m\n",
                rounded / 60,
                rounded % 60
            ));
        } else {
            out.push_str(&format!(
                "Estimated reading time: ~{} min\n",
                rounded.max(1)
            ));
        }
    }

    if let Ok(sec) = book.section(current_section) {
        if let (Some(w), Some(h)) = (sec.viewport_width, sec.viewport_height) {
            out.push_str(&format!("Page size: {:.0} × {:.0} pt\n", w, h));
        }
        let analytics = ebook_rs::ReadingAnalytics::analyze_text(&sec.plain_text);
        if analytics.word_count > 0 {
            out.push_str(&format!(
                "Section analytics: {} words · ~{:.1} min · difficulty {:.1}/10\n",
                analytics.word_count, analytics.reading_time_minutes, analytics.difficulty_score
            ));
            if !analytics.top_keywords.is_empty() {
                let kws: Vec<&str> = analytics
                    .top_keywords
                    .iter()
                    .take(5)
                    .map(|(k, _)| k.as_str())
                    .collect();
                out.push_str(&format!("Top keywords: {}\n", kws.join(", ")));
            }
        }
    }

    if let Some(r) = recent_entry {
        let mins = r.reading_time_secs / 60;
        out.push_str(&format!("Time read: {mins} min\n"));
    }

    if !book.media_overlays().is_empty() {
        if let Some(pkg) = book.media_overlay_for_section(current_section) {
            let cue_sheet = pkg.to_karaoke_cue_sheet();
            out.push_str(&format!(
                "Audio read-along (SMIL): {} overlay package(s) available · section duration {:.1}s\n",
                book.media_overlays().len(),
                cue_sheet.total_duration
            ));
        } else {
            out.push_str(&format!(
                "Audio read-along (SMIL): {} overlay package(s) available\n",
                book.media_overlays().len()
            ));
        }
    }

    let a11y = &m.accessibility;
    if a11y.is_accessible
        || !a11y.access_modes.is_empty()
        || !a11y.accessibility_features.is_empty()
    {
        let mut parts = Vec::new();
        if a11y.is_screen_reader_friendly() {
            parts.push("screen-reader friendly".to_string());
        }
        if !a11y.access_modes.is_empty() {
            parts.push(format!("modes: {}", a11y.access_modes.join(", ")));
        }
        if !a11y.accessibility_features.is_empty() {
            parts.push(format!(
                "features: {}",
                a11y.accessibility_features.join(", ")
            ));
        }
        if !parts.is_empty() {
            out.push_str(&format!("Accessibility: {}\n", parts.join(" · ")));
        }
    }

    let fp = book.fingerprint();
    if !fp.content_hash.is_empty() {
        let short_hash: String = fp.content_hash.chars().take(16).collect();
        out.push_str(&format!("Content hash: {short_hash}…\n"));
    }

    out.push_str(&format!(
        "Reading direction: {}\n",
        if rtl_mode {
            "Right-to-Left (RTL)"
        } else {
            "Left-to-Right (LTR)"
        }
    ));

    out.push('\n');
    let detected_lang = book.detect_language();
    for (label, value) in [
        ("Language", Some(m.language().to_string())),
        ("Detected Language", detected_lang),
        ("Published", m.pub_date.clone()),
        ("Identifier", m.identifier.clone()),
        ("Rights", m.rights.clone()),
        (
            "Subjects",
            (!m.subjects.is_empty()).then(|| m.subjects.join(", ")),
        ),
    ] {
        if let Some(v) = value.filter(|v| !v.trim().is_empty()) {
            out.push_str(&format!("{label}: {v}\n"));
        }
    }
    if let Some(d) = &m.description {
        let d = d.trim();
        if !d.is_empty() {
            out.push_str("\n\n");
            out.push_str(d);
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_annotations_markdown_empty() {
        let md = format_annotations_markdown("My \"Book\"", "Author", &[]);
        assert!(md.contains("title: \"My \\\"Book\\\"\""));
        assert!(md.contains("author: \"Author\""));
        assert!(md.contains("_No annotations yet._"));
    }

    #[test]
    fn test_format_annotations_markdown_with_items() {
        let items = vec![Annotation {
            section: 2,
            note: "Key insight".into(),
            quote: "Line 1\nLine 2".into(),
            kind: "highlight".into(),
            created: "1700000000".into(),
            color: "green".into(),
            style: String::new(),
            block_index: None,
            char_range: None,
        }];
        let md = format_annotations_markdown("Test", "", &items);
        assert!(md.contains("*Section 3 · Highlight · Color: Green · Date: 1700000000*"));
        assert!(md.contains("> Line 1\n> Line 2"));
        assert!(md.contains("**Note:** Key insight"));
    }

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(sanitize_filename("Hello: World/1?"), "Hello_ World_1_");
        assert_eq!(sanitize_filename("   "), "ebook");
        assert_eq!(sanitize_filename("CON"), "CON_");
        assert_eq!(sanitize_filename("nul"), "nul_");
    }

    #[test]
    fn test_export_book_bytes_multi_format_and_rag_json() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");

        for ext in [
            "epub",
            "kepub",
            "kepub.epub",
            "kfx",
            "mobi",
            "azw3",
            "pdb",
            "lit",
            "pdf",
            "fb2",
            "html",
            "htmlz",
            "txt",
            "txtz",
            "md",
            "oeb",
            "zip",
            "tcr",
            "docx",
            "odt",
            "rtf",
            "pmlz",
            "rb",
            "typ",
            "typst",
            "adoc",
            "org",
            "rst",
            "tex",
            "pptx",
            "json",
        ] {
            let path = Path::new("out").with_file_name(format!("book.{ext}"));
            let bytes = export_book_bytes(&book, &path)
                .unwrap_or_else(|e| panic!("export .{ext} failed: {e}"));
            assert!(!bytes.is_empty(), "exported .{ext} should not be empty");
        }

        // Verify round-trip parsing for 0.19.x input codecs (including 0.19.1 .lit)
        for ext in [
            "html", "htmlz", "txtz", "oeb", "pdb", "lit", "pmlz", "rb", "tcr", "pptx",
        ] {
            let path = Path::new("out").with_file_name(format!("book.{ext}"));
            let bytes = export_book_bytes(&book, &path).expect("export for round-trip");
            let reparsed = ebook_rs::Book::from_bytes(&bytes)
                .unwrap_or_else(|e| panic!("round-trip parse .{ext} failed: {e}"));
            assert!(
                !reparsed.sections().is_empty(),
                "round-trip .{ext} should contain at least one section"
            );
        }

        let bad = export_book_bytes(&book, Path::new("book.unknownfmt"));
        assert!(bad.is_err());
    }

    #[test]
    fn test_optimize_book_epub3_and_book_info() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let mut book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");
        book.generate_locations(1000);

        let (opt_bytes, report) = optimize_book_epub3(&book).expect("optimize epub3");
        assert!(!opt_bytes.is_empty());
        assert!(report.original_size_bytes > 0);

        let info = format_book_info(&book, 0, false, None);
        assert!(info.contains("Readium locations:"));
        assert!(info.contains("Estimated reading time:"));
        assert!(info.contains("Section analytics:"));
        assert!(info.contains("Content hash:"));
    }

    #[test]
    fn test_w3c_annotations_webpub_and_supported_formats() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");

        for fmt in ebook_rs::Book::supported_output_formats() {
            assert!(
                is_supported_output_format(fmt),
                "expected supported_output_formats entry '{fmt}' to be recognized"
            );
        }
        assert!(is_supported_output_format("webpub.json"));
        assert!(!is_supported_output_format("unknownfmt"));

        let webpub =
            export_book_bytes(&book, Path::new("book.webpub.json")).expect("export .webpub.json");
        let webpub_str = std::str::from_utf8(&webpub).expect("utf-8 webpub");
        assert!(webpub_str.contains("readingOrder") || webpub_str.contains("metadata"));

        let items = vec![Annotation {
            section: 0,
            note: "Important".into(),
            quote: "Sample quote".into(),
            kind: "highlight".into(),
            created: "1700000000".into(),
            color: "blue".into(),
            style: String::new(),
            block_index: None,
            char_range: None,
        }];
        let json = format_annotations_w3c_json(&book, &items, &[0]).expect("w3c json");
        assert!(json.contains("http://www.w3.org/ns/anno.jsonld"));
        assert!(json.contains("SpecificResource"));
        assert!(json.contains("\"source\""));
        assert!(json.contains("TextQuoteSelector"));
        assert!(json.contains("Sample quote"));
        assert!(json.contains("highlighting"));
        assert!(json.contains("bookmarking"));
    }

    #[test]
    fn test_export_book_bytes_with_options() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");
        let opts = ebook_rs::ConversionOptions::new()
            .with_title("Custom Export Title")
            .with_author("Custom Export Author")
            .with_pdf_page_size(595.0, 842.0)
            .with_optimize_epub();

        let pdf_bytes = export_book_bytes_with_options(&book, Path::new("out.pdf"), &opts)
            .expect("export pdf with options");
        assert!(!pdf_bytes.is_empty());

        let epub_bytes = export_book_bytes_with_options(&book, Path::new("out.epub"), &opts)
            .expect("export epub with options");
        assert!(!epub_bytes.is_empty());
        let reparsed = ebook_rs::Book::from_bytes(&epub_bytes).expect("reparse exported epub");
        assert_eq!(reparsed.metadata().title, "Custom Export Title");
    }

    #[test]
    fn test_ebook_rs_021_xray_ade_bionic_and_pipeline() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");

        let xray = format_xray(&book);
        assert!(!xray.is_empty());

        assert!(book.ade_page_count() > 0);
        let info = format_book_info(&book, 0, false, None);
        assert!(info.contains("ADE synthetic pages:"));

        let clean = ebook_rs::sanitize_xhtml(
            "<p>Hello <script>alert(1)</script>world</p>",
            &ebook_rs::SanitizeOptions::default(),
        );
        assert!(!clean.contains("<script>"));
        let bionic = ebook_rs::transform_bionic_reading(&clean);
        assert!(bionic.contains("<b class=\"ebook-bionic\">"));

        let mut pipeline = ebook_rs::TransformPipeline::new();
        pipeline.add(ebook_rs::SmartTypographyTransform);
        let opts = ebook_rs::ConversionOptions::default();
        let pipe_epub =
            export_book_bytes_with_pipeline(&book, Path::new("out.epub"), &opts, &pipeline)
                .expect("pipeline epub export");
        assert!(!pipe_epub.is_empty());
        let pipe_pdf =
            export_book_bytes_with_pipeline(&book, Path::new("out.pdf"), &opts, &pipeline)
                .expect("pipeline pdf export");
        assert!(!pipe_pdf.is_empty());
    }

    #[test]
    fn test_sync_state_crdt_merge_and_cfi_range() {
        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");
        let sec0 = book.section(0).expect("section 0");
        let phrase = sec0
            .plain_text
            .split_whitespace()
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
        let items = vec![Annotation {
            section: 0,
            note: String::new(),
            quote: phrase,
            kind: "highlight".into(),
            created: "1700000000".into(),
            color: "yellow".into(),
            style: String::new(),
            block_index: None,
            char_range: None,
        }];
        let json = format_annotations_w3c_json(&book, &items, &[]).expect("w3c json");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let cfi_val = parsed[0]["target"]["selector"][0]["value"]
            .as_str()
            .expect("cfi value");
        let parsed_cfi = ebook_rs::Cfi::parse(cfi_val).expect("parse cfi");
        assert!(parsed_cfi.is_range(), "expected range CFI, got {cfi_val}");

        let mut state = PersistedState::default();
        state.recent.push(RecentBook {
            path: "/books/novel.epub".into(),
            title: "Novel".into(),
            section: 1,
            opened: "100".into(),
            content_hash: "hash-abc".into(),
            total: 10,
            ..Default::default()
        });
        let mut remote = ebook_rs::SyncState::new();
        remote.set_position(ebook_rs::ReadingPosition {
            book_id: "hash-abc".into(),
            spine_index: 5,
            char_offset: 0,
            cfi: "epubcfi(/6/12!/4/2/1:0)".into(),
            progression: 0.5,
            updated_at_ms: 200_000,
            device_id: "tablet".into(),
        });
        let encoded = serde_json::to_string(&remote).expect("serialize sync");
        let decoded: ebook_rs::SyncState =
            serde_json::from_str(&encoded).expect("deserialize sync");
        let updated = merge_sync_state(&mut state, &decoded);
        assert_eq!(updated, 1);
        assert_eq!(state.recent[0].section, 5);
        assert_eq!(state.recent[0].cfi, "epubcfi(/6/12!/4/2/1:0)");
    }

    #[test]
    fn test_koreader_progress_and_cfi_sorting() {
        let mut state = PersistedState::default();
        state.recent.push(RecentBook {
            path: "/books/novel.epub".into(),
            title: "Novel".into(),
            section: 2,
            opened: "150".into(),
            content_hash: "hash-ko".into(),
            total: 10,
            ..Default::default()
        });

        let kr = export_koreader_progress(&state, "/books/novel.epub", "eParna")
            .expect("koreader progress");
        assert_eq!(kr.document, "hash-ko");
        assert_eq!(kr.timestamp, 150);

        let remote_kr = ebook_rs::KoreaderProgress {
            document: "hash-ko".into(),
            progress: ebook_rs::Cfi::from_spine_index(6, None, 0).to_string(),
            percentage: 0.7,
            device: "kobo".into(),
            timestamp: 300,
        };
        assert!(import_koreader_progress(&mut state, &remote_kr));
        assert_eq!(state.recent[0].section, 6);

        let a1 = Annotation {
            section: 3,
            char_range: Some((10, 20)),
            created: "1".into(),
            ..Default::default()
        };
        let a2 = Annotation {
            section: 1,
            char_range: Some((5, 15)),
            created: "2".into(),
            ..Default::default()
        };
        let a3 = Annotation {
            section: 3,
            char_range: Some((15, 25)),
            created: "3".into(),
            ..Default::default()
        };
        assert!(annotations_overlap(&a1, &a3));
        assert!(!annotations_overlap(&a1, &a2));

        let mut list = vec![a1, a2, a3];
        sort_annotations_by_cfi(&mut list);
        assert_eq!(list[0].section, 1);
        assert_eq!(list[1].char_range, Some((10, 20)));

        let epub = ebook_rs::sample_builder::generate_sample_epub().expect("sample epub");
        let book = ebook_rs::Book::from_bytes(&epub).expect("parse sample epub");
        let exported = export_book_bytes_with_pipeline(
            &book,
            Path::new("out.epub"),
            &default_export_options(),
            &default_export_pipeline(),
        )
        .expect("pipeline export");
        assert!(!exported.is_empty());
    }
}
