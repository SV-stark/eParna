use crate::export::{
    build_sync_state, default_export_options, default_export_pipeline,
    export_book_bytes_with_pipeline, export_koreader_progress, format_annotations_markdown,
    format_annotations_w3c_json, format_citations, import_koreader_progress, merge_sync_state,
    optimize_book_epub3, sanitize_filename,
};
use crate::{ReaderView, notify_simple};
use gpui_kit::*;

impl ReaderView {
    pub(crate) fn export_sync_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn import_sync_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn export_koreader_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn import_koreader_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn export_book_as(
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
        self.busy_message = Some(format!("Exporting {label_s}\u{2026}"));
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

    pub(crate) fn export_book_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.busy_message = Some("Exporting book\u{2026}".into());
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

    pub(crate) fn optimize_epub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.busy_message = Some("Optimizing EPUB 3\u{2026}".into());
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

    pub(crate) fn citations_body(&self) -> Option<String> {
        self.book.as_deref().map(format_citations)
    }

    pub(crate) fn annotations_to_markdown(&self, title: &str, author: &str) -> String {
        format_annotations_markdown(title, author, &self.annotations)
    }

    pub(crate) fn copy_annotations_markdown(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(crate) fn export_annotations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn export_search_results_json(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(crate) fn export_annotations_w3c_json(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
