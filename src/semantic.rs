use crate::config::AppConfig;
use crate::content_search::{extract_office_text, extract_pdf_text};
use crate::i18n::normalize_search_text;
use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::UNIX_EPOCH;

const MAX_DOC_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_STORED_TEXT_BYTES: usize = 4096;
const MAX_DOCS_TOTAL: usize = 8000;
const CACHE_NAME: &str = "doc_index_v1.zst";

/// Bilingual Arabic <-> English everyday concept groups for local description/synonym search.
/// Every group links Arabic phrasing, common colloquial forms, and English equivalents.
const CONCEPT_GROUPS: &[&[&str]] = &[
    // Finance, invoices, receipts & tax
    &["فاتورة", "فواتير", "وصل", "ايصال", "دفع", "مدفوعات", "invoice", "receipt", "bill", "billing", "payment", "pay"],
    &["تقرير", "تقارير", "ملخص", "report", "reports", "summary", "brief"],
    &["مالي", "مالية", "ميزانية", "حسابات", "مصروفات", "مصاريف", "رواتب", "راتب", "finance", "financial", "budget", "accounting", "expense", "expenses", "salary", "payroll"],
    &["ضريبة", "ضرائب", "زكاة", "tax", "taxes", "vat"],
    &["بنك", "مصرف", "كشف", "حوالة", "تحويل", "bank", "statement", "transfer", "iban"],
    // Legal, contracts & identity
    &["عقد", "عقود", "اتفاقية", "بنود", "توكيل", "ايجار", "اجار", "تأجير", "شقة", "عقار", "contract", "agreement", "terms", "deed", "mou", "lease", "rent", "rental", "tenant", "property"],
    &["هوية", "بطاقة", "جنسية", "وطنية", "مدنية", "id", "identity", "card", "national"],
    &["جواز", "سفر", "فيزا", "تأشيرة", "passport", "visa", "travel", "flight", "ticket", "تذكرة", "طيران", "حجز", "booking"],
    &["رخصة", "اجازة", "قيادة", "سيارة", "تأمين", "license", "licence", "insurance", "car", "vehicle", "registration"],
    // Career, education & documents
    &["سيرة", "ذاتية", "توظيف", "وظيفة", "cv", "resume", "portfolio", "job", "career"],
    &["شهادة", "شهادات", "دبلوم", "تخرج", "تقدير", "certificate", "diploma", "degree", "award", "transcript"],
    &["محاضرة", "محاضرات", "درس", "دروس", "كورس", "دورة", "منهج", "امتحان", "واجب", "lecture", "lesson", "course", "tutorial", "exam", "homework", "syllabus", "study", "جامعة", "مدرسة", "university"],
    &["كتاب", "كتب", "رواية", "مرجع", "مقال", "بحث", "book", "ebook", "novel", "paper", "thesis", "research", "guide", "manual", "دليل"],
    &["عرض", "تقديمي", "شرائح", "سلايد", "presentation", "slides", "deck", "powerpoint", "pptx", "keynote"],
    &["جدول", "بيانات", "احصائية", "إكسل", "spreadsheet", "sheet", "excel", "xlsx", "csv", "table", "data"],
    &["ملاحظة", "ملاحظات", "مذكرة", "مسودة", "note", "notes", "memo", "draft", "todo", "قائمة"],
    &["خطة", "مشروع", "مقترح", "plan", "project", "proposal", "roadmap", "spec"],
    // Health / Medical
    &["طبي", "طبية", "تحليل", "تحاليل", "وصفة", "علاج", "فحص", "مستشفى", "دكتور", "عيادة", "اشعة", "medical", "lab", "prescription", "doctor", "clinic", "hospital", "health", "xray", "scan"],
    // Media, screenshots & visual hints
    &["لقطة", "سكرين", "شاشة", "تصوير", "screenshot", "screen", "snip", "capture", "shot"],
    &["شخصية", "سيلفي", "بورتريه", "وجه", "selfie", "portrait", "headshot", "avatar", "profile"],
    &["خلفية", "خلفيات", "سطح", "wallpaper", "background", "bg", "desktop", "4k", "uhd"],
    &["شعار", "لوقو", "لوغو", "ايقونة", "رمز", "logo", "icon", "brand", "badge", "vector", "svg"],
    &["تصميم", "بوستر", "اعلان", "منشور", "بانر", "غلاف", "design", "poster", "banner", "cover", "flyer", "mockup", "ui", "ux", "figma"],
    &["عائلة", "اهل", "اصدقاء", "زواج", "عرس", "حفلة", "عيد", "family", "wedding", "party", "birthday", "friends", "event", "مناسبة"],
    &["رحلة", "سفرة", "عطلة", "مصيف", "بحر", "جبل", "غروب", "trip", "vacation", "holiday", "beach", "mountain", "sunset", "nature", "طبيعة"],
    &["كاميرا", "ايفون", "آيفون", "موبايل", "هاتف", "camera", "iphone", "img", "dsc", "dcim", "heic", "raw"],
    &["فيديو", "مقطع", "تصوير", "فيلم", "مونتاج", "ريلز", "تيكتوك", "video", "clip", "movie", "reel", "reels", "tiktok", "shorts", "edit", "footage", "render", "export"],
    &["موسيقى", "اغنية", "أغنية", "صوت", "صوتية", "تسجيل", "بودكاست", "music", "song", "audio", "sound", "recording", "voice", "podcast", "track", "beat", "sfx"],
    // Software, backups & archives
    &["برنامج", "تطبيق", "تثبيت", "سيتاب", "اداة", "app", "application", "software", "installer", "setup", "tool", "exe", "msi"],
    &["لعبة", "العاب", "ألعاب", "game", "games", "gaming", "steam", "mod"],
    &["نسخة", "احتياطية", "ارشيف", "مضغوط", "backup", "archive", "compressed", "zip", "rar", "7z"],
    &["برمجة", "كود", "سورس", "سكريبت", "code", "source", "script", "src", "dev", "api", "github", "repo"],
    // Everyday home/other
    &["وصفة", "طبخ", "اكلة", "طعام", "recipe", "cooking", "food", "menu", "مطعم"],
    &["عربي", "مترجم", "ترجمة", "arabic", "translation", "translated", "subtitle", "ترجمات"],
    &["مهم", "عاجل", "نهائي", "معتمد", "final", "important", "urgent", "approved", "signed", "موقع"],
];

/// Returns normalized synonym group for a given term (or empty slice if no concept group matches).
/// Includes the term's own concept peers across both Arabic and English.
pub fn expand_term_synonyms(raw_term_norm: &str) -> Vec<&'static str> {
    if raw_term_norm.chars().count() < 2 {
        return Vec::new();
    }
    let mut out: Vec<&'static str> = Vec::new();
    for group in CONCEPT_GROUPS {
        let mut hit = false;
        for &kw in *group {
            let kn = normalize_search_text(kw);
            if kn == raw_term_norm
                || (raw_term_norm.chars().count() >= 3
                    && kn.chars().count() >= 3
                    && (kn.contains(raw_term_norm) || raw_term_norm.contains(kn.as_ref())))
            {
                hit = true;
                break;
            }
        }
        if hit {
            for &kw in *group {
                if !out.contains(&kw) {
                    out.push(kw);
                }
            }
        }
    }
    out
}

/// Checks whether `haystack_norm` matches a word/concept list and returns the matched keyword.
pub fn first_concept_match<'a>(haystack_norm: &str, synonyms: &[&'a str]) -> Option<&'a str> {
    for &kw in synonyms {
        let kn = normalize_search_text(kw);
        if kn.len() < 2 {
            continue;
        }
        // Short ASCII keywords (<=3 chars like "id", "cv", "ui") require token boundary to avoid noise!
        if kn.is_ascii() && kn.len() <= 3 {
            let found = haystack_norm
                .split(|c: char| !c.is_alphanumeric())
                .any(|tok| tok == kn.as_ref());
            if found {
                return Some(kw);
            }
        } else if haystack_norm.contains(kn.as_ref()) {
            return Some(kw);
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocRecord {
    pub path: String,
    pub path_lower: String,
    pub size: u64,
    pub modified: i64,
    pub norm_text: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SemanticIndex {
    pub docs: Vec<DocRecord>,
}

impl SemanticIndex {
    pub fn len(&self) -> usize {
        self.docs.len()
    }

    /// Searches local document body text by both direct terms AND bilingual AR<->EN concept synonyms.
    /// Returns `path_lower -> (score, snippet)`.
    pub fn search(
        &self,
        raw_terms_norm: &[String],
        term_synonyms: &[Vec<&'static str>],
    ) -> HashMap<String, (u32, String)> {
        let mut results = HashMap::new();
        if self.docs.is_empty() || raw_terms_norm.is_empty() {
            return results;
        }
        for doc in &self.docs {
            let mut matched_terms = 0usize;
            let mut score = 0u32;
            let mut first_hit_term: Option<String> = None;

            for (i, term) in raw_terms_norm.iter().enumerate() {
                if term.chars().count() < 2 {
                    continue;
                }
                if doc.norm_text.contains(term.as_str()) {
                    matched_terms += 1;
                    score += 42;
                    if first_hit_term.is_none() {
                        first_hit_term = Some(term.clone());
                    }
                } else if let Some(syns) = term_synonyms.get(i) {
                    if let Some(kw) = first_concept_match(&doc.norm_text, syns) {
                        matched_terms += 1;
                        score += 24;
                        if first_hit_term.is_none() {
                            first_hit_term = Some(normalize_search_text(kw).into_owned());
                        }
                    }
                }
            }

            // Require all terms for short queries (1-2 words), or at least 2 terms for longer descriptions
            let need = if raw_terms_norm.len() <= 2 {
                raw_terms_norm.len()
            } else {
                raw_terms_norm.len().saturating_sub(1).max(2)
            };
            if matched_terms >= need && score > 0 {
                let snippet = first_hit_term
                    .as_deref()
                    .and_then(|needle| snippet_from_norm(&doc.excerpt, &doc.norm_text, needle))
                    .unwrap_or_else(|| doc.excerpt.clone());
                results.insert(doc.path_lower.clone(), (score, snippet));
            }
        }
        results
    }
}

fn snippet_from_norm(excerpt: &str, norm_text: &str, needle: &str) -> Option<String> {
    let pos = norm_text.find(needle)?;
    if pos < 160 || excerpt.is_empty() {
        return Some(excerpt.to_string());
    }
    let start = norm_text.floor_char_boundary(pos.saturating_sub(42));
    let end = norm_text.ceil_char_boundary((pos + needle.len() + 96).min(norm_text.len()));
    let slice = norm_text[start..end].trim();
    if slice.is_empty() {
        Some(excerpt.to_string())
    } else {
        Some(format!("…{}…", slice))
    }
}

fn cache_path() -> PathBuf {
    AppConfig::cache_dir().join(CACHE_NAME)
}

pub fn load_semantic_cache() -> SemanticIndex {
    let p = cache_path();
    let Ok(bytes) = fs::read(&p) else {
        return SemanticIndex::default();
    };
    let Ok(raw) = zstd::decode_all(&bytes[..]) else {
        return SemanticIndex::default();
    };
    bincode::deserialize(&raw).unwrap_or_default()
}

pub fn save_semantic_cache(idx: &SemanticIndex) {
    let Ok(raw) = bincode::serialize(idx) else {
        return;
    };
    let Ok(compressed) = zstd::encode_all(&raw[..], 3) else {
        return;
    };
    let p = cache_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(p, compressed);
}

fn is_indexable_doc_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt" | "md" | "csv" | "log" | "rtf" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" | "pdf"
    )
}

fn extract_doc_text(path: &Path, ext: &str) -> Option<String> {
    let path_str = path.to_str()?;
    let raw = match ext {
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" => {
            extract_office_text(path_str, ext, 8192)?
        }
        "pdf" => extract_pdf_text(path_str, 8192)?,
        _ => {
            let mut f = File::open(path).ok()?;
            let mut buf = vec![0u8; 32 * 1024];
            let n = f.read(&mut buf).ok()?;
            if n == 0 || buf[..n.min(512)].contains(&0) {
                return None;
            }
            String::from_utf8_lossy(&buf[..n]).into_owned()
        }
    };
    let cleaned: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.chars().count() < 4 {
        return None;
    }
    Some(cleaned)
}

fn priority_doc_roots(cfg: &AppConfig) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if p.exists() && p.is_dir() && !roots.iter().any(|x| x == &p) {
            roots.push(p);
        }
    };

    if let Some(ud) = UserDirs::new() {
        if let Some(d) = ud.document_dir() {
            push_unique(d.to_path_buf());
        }
        if let Some(d) = ud.desktop_dir() {
            push_unique(d.to_path_buf());
        }
        if let Some(d) = ud.download_dir() {
            push_unique(d.to_path_buf());
        }
    }
    for r in &cfg.indexed_roots {
        let trimmed = r.trim();
        // Skip bare drive roots so local document semantic indexing stays super light & fast
        if trimmed.len() > 3 {
            push_unique(PathBuf::from(trimmed));
        }
    }
    roots
}

fn collect_doc_files(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth > 5 || out.len() >= MAX_DOCS_TOTAL {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= MAX_DOCS_TOTAL {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_lowercase();
        // Skip giant build/dependency trees inside Documents/Downloads
        if name == "node_modules" || name == ".git" || name == "target" || name == "__pycache__" {
            continue;
        }
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                collect_doc_files(&path, depth + 1, out);
            } else if ft.is_file() {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if is_indexable_doc_ext(&ext) {
                    out.push(path);
                }
            }
        }
    }
}

pub struct SemanticController {
    pub index: Arc<SemanticIndex>,
    pub indexing: Arc<AtomicBool>,
    pub indexed_count: Arc<AtomicUsize>,
    rx: crossbeam_channel::Receiver<Arc<SemanticIndex>>,
    tx: crossbeam_channel::Sender<Arc<SemanticIndex>>,
}

impl SemanticController {
    pub fn new() -> Self {
        let cached = Arc::new(load_semantic_cache());
        let count = cached.len();
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            index: cached,
            indexing: Arc::new(AtomicBool::new(false)),
            indexed_count: Arc::new(AtomicUsize::new(count)),
            rx,
            tx,
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut updated = false;
        while let Ok(next) = self.rx.try_recv() {
            self.indexed_count.store(next.len(), Ordering::Relaxed);
            self.index = next;
            updated = true;
        }
        updated
    }

    pub fn start_sync(&mut self, cfg: AppConfig) {
        if self.indexing.swap(true, Ordering::SeqCst) {
            return;
        }
        let prev = self.index.clone();
        let indexing = self.indexing.clone();
        let counter = self.indexed_count.clone();
        let tx = self.tx.clone();

        thread::Builder::new()
            .name("blinkfind-semantic".into())
            .spawn(move || {
                let mut prev_map: HashMap<String, DocRecord> = HashMap::with_capacity(prev.len());
                for d in &prev.docs {
                    prev_map.insert(d.path_lower.clone(), d.clone());
                }

                let roots = priority_doc_roots(&cfg);
                let mut files = Vec::new();
                for root in roots {
                    collect_doc_files(&root, 0, &mut files);
                }

                let mut seen: HashSet<String> = HashSet::with_capacity(files.len());
                let mut docs: Vec<DocRecord> = Vec::with_capacity(files.len());

                for path in files {
                    let Some(path_str) = path.to_str() else {
                        continue;
                    };
                    let path_lower = path_str.to_lowercase();
                    if !seen.insert(path_lower.clone()) {
                        continue;
                    }
                    let Ok(meta) = fs::metadata(&path) else {
                        continue;
                    };
                    let size = meta.len();
                    if size == 0 || size > MAX_DOC_FILE_BYTES {
                        continue;
                    }
                    let modified = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);

                    // Incremental reuse: zero disk I/O for unchanged documents!
                    if let Some(existing) = prev_map.remove(&path_lower) {
                        if existing.size == size && existing.modified == modified {
                            docs.push(existing);
                            continue;
                        }
                    }

                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    let Some(text) = extract_doc_text(&path, &ext) else {
                        continue;
                    };

                    let excerpt: String = text.chars().take(180).collect();
                    let norm_full = normalize_search_text(&text);
                    let cut = norm_full.floor_char_boundary(MAX_STORED_TEXT_BYTES.min(norm_full.len()));
                    let norm_text = norm_full[..cut].to_string();

                    docs.push(DocRecord {
                        path: path_str.to_string(),
                        path_lower,
                        size,
                        modified,
                        norm_text,
                        excerpt,
                    });
                    counter.store(docs.len(), Ordering::Relaxed);
                }

                let idx = SemanticIndex { docs };
                save_semantic_cache(&idx);
                let arc_idx = Arc::new(idx);
                let _ = tx.send(arc_idx);
                indexing.store(false, Ordering::SeqCst);
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bilingual_concept_expansion() {
        let ar = normalize_search_text("فاتورة");
        let syns = expand_term_synonyms(ar.as_ref());
        assert!(syns.contains(&"invoice"));
        assert!(syns.contains(&"receipt"));

        let en = normalize_search_text("lease");
        let syns_en = expand_term_synonyms(en.as_ref());
        assert!(syns_en.contains(&"ايجار"));
        assert!(syns_en.contains(&"contract"));
    }

    #[test]
    fn test_semantic_doc_search_cross_language() {
        let idx = SemanticIndex {
            docs: vec![DocRecord {
                path: r"C:\Users\demo\Documents\scan_0012.pdf".into(),
                path_lower: r"c:\users\demo\documents\scan_0012.pdf".into(),
                size: 12000,
                modified: 100,
                norm_text: normalize_search_text("اتفاقية تأجير شقة سكنية لمدة سنة").into_owned(),
                excerpt: "اتفاقية تأجير شقة سكنية لمدة سنة".into(),
            }],
        };
        let terms = vec![normalize_search_text("lease").into_owned()];
        let syns = vec![expand_term_synonyms(&terms[0])];
        let hits = idx.search(&terms, &syns);
        assert!(hits.contains_key(r"c:\users\demo\documents\scan_0012.pdf"));
    }
}
