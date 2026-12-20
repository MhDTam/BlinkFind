use crate::i18n::normalize_search_text;
use flate2::read::ZlibDecoder;
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MAX_PLAIN_BYTES: usize = 512 * 1024;
const MAX_ARCHIVE_ENTRY_BYTES: usize = 2 * 1024 * 1024;
const MAX_PDF_BYTES: usize = 12 * 1024 * 1024;

/// Checks whether a file contains `needle_norm` (already normalized via `normalize_search_text`).
/// Supports plain text/code, DOCX/XLSX/PPTX/ODT/EPUB archives, and PDF documents (with FlateDecode).
pub fn file_contains_query(path: &str, needle_norm: &str) -> bool {
    if needle_norm.is_empty() {
        return true;
    }
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" => {
            office_or_epub_contains(path, &ext, needle_norm)
        }
        "pdf" => pdf_contains(path, needle_norm),
        _ => plain_text_contains(path, needle_norm),
    }
}

/// Returns a short readable snippet centered around the first matching occurrence for Preview / Quick Look.
pub fn extract_matching_snippet(path: &str, needle_raw: &str) -> Option<String> {
    let needle_norm = normalize_search_text(needle_raw.trim());
    if needle_norm.is_empty() {
        return None;
    }
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let text = match ext.as_str() {
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" => {
            extract_office_text(path, &ext, 256 * 1024)?
        }
        "pdf" => extract_pdf_text(path, 256 * 1024)?,
        _ => {
            let mut f = File::open(path).ok()?;
            let mut buf = vec![0u8; MAX_PLAIN_BYTES];
            let n = f.read(&mut buf).ok()?;
            if buf[..n.min(512)].contains(&0) {
                return None;
            }
            String::from_utf8_lossy(&buf[..n]).into_owned()
        }
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if normalize_search_text(trimmed).contains(needle_norm.as_ref()) {
            let snippet: String = if trimmed.chars().count() > 180 {
                format!("{}…", trimmed.chars().take(179).collect::<String>())
            } else {
                trimmed.to_string()
            };
            return Some(snippet);
        }
    }
    None
}

fn plain_text_contains(path: &str, needle_norm: &str) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut buf = vec![0u8; MAX_PLAIN_BYTES];
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    if n == 0 || buf[..n.min(512)].contains(&0) {
        return false;
    }
    let text = String::from_utf8_lossy(&buf[..n]);
    normalize_search_text(&text).contains(needle_norm)
}

fn strip_xml_tags(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len() / 2);
    let mut in_tag = false;
    let mut last_space = false;
    for ch in xml.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !last_space && !out.is_empty() {
                    out.push(' ');
                    last_space = true;
                }
            }
            '>' => {
                in_tag = false;
            }
            _ if !in_tag => {
                if ch == '\n' || ch == '\r' || ch == '\t' {
                    if !last_space && !out.is_empty() {
                        out.push('\n');
                        last_space = true;
                    }
                } else {
                    out.push(ch);
                    last_space = ch == ' ';
                }
            }
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn is_target_xml_entry(ext: &str, name: &str) -> bool {
    let nl = name.to_ascii_lowercase();
    match ext {
        "docx" => nl == "word/document.xml" || nl.starts_with("word/header") || nl.starts_with("word/footer"),
        "xlsx" => nl == "xl/sharedstrings.xml" || (nl.starts_with("xl/worksheets/") && nl.ends_with(".xml")),
        "pptx" => nl.starts_with("ppt/slides/slide") && nl.ends_with(".xml"),
        "odt" | "ods" | "odp" => nl == "content.xml",
        "epub" => nl.ends_with(".xhtml") || nl.ends_with(".html") || nl.ends_with(".htm"),
        _ => false,
    }
}

fn office_or_epub_contains(path: &str, ext: &str, needle_norm: &str) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return false;
    };
    let mut xml = String::new();
    for i in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        if !is_target_xml_entry(ext, entry.name()) || entry.size() > MAX_ARCHIVE_ENTRY_BYTES as u64 {
            continue;
        }
        xml.clear();
        if entry.read_to_string(&mut xml).is_ok() {
            let plain = strip_xml_tags(&xml);
            if normalize_search_text(&plain).contains(needle_norm) {
                return true;
            }
        }
    }
    false
}

pub(crate) fn extract_office_text(path: &str, ext: &str, max_chars: usize) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let mut combined = String::new();
    let mut xml = String::new();
    for i in 0..zip.len() {
        if combined.len() >= max_chars {
            break;
        }
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        if !is_target_xml_entry(ext, entry.name()) || entry.size() > MAX_ARCHIVE_ENTRY_BYTES as u64 {
            continue;
        }
        xml.clear();
        if entry.read_to_string(&mut xml).is_ok() {
            combined.push_str(&strip_xml_tags(&xml));
            combined.push('\n');
        }
    }
    if combined.is_empty() { None } else { Some(combined) }
}

fn extract_pdf_literal_text(raw: &[u8], out: &mut String) {
    let mut i = 0;
    let n = raw.len();
    while i < n {
        if raw[i] == b'(' {
            i += 1;
            let mut depth = 1usize;
            let mut start_len = out.len();
            while i < n && depth > 0 {
                let b = raw[i];
                if b == b'\\' && i + 1 < n {
                    i += 1;
                    let esc = raw[i];
                    match esc {
                        b'n' => out.push('\n'),
                        b'r' | b't' => out.push(' '),
                        b'(' | b')' | b'\\' => out.push(esc as char),
                        _ => {}
                    }
                    i += 1;
                    continue;
                }
                if b == b'(' {
                    depth += 1;
                } else if b == b')' {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                } else if b >= 0x20 && b < 0x7F {
                    out.push(b as char);
                }
                i += 1;
            }
            if out.len() > start_len {
                out.push(' ');
                start_len = out.len();
                let _ = start_len;
            }
        } else {
            i += 1;
        }
    }
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn pdf_contains(path: &str, needle_norm: &str) -> bool {
    let Some(text) = extract_pdf_text(path, 512 * 1024) else {
        return false;
    };
    normalize_search_text(&text).contains(needle_norm)
}

pub(crate) fn extract_pdf_text(path: &str, max_out: usize) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_PDF_BYTES as u64 {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let mut out = String::new();
    let mut pos = 0usize;

    // Scan FlateDecode streams inside the PDF
    while pos < data.len() && out.len() < max_out {
        let Some(rel_stream) = find_subslice(&data[pos..], b"stream") else {
            break;
        };
        let stream_kw = pos + rel_stream;
        let mut s_start = stream_kw + 6;
        if s_start < data.len() && data[s_start] == b'\r' {
            s_start += 1;
        }
        if s_start < data.len() && data[s_start] == b'\n' {
            s_start += 1;
        }
        let Some(rel_end) = find_subslice(&data[s_start..], b"endstream") else {
            break;
        };
        let s_end = s_start + rel_end;
        let stream_bytes = &data[s_start..s_end];

        let mut decoded = Vec::new();
        if ZlibDecoder::new(stream_bytes)
            .take(256 * 1024)
            .read_to_end(&mut decoded)
            .is_ok()
            && !decoded.is_empty()
        {
            if find_subslice(&decoded, b"BT").is_some()
                || find_subslice(&decoded, b"Tj").is_some()
                || find_subslice(&decoded, b"TJ").is_some()
            {
                extract_pdf_literal_text(&decoded, &mut out);
                out.push('\n');
            }
        } else if stream_bytes.len() < 128 * 1024
            && (find_subslice(stream_bytes, b"Tj").is_some()
                || find_subslice(stream_bytes, b"TJ").is_some())
        {
            extract_pdf_literal_text(stream_bytes, &mut out);
            out.push('\n');
        }

        pos = s_end + 9;
    }

    if out.trim().is_empty() {
        // Fallback raw printable string scan for simple uncompressed PDFs
        let fallback = String::from_utf8_lossy(&data[..data.len().min(256 * 1024)]);
        if fallback.len() > 0 {
            return Some(fallback.into_owned());
        }
        None
    } else {
        Some(out)
    }
}
