use crate::config::covers_dir;
use crate::models::RecentBook;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "epub", "kepub", "mobi", "azw3", "kfx", "fb2", "pdf", "txt", "md", "markdown", "docx", "odt",
    "rtf", "cbz", "lit", "html", "htm", "xhtml", "htmlz", "txtz", "oeb", "opf", "zip", "pdb",
    "pmlz", "rb", "tcr", "pptx", "typ", "typst", "adoc", "asciidoc", "org", "rst", "tex", "latex",
];

/// Return a normalized short format label for a book path (handles OEB
/// directories and compound `.kepub.epub` filenames).
pub fn detect_format_label(path: &Path) -> String {
    if path.is_dir() {
        return "oeb".to_string();
    }
    let lower_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if lower_name.ends_with(".kepub.epub") {
        return "kepub".to_string();
    }
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn simple_hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn mime_ext(mime: &str) -> &'static str {
    if mime.contains("jpeg") || mime.contains("jpg") {
        "jpg"
    } else if mime.contains("png") {
        "png"
    } else if mime.contains("gif") {
        "gif"
    } else if mime.contains("webp") {
        "webp"
    } else if mime.contains("bmp") {
        "bmp"
    } else if mime.contains("svg") {
        "svg"
    } else {
        "img"
    }
}

/// Open a book from a path, using lazy EPUB section hydration for `.epub` files
/// and zero-copy memory mapping for large non-EPUB files (> 16 MiB).
pub fn open_book_path(path: &Path) -> Result<ebook_rs::Book, ebook_rs::EbookError> {
    let is_epub = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("epub") || e.eq_ignore_ascii_case("kepub"));
    if is_epub
        && path.is_file()
        && let Ok(book) = ebook_rs::Book::options().enable_lazy().open_file(path)
    {
        return Ok(book);
    }
    let use_mmap =
        path.is_file() && std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > 16 * 1024 * 1024;
    if use_mmap && let Ok(book) = ebook_rs::Book::options().enable_mmap().open_file(path) {
        return Ok(book);
    }
    ebook_rs::Book::options().open_file(path)
}

pub fn cache_cover_to_disk(book: &ebook_rs::Book, path: &str) -> String {
    let Some((bytes, mime)) = book.cover_image() else {
        return String::new();
    };
    if bytes.len() > 3 * 1024 * 1024 {
        return String::new();
    }
    let dir = covers_dir();
    let file = dir.join(format!("{}.{}", simple_hash(path), mime_ext(mime)));
    std::fs::write(&file, &bytes)
        .ok()
        .map(|_| file.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Index `book` at `path` into `index` if missing or modified on disk.
pub fn index_book_into(index: &mut ebook_rs::LibraryIndex, path: &Path, book: &ebook_rs::Book) {
    let key = path.to_string_lossy().replace('\\', "/");
    let meta = std::fs::metadata(path).ok();
    let file_size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified_unix_ms = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if let Some(existing) = index.get(&key)
        && existing.file_size == file_size
        && existing.modified_unix_ms == modified_unix_ms
    {
        return;
    }
    let path_str = path.to_string_lossy().to_string();
    index.index_book(key, path_str, book, file_size, modified_unix_ms);
}

fn normalize_path_key(path: &str) -> String {
    path.replace('\\', "/")
}

pub fn scan_folder_with_index(
    folder: PathBuf,
    existing_paths: HashSet<String>,
    mut existing_hashes: HashSet<String>,
    index: &mut ebook_rs::LibraryIndex,
) -> Vec<RecentBook> {
    let existing_normalized: HashSet<String> = existing_paths
        .iter()
        .map(|p| normalize_path_key(p))
        .collect();
    let mut visited_dirs: HashSet<PathBuf> = HashSet::new();
    let mut found = Vec::new();
    let mut stack = vec![folder];
    while let Some(dir) = stack.pop() {
        let canon = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if !visited_dirs.insert(canon) {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.is_file()
                    && let Some(ext) = p.extension().and_then(|e| e.to_str())
                    && SUPPORTED_EXTENSIONS.contains(&ext.to_lowercase().as_str())
                {
                    found.push(p);
                }
            }
        }
    }

    let now = format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    );

    let mut scanned = Vec::new();
    for p in found {
        let key = p.to_string_lossy().to_string();
        if existing_normalized.contains(&normalize_path_key(&key)) {
            continue;
        }
        let file_size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let is_epub = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("epub"));
        let book_res = if file_size > 32 * 1024 * 1024 && is_epub {
            ebook_rs::Book::options()
                .enable_lazy()
                .open_file(&p)
                .or_else(|_| open_book_path(&p))
        } else {
            open_book_path(&p)
        };
        if let Ok(book) = book_res {
            let content_hash = if file_size <= 32 * 1024 * 1024 {
                book.fingerprint().content_hash
            } else {
                String::new()
            };
            if !content_hash.is_empty() && !existing_hashes.insert(content_hash.clone()) {
                continue;
            }
            index_book_into(index, &p, &book);
            let title = book.metadata().title.clone();
            let author = book.metadata().creator().to_string();
            let format = detect_format_label(&p);
            let total = book.sections().len();
            let cover = cache_cover_to_disk(&book, &key);

            scanned.push(RecentBook {
                path: key,
                title,
                section: 0,
                opened: now.clone(),
                favorite: false,
                status: "reading".into(),
                content_hash,
                cfi: String::new(),
                author,
                format,
                total,
                cover,
                reading_time_secs: 0,
                scroll_fraction: 0.0,
            });
        }
    }
    scanned
}

pub fn merge_scanned_books(recent: &mut Vec<RecentBook>, scanned: Vec<RecentBook>) -> usize {
    let mut added = 0usize;
    for book in scanned {
        let book_key = normalize_path_key(&book.path);
        let dup_path = recent
            .iter()
            .any(|r| normalize_path_key(&r.path) == book_key);
        let dup_hash = !book.content_hash.is_empty()
            && recent
                .iter()
                .any(|r| !r.content_hash.is_empty() && r.content_hash == book.content_hash);
        if dup_path || dup_hash {
            continue;
        }
        recent.push(book);
        added += 1;
    }
    added
}

pub fn book_pct(r: &RecentBook) -> f32 {
    if r.total == 0 {
        0.0
    } else {
        (((r.section.saturating_add(1)) as f32 / r.total as f32) * 100.0)
            .round()
            .clamp(0.0, 100.0)
    }
}

pub fn book_title(r: &RecentBook) -> String {
    if r.title.is_empty() {
        r.path.clone()
    } else {
        r.title.clone()
    }
}

pub fn book_subtitle(r: &RecentBook) -> String {
    match (r.author.is_empty(), r.format.is_empty()) {
        (false, false) => format!("{} \u{b7} {}", r.author, r.format),
        (false, true) => r.author.clone(),
        (true, false) => r.format.clone(),
        (true, true) => String::new(),
    }
}

pub fn cover_for(covers: &HashMap<String, String>, r: &RecentBook) -> Option<String> {
    if r.cover.is_empty() {
        None
    } else if let Some(cached) = covers.get(&r.cover) {
        Some(cached.clone())
    } else if std::path::Path::new(&r.cover).exists() {
        Some(r.cover.clone())
    } else {
        None
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_scanned_books_deduplicates_by_path_and_hash() {
        let mut recent = vec![RecentBook {
            path: "/a/book1.epub".into(),
            content_hash: "hash1".into(),
            ..Default::default()
        }];

        let scanned = vec![
            RecentBook {
                path: "/a/book1.epub".into(),
                content_hash: "hash1".into(),
                ..Default::default()
            },
            RecentBook {
                path: "/b/copy_of_book1.epub".into(),
                content_hash: "hash1".into(),
                ..Default::default()
            },
            RecentBook {
                path: "/b/book2.epub".into(),
                content_hash: "hash2".into(),
                ..Default::default()
            },
        ];

        let added = merge_scanned_books(&mut recent, scanned);
        assert_eq!(added, 1);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[1].path, "/b/book2.epub");
    }

    #[test]
    fn test_book_pct_and_truncate() {
        let r = RecentBook {
            section: 4,
            total: 10,
            ..Default::default()
        };
        assert_eq!(book_pct(&r), 50.0);
        assert_eq!(book_pct(&RecentBook::default()), 0.0);

        let stale = RecentBook {
            section: 25,
            total: 10,
            ..Default::default()
        };
        assert_eq!(book_pct(&stale), 100.0);

        let mut win_recent = vec![RecentBook {
            path: r"C:\books\demo.epub".into(),
            ..Default::default()
        }];
        let added = merge_scanned_books(
            &mut win_recent,
            vec![RecentBook {
                path: "C:/books/demo.epub".into(),
                ..Default::default()
            }],
        );
        assert_eq!(added, 0);

        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello world", 5), "hell\u{2026}");
    }

    #[test]
    fn test_simple_hash_is_deterministic() {
        assert_eq!(simple_hash("eparna"), simple_hash("eparna"));
        assert_ne!(simple_hash("eparna"), simple_hash("epustak"));
    }

    #[test]
    fn test_detect_format_label() {
        assert_eq!(detect_format_label(Path::new("novel.kepub.epub")), "kepub");
        assert_eq!(detect_format_label(Path::new("slides.PPTX")), "pptx");
        assert_eq!(detect_format_label(Path::new("paper.typ")), "typ");
        assert_eq!(detect_format_label(Path::new(".")), "oeb");
    }
}
