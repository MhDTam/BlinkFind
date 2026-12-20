use crate::catalog::{evaluate_calculator, CatalogItem, CatalogKind};
use crate::content_search::file_contains_query;
use crate::i18n::normalize_search_text;
use crate::index::{FileKind, IndexStore};
use crate::semantic::{expand_term_synonyms, first_concept_match, SemanticIndex};
use chrono::Utc;
use crossbeam_channel::{Receiver, Sender};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config as NucleoConfig, Matcher, Utf32Str};
use rayon::prelude::*;
use regex::Regex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchScope {
    All,
    Files,
    Images,
    Videos,
    Audio,
    Docs,
    Code,
    Archives,
    Folders,
    Apps,
    Settings,
}

impl SearchScope {
    pub const ALL_SCOPES: [SearchScope; 11] = [
        Self::All,
        Self::Files,
        Self::Images,
        Self::Videos,
        Self::Audio,
        Self::Docs,
        Self::Code,
        Self::Archives,
        Self::Folders,
        Self::Apps,
        Self::Settings,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Files => "Files",
            Self::Images => "Images",
            Self::Videos => "Videos",
            Self::Audio => "Audio",
            Self::Docs => "Docs",
            Self::Code => "Code",
            Self::Archives => "Archives",
            Self::Folders => "Folders",
            Self::Apps => "Apps",
            Self::Settings => "Settings",
        }
    }

    #[inline]
    pub fn matches_file_kind(&self, kind: FileKind) -> bool {
        match self {
            Self::All => true,
            Self::Files => kind != FileKind::Folder,
            Self::Images => kind == FileKind::Image,
            Self::Videos => kind == FileKind::Video,
            Self::Audio => kind == FileKind::Audio,
            Self::Docs => kind == FileKind::Document,
            Self::Code => kind == FileKind::Code,
            Self::Archives => kind == FileKind::Archive,
            Self::Folders => kind == FileKind::Folder,
            Self::Apps => kind == FileKind::Executable,
            Self::Settings => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SortField {
    Relevance,
    Recent,
    Size,
    Name,
    Type,
}

impl SortField {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Relevance => "Best",
            Self::Recent => "Recent",
            Self::Size => "Size",
            Self::Name => "Name",
            Self::Type => "Type",
        }
    }
}

#[derive(Debug, Clone)]
pub enum SearchHit {
    Calculator { expr: String, result: String },
    Catalog { item: CatalogItem },
    File { idx: usize },
}

#[derive(Debug, Clone)]
pub struct SearchRequest {
    pub generation: u64,
    pub raw_query: String,
    pub scope: SearchScope,
    pub drive_filter: Option<String>,
    pub sort_field: SortField,
    pub sort_desc: bool,
    pub regex_mode: bool,
    pub include_system: bool,
    pub enable_calculator: bool,
    pub max_results: usize,
    pub store: Arc<IndexStore>,
    pub catalog: Arc<Vec<CatalogItem>>,
    pub semantic_index: Arc<SemanticIndex>,
}

#[derive(Debug, Clone)]
pub struct SearchResponse {
    pub generation: u64,
    pub hits: Vec<SearchHit>,
    pub total_matches: usize,
    pub elapsed_ms: f64,
    pub doc_snippets: HashMap<usize, String>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedQuery {
    pub terms: Vec<String>,
    pub excludes: Vec<String>,
    pub exts: Vec<String>,
    pub types: Vec<FileKind>,
    pub path_filters: Vec<String>,
    pub content_filter: Option<String>,
    pub size_min: Option<u64>,
    pub size_max: Option<u64>,
    pub modified_after: Option<i64>,
    pub regex_pattern: Option<String>,
    pub command_only: bool,
    pub setting_only: bool,
}

pub fn parse_size_spec(spec: &str) -> Option<(Option<u64>, Option<u64>)> {
    let s = spec.trim().to_ascii_lowercase();
    let (is_gt, is_lt, rest) = if let Some(r) = s.strip_prefix(">=") {
        (true, false, r)
    } else if let Some(r) = s.strip_prefix('>') {
        (true, false, r)
    } else if let Some(r) = s.strip_prefix("<=") {
        (false, true, r)
    } else if let Some(r) = s.strip_prefix('<') {
        (false, true, r)
    } else {
        (true, false, s.as_str())
    };

    let (num_str, mult): (&str, u64) = if let Some(n) = rest.strip_suffix("gb") {
        (n, 1024 * 1024 * 1024)
    } else if let Some(n) = rest.strip_suffix("mb") {
        (n, 1024 * 1024)
    } else if let Some(n) = rest.strip_suffix("kb") {
        (n, 1024)
    } else if let Some(n) = rest.strip_suffix('b') {
        (n, 1)
    } else {
        (rest, 1)
    };

    let val: f64 = num_str.trim().parse().ok()?;
    let bytes = (val * mult as f64) as u64;
    if is_gt {
        Some((Some(bytes), None))
    } else if is_lt {
        Some((None, Some(bytes)))
    } else {
        Some((Some(bytes), None))
    }
}

pub fn parse_query(raw: &str, force_regex: bool) -> ParsedQuery {
    let mut pq = ParsedQuery::default();
    let mut trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('>') {
        pq.command_only = true;
        trimmed = rest.trim();
    }
    if force_regex && !trimmed.is_empty() {
        pq.regex_pattern = Some(trimmed.to_string());
        return pq;
    }

    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in trimmed.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch.is_whitespace() && !in_quotes {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    let now = Utc::now().timestamp();

    let mut raw_free_terms: Vec<String> = Vec::new();
    let mut deferred_fillers: Vec<String> = Vec::new();
    // Soft natural-language modifiers (applied ONLY when no literal free filename words are present,
    // so searching "small light" or "big data" or "today news" NEVER hides real files!).
    let mut soft_size_min: Option<u64> = None;
    let mut soft_size_max: Option<u64> = None;
    let mut soft_modified_after: Option<i64> = None;
    let mut soft_tokens: Vec<String> = Vec::new();

    for tok in tokens {
        let lower = tok.to_lowercase();
        let norm = normalize_search_text(&lower).into_owned();
        if let Some(rest) = lower.strip_prefix("ext:") {
            for ext in rest.split(',').filter(|e| !e.is_empty()) {
                pq.exts.push(ext.trim_start_matches('.').to_string());
            }
        } else if let Some(rest) = lower.strip_prefix("type:") {
            for t in rest.split('|').flat_map(|x| x.split(',')) {
                match t {
                    "image" | "img" | "photo" | "pic" => pq.types.push(FileKind::Image),
                    "video" | "vid" | "movie" => pq.types.push(FileKind::Video),
                    "audio" | "music" | "sound" => pq.types.push(FileKind::Audio),
                    "doc" | "docs" | "document" | "pdf" => pq.types.push(FileKind::Document),
                    "code" | "src" | "dev" => pq.types.push(FileKind::Code),
                    "archive" | "zip" => pq.types.push(FileKind::Archive),
                    "folder" | "dir" => pq.types.push(FileKind::Folder),
                    "app" | "exe" => pq.types.push(FileKind::Executable),
                    "setting" | "settings" => pq.setting_only = true,
                    _ => {}
                }
            }
        } else if let Some(rest) = lower.strip_prefix("size:") {
            if let Some((min, max)) = parse_size_spec(rest) {
                if min.is_some() {
                    pq.size_min = min;
                }
                if max.is_some() {
                    pq.size_max = max;
                }
            }
        } else if let Some(rest) = lower.strip_prefix("dm:") {
            match rest {
                "today" => pq.modified_after = Some(now - 86_400),
                "week" | "7d" => pq.modified_after = Some(now - 7 * 86_400),
                "month" | "30d" => pq.modified_after = Some(now - 30 * 86_400),
                "year" | "365d" => pq.modified_after = Some(now - 365 * 86_400),
                _ => {
                    if let Ok(year) = rest.parse::<i32>() {
                        if let Some(dt) = chrono::NaiveDate::from_ymd_opt(year, 1, 1)
                            .and_then(|d| d.and_hms_opt(0, 0, 0))
                        {
                            pq.modified_after = Some(dt.and_utc().timestamp());
                        }
                    }
                }
            }
        } else if let Some(rest) = lower.strip_prefix("path:") {
            if !rest.is_empty() {
                pq.path_filters.push(rest.to_string());
            }
        } else if let Some(rest) = lower.strip_prefix("content:") {
            if !rest.is_empty() {
                pq.content_filter = Some(rest.to_string());
            }
        } else if let Some(rest) = tok.strip_prefix("r:") {
            if !rest.is_empty() {
                pq.regex_pattern = Some(rest.to_string());
            }
        } else if let Some(rest) = lower.strip_prefix('!').or_else(|| lower.strip_prefix('-')) {
            if !rest.is_empty() {
                pq.excludes.push(rest.to_string());
            }
        } else if let Some(rest) = lower.strip_prefix("*.") {
            if !rest.is_empty() && !rest.contains('*') {
                pq.exts.push(rest.to_string());
            } else {
                raw_free_terms.push(lower);
            }
        } else {
            // Smart bilingual natural-language intent detection (Arabic + English).
            // Only activates cleanly on clear standalone intent keywords so literal filenames still work!
            match norm.as_str() {
                // Polite / filler words (dropped only if other terms/filters exist)
                "ملف" | "ملفات" | "ابحث" | "دور" | "طلع" | "هات" | "اعطني" | "عطني" | "اريد"
                | "ابي" | "لي" | "عن" | "في" | "من" | "على" | "كل" | "جميع" | "find" | "search"
                | "show" | "get" | "me" | "my" | "the" | "all" | "file" | "files" | "of" | "in"
                | "for" | "with" | "recent" | "latest" | "احدث" | "اخر" | "جديد" | "جديده" => {
                    deferred_fillers.push(lower);
                }
                // File type intents
                "صور" | "صوره" | "الصور" | "الصوره" | "photos" | "images" | "pics" => {
                    if !pq.types.contains(&FileKind::Image) {
                        pq.types.push(FileKind::Image);
                    }
                }
                "فيديو" | "فيديوات" | "فيديوهات" | "مقطع" | "مقاطع" | "الفيديو" | "الفيديوهات"
                | "videos" | "movies" | "clips" => {
                    if !pq.types.contains(&FileKind::Video) {
                        pq.types.push(FileKind::Video);
                    }
                }
                "صوت" | "صوتيات" | "اغنيه" | "اغاني" | "موسيقي" | "الموسيقي" | "audio"
                | "music" | "songs" => {
                    if !pq.types.contains(&FileKind::Audio) {
                        pq.types.push(FileKind::Audio);
                    }
                }
                "مستند" | "مستندات" | "وثيقه" | "وثائق" | "المستندات" | "docs" | "documents" => {
                    if !pq.types.contains(&FileKind::Document) {
                        pq.types.push(FileKind::Document);
                    }
                }
                "كتب" | "الكتب" | "books" => {
                    pq.exts.push("pdf".into());
                    pq.exts.push("epub".into());
                }
                "مضغوط" | "مضغوطه" | "مضغوطات" | "ارشيف" | "archives" | "compressed" => {
                    if !pq.types.contains(&FileKind::Archive) {
                        pq.types.push(FileKind::Archive);
                    }
                }
                "مجلد" | "مجلدات" | "فولدر" | "فولدرات" | "folders" | "dirs" => {
                    if !pq.types.contains(&FileKind::Folder) {
                        pq.types.push(FileKind::Folder);
                    }
                }
                "برامج" | "برنامج" | "تطبيق" | "تطبيقات" | "البرامج" | "التطبيقات" | "apps" => {
                    if !pq.types.contains(&FileKind::Executable) {
                        pq.types.push(FileKind::Executable);
                    }
                }
                "اعدادات" | "الاعدادات" | "ضبط" | "settings" => {
                    pq.setting_only = true;
                }
                "كود" | "برمجه" | "الكود" | "البرمجه" | "scripts" => {
                    if !pq.types.contains(&FileKind::Code) {
                        pq.types.push(FileKind::Code);
                    }
                }
                // Date intents (soft: won't hide files literally named e.g. "today news.pdf")
                "اليوم" | "today" => {
                    soft_modified_after = Some(now - 86_400);
                    soft_tokens.push(lower);
                }
                "امس" | "بارحه" | "البارحه" | "yesterday" => {
                    soft_modified_after = Some(now - 2 * 86_400);
                    soft_tokens.push(lower);
                }
                "اسبوع" | "الاسبوع" | "هالاسبوع" | "week" => {
                    soft_modified_after = Some(now - 7 * 86_400);
                    soft_tokens.push(lower);
                }
                "شهر" | "الشهر" | "هالشهر" | "month" => {
                    soft_modified_after = Some(now - 30 * 86_400);
                    soft_tokens.push(lower);
                }
                // Size intents (soft: won't hide e.g. 11 MB "small-light-in-darkness-30s.mp4" or "big data.pdf")
                "كبير" | "كبيره" | "كبار" | "ضخم" | "ضخمه" | "اكبر" | "big" | "large" | "huge" => {
                    soft_size_min = Some(50 * 1024 * 1024);
                    soft_tokens.push(lower);
                }
                "صغير" | "صغيره" | "small" | "tiny" => {
                    soft_size_max = Some(1024 * 1024);
                    soft_tokens.push(lower);
                }
                _ => raw_free_terms.push(lower),
            }
        }
    }

    if raw_free_terms.is_empty() {
        // Pure intent query (e.g. "big videos", "صور اليوم", "فيديوهات كبيرة"): apply soft filters!
        if pq.size_min.is_none() {
            pq.size_min = soft_size_min;
        }
        if pq.size_max.is_none() {
            pq.size_max = soft_size_max;
        }
        if pq.modified_after.is_none() {
            pq.modified_after = soft_modified_after;
        }
        let has_intent = !pq.types.is_empty()
            || !pq.exts.is_empty()
            || pq.size_min.is_some()
            || pq.size_max.is_some()
            || pq.modified_after.is_some()
            || pq.setting_only
            || pq.command_only;
        if !has_intent {
            pq.terms = deferred_fillers;
        }
    } else {
        // Literal filename words exist (e.g. "small light", "big data", "today news"):
        // keep soft tokens as literal search terms so real files are NEVER silently filtered out!
        let mut combined = soft_tokens;
        combined.extend(raw_free_terms);
        pq.terms = combined;
    }
    pq
}

pub struct SearchWorker {
    tx: Sender<SearchRequest>,
    pub rx: Receiver<SearchResponse>,
    generation: Arc<AtomicU64>,
}

impl SearchWorker {
    pub fn new() -> Self {
        let (req_tx, req_rx) = crossbeam_channel::unbounded::<SearchRequest>();
        let (res_tx, res_rx) = crossbeam_channel::unbounded::<SearchResponse>();
        let generation = Arc::new(AtomicU64::new(0));
        let gen_worker = generation.clone();

        thread::Builder::new()
            .name("blinkfind-search".into())
            .spawn(move || {
                while let Ok(mut req) = req_rx.recv() {
                    while let Ok(newer) = req_rx.try_recv() {
                        req = newer;
                    }
                    if req.generation != gen_worker.load(Ordering::Relaxed) {
                        continue;
                    }
                    let resp = execute_search(&req, &gen_worker);
                    if resp.generation == gen_worker.load(Ordering::Relaxed) {
                        let _ = res_tx.send(resp);
                    }
                }
            })
            .ok();

        Self {
            tx: req_tx,
            rx: res_rx,
            generation,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn submit(
        &self,
        raw_query: String,
        scope: SearchScope,
        drive_filter: Option<String>,
        sort_field: SortField,
        sort_desc: bool,
        regex_mode: bool,
        include_system: bool,
        enable_calculator: bool,
        max_results: usize,
        store: Arc<IndexStore>,
        catalog: Arc<Vec<CatalogItem>>,
        semantic_index: Arc<SemanticIndex>,
    ) -> u64 {
        let g = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.tx.send(SearchRequest {
            generation: g,
            raw_query,
            scope,
            drive_filter,
            sort_field,
            sort_desc,
            regex_mode,
            include_system,
            enable_calculator,
            max_results,
            store,
            catalog,
            semantic_index,
        });
        g
    }
}

fn wildcard_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[inline]
fn contains_ignore_case(hay: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if needle_lower.is_ascii() {
        let nb = needle_lower.as_bytes();
        let hb = hay.as_bytes();
        if nb.len() > hb.len() {
            return false;
        }
        let first = nb[0];
        let limit = hb.len() - nb.len();
        for i in 0..=limit {
            if hb[i].to_ascii_lowercase() == first {
                let mut ok = true;
                for j in 1..nb.len() {
                    if hb[i + j].to_ascii_lowercase() != nb[j] {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    return true;
                }
            }
        }
        false
    } else {
        let needle_norm = normalize_search_text(needle_lower);
        normalize_search_text(hay).contains(needle_norm.as_ref())
    }
}

#[inline]
fn starts_with_ignore_case(hay: &str, prefix_lower: &str) -> bool {
    if prefix_lower.is_ascii() {
        let pb = prefix_lower.as_bytes();
        let hb = hay.as_bytes();
        if pb.len() > hb.len() {
            return false;
        }
        for i in 0..pb.len() {
            if hb[i].to_ascii_lowercase() != pb[i] {
                return false;
            }
        }
        true
    } else {
        let pref_norm = normalize_search_text(prefix_lower);
        normalize_search_text(hay).starts_with(pref_norm.as_ref())
    }
}

#[inline]
fn eq_ignore_case(hay: &str, needle_lower: &str) -> bool {
    if needle_lower.is_ascii() {
        let nb = needle_lower.as_bytes();
        let hb = hay.as_bytes();
        if nb.len() != hb.len() {
            return false;
        }
        for i in 0..nb.len() {
            if hb[i].to_ascii_lowercase() != nb[i] {
                return false;
            }
        }
        true
    } else {
        normalize_search_text(hay) == normalize_search_text(needle_lower)
    }
}

#[inline]
fn cmp_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let n = ab.len().min(bb.len());
    for i in 0..n {
        let ca = ab[i].to_ascii_lowercase();
        let cb = bb[i].to_ascii_lowercase();
        if ca != cb {
            return ca.cmp(&cb);
        }
    }
    ab.len().cmp(&bb.len())
}

pub fn execute_search(req: &SearchRequest, current_gen: &AtomicU64) -> SearchResponse {
    let start = Instant::now();
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let pq = parse_query(&req.raw_query, req.regex_mode);
    let mut hits: Vec<SearchHit> = Vec::new();

    // 1. Instant Calculator
    if req.enable_calculator {
        if let Some((expr, result)) = evaluate_calculator(&req.raw_query) {
            hits.push(SearchHit::Calculator { expr, result });
        }
    }

    let joined_terms = pq.terms.join(" ");

    // 2. Search Windows Settings, Installed Apps & BlinkFind Commands
    let want_catalog = pq.command_only
        || pq.setting_only
        || req.scope == SearchScope::Settings
        || req.scope == SearchScope::Apps
        || (req.include_system && req.scope == SearchScope::All && !joined_terms.is_empty());

    if want_catalog {
        let mut cat_matches: Vec<(CatalogItem, u32)> = Vec::new();
        for item in req.catalog.iter() {
            if pq.command_only && item.kind != CatalogKind::BlinkCommand {
                continue;
            }
            if (pq.setting_only || req.scope == SearchScope::Settings)
                && !matches!(
                    item.kind,
                    CatalogKind::WindowsSetting
                        | CatalogKind::SystemTool
                        | CatalogKind::BlinkCommand
                )
            {
                continue;
            }
            if req.scope == SearchScope::Apps && item.kind != CatalogKind::InstalledApp {
                continue;
            }

            if joined_terms.is_empty() {
                cat_matches.push((item.clone(), 500));
                continue;
            }

            let title_norm = normalize_search_text(&item.title);
            let kw_norm = normalize_search_text(&item.keywords_lower);
            let all_ok = pq.terms.iter().all(|t| {
                let tn = normalize_search_text(t);
                title_norm.contains(tn.as_ref()) || kw_norm.contains(tn.as_ref())
            });
            if all_ok {
                let mut score = 600u32;
                let jn = normalize_search_text(&joined_terms);
                if title_norm == jn {
                    score += 500;
                } else if title_norm.starts_with(jn.as_ref()) {
                    score += 300;
                } else if title_norm.contains(jn.as_ref()) {
                    score += 180;
                }
                if item.kind == CatalogKind::BlinkCommand {
                    score += 50;
                }
                cat_matches.push((item.clone(), score));
            }
        }
        cat_matches.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.title.cmp(&b.0.title)));
        let cap = if req.scope == SearchScope::Settings
            || req.scope == SearchScope::Apps
            || pq.command_only
            || pq.setting_only
        {
            200
        } else {
            6
        };
        for (item, _score) in cat_matches.into_iter().take(cap) {
            hits.push(SearchHit::Catalog { item });
        }
    }

    if pq.command_only || pq.setting_only || req.scope == SearchScope::Settings {
        let total = hits.len();
        return SearchResponse {
            generation: req.generation,
            hits,
            total_matches: total,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            doc_snippets: HashMap::new(),
        };
    }

    // 3. Zero-Allocation Parallel Scan across flat-arena IndexStore (ultra-low RAM + L2-cache fast!)
    let store = &req.store;
    let entries = store.entries();
    let compiled_regex = pq
        .regex_pattern
        .as_deref()
        .and_then(|p| Regex::new(&format!("(?i){}", p)).ok());

    let drive_prefix_lower = req.drive_filter.as_ref().map(|d| d.to_lowercase());
    let has_wildcards = pq.terms.iter().any(|t| t.contains('*') || t.contains('?'));

    // Precompute normalized + separator-stripped terms for smart matching ("blink find" -> "BlinkFind", "ابراهيم" -> "إبراهيم")
    let compact_query = |s: &str| -> String {
        normalize_search_text(s)
            .chars()
            .filter(|c| !matches!(c, ' ' | '_' | '-' | '.' | '(' | ')' | '[' | ']'))
            .collect()
    };
    let joined_lower = joined_terms.to_lowercase();
    let terms_norm: Vec<String> = pq
        .terms
        .iter()
        .map(|t| normalize_search_text(t).into_owned())
        .collect();
    let joined_compact = if pq.terms.len() >= 2 {
        let jc = compact_query(&joined_terms);
        if jc.len() >= 3 { Some(jc) } else { None }
    } else {
        None
    };

    // Known extension tokens boost literal extension matches (e.g. searching `pdf` puts `.pdf` files first
    // while still matching `pdf_guide.png`!).
    let ext_boost_term: Option<&str> = if pq.terms.len() == 1 {
        let t0 = pq.terms[0].as_str();
        match t0 {
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "epub"
            | "png" | "jpg" | "jpeg" | "webp" | "svg" | "gif" | "psd" | "mp4" | "mkv" | "mov"
            | "avi" | "mp3" | "wav" | "flac" | "zip" | "rar" | "7z" | "exe" | "msi" | "rs"
            | "py" | "js" | "ts" | "html" | "css" | "json" | "sql" => Some(t0),
            _ => None,
        }
    } else {
        None
    };

    // Precompute matching directory bitset AND per-term folder matches ONCE across compact dir_spans
    let need_dir_mask = drive_prefix_lower.is_some()
        || !pq.path_filters.is_empty()
        || !pq.excludes.is_empty();
    let dir_mask: Option<Vec<bool>> = if need_dir_mask {
        Some(
            (0..store.dir_spans().len())
                .into_par_iter()
                .map(|di| {
                    let dir = store.dir_at(di);
                    if let Some(ref drv) = drive_prefix_lower {
                        if !starts_with_ignore_case(dir, drv) {
                            return false;
                        }
                    }
                    if !pq.path_filters.is_empty()
                        && !pq.path_filters.iter().all(|pf| contains_ignore_case(dir, pf))
                    {
                        return false;
                    }
                    if !pq.excludes.is_empty()
                        && pq.excludes.iter().any(|ex| contains_ignore_case(dir, ex))
                    {
                        return false;
                    }
                    true
                })
                .collect(),
        )
    } else {
        None
    };

    // Precompute which directories contain each term (only for multi-word or non-extension queries).
    let dir_term_bits: Option<Vec<u32>> = if !terms_norm.is_empty()
        && terms_norm.len() <= 32
        && ext_boost_term.is_none()
        && !has_wildcards
        && compiled_regex.is_none()
    {
        Some(
            (0..store.dir_spans().len())
                .into_par_iter()
                .map(|di| {
                    let dir = store.dir_at(di);
                    let mut mask = 0u32;
                    for (ti, t) in terms_norm.iter().enumerate() {
                        if contains_ignore_case(dir, t) {
                            mask |= 1u32 << ti;
                        }
                    }
                    mask
                })
                .collect(),
        )
    } else {
        None
    };

    // Fast Pass 1: Zero-allocation smart scan (exact + Arabic-normalized + separator-insensitive + folder-context)!
    let mut matched: Vec<(usize, u32)> = entries
        .par_iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            if (idx & 4095) == 0 && current_gen.load(Ordering::Relaxed) != req.generation {
                return None;
            }
            let kind = e.kind();
            let is_dir = e.is_dir();
            if !req.scope.matches_file_kind(kind) {
                return None;
            }
            if let Some(ref mask) = dir_mask {
                if !mask.get(e.dir_idx as usize).copied().unwrap_or(false) {
                    return None;
                }
            }
            if !pq.exts.is_empty() {
                let ext = store.ext_of(e);
                if !pq.exts.iter().any(|x| eq_ignore_case(ext, x)) {
                    return None;
                }
            }
            if !pq.types.is_empty() && !pq.types.contains(&kind) {
                return None;
            }
            if let Some(min) = pq.size_min {
                if is_dir || e.size < min {
                    return None;
                }
            }
            if let Some(max) = pq.size_max {
                if is_dir || e.size > max {
                    return None;
                }
            }
            if let Some(after) = pq.modified_after {
                if e.modified < after {
                    return None;
                }
            }
            let name = store.name_of(e);
            if !pq.excludes.is_empty()
                && pq.excludes.iter().any(|ex| contains_ignore_case(name, ex))
            {
                return None;
            }

            let ext_str = store.ext_of(e);
            let score: u32 = if let Some(ref re) = compiled_regex {
                if re.is_match(name) {
                    500
                } else {
                    return None;
                }
            } else if pq.terms.is_empty() {
                if name.starts_with('.') {
                    return None;
                }
                100
            } else if has_wildcards {
                let nl = normalize_search_text(name);
                if terms_norm.iter().all(|t| wildcard_matches(t, nl.as_ref())) {
                    500
                } else {
                    return None;
                }
            } else {
                // Check every term against filename first, then parent folder path bitmask
                let d_bits = dir_term_bits
                    .as_ref()
                    .and_then(|v| v.get(e.dir_idx as usize).copied())
                    .unwrap_or(0);
                let mut name_hits = 0usize;
                let mut all_matched = true;
                for (ti, t) in terms_norm.iter().enumerate() {
                    if contains_ignore_case(name, t) {
                        name_hits += 1;
                    } else if ti < 32 && (d_bits & (1u32 << ti)) != 0 {
                        // Matched via parent folder name!
                    } else {
                        all_matched = false;
                        break;
                    }
                }

                // Fallback: separator-insensitive match ("blink find" matches "BlinkFind", "my report" matches "my_report.pdf")
                let mut compact_hit = false;
                if !all_matched {
                    if let Some(ref jc) = joined_compact {
                        if name.len() >= jc.len()
                            && name.bytes().any(|b| {
                                matches!(b, b' ' | b'_' | b'-' | b'.') || b.is_ascii_uppercase()
                            })
                            && compact_query(name).contains(jc.as_str())
                        {
                            all_matched = true;
                            compact_hit = true;
                        }
                    }
                }
                if !all_matched {
                    return None;
                }

                let stem = if e.ext_len > 0 && name.len() > (e.ext_len as usize + 1) {
                    &name[..name.len() - (e.ext_len as usize + 1)]
                } else {
                    name
                };

                // Filename hits strongly outrank folder-only matches!
                let mut s = if name_hits == terms_norm.len() || compact_hit {
                    620u32
                } else if name_hits > 0 {
                    380u32 + (name_hits as u32) * 50
                } else {
                    // Folder-only match (useful when searching by project/folder name!)
                    220u32
                };

                if eq_ignore_case(name, &joined_terms) {
                    s += 900;
                } else if eq_ignore_case(stem, &joined_terms) {
                    s += 800;
                } else if starts_with_ignore_case(name, &joined_terms) {
                    s += 420;
                } else if compact_hit {
                    s += 320;
                } else if name_hits > 0 && contains_ignore_case(name, &joined_lower) {
                    let mut boundary = false;
                    if joined_lower.is_ascii() && name.is_ascii() {
                        let nb = joined_lower.as_bytes();
                        let hb = name.as_bytes();
                        if !nb.is_empty() && nb.len() <= hb.len() {
                            for i in 0..=(hb.len() - nb.len()) {
                                if hb[i].to_ascii_lowercase() == nb[0]
                                    && hb[i..i + nb.len()]
                                        .iter()
                                        .zip(nb.iter())
                                        .all(|(a, b)| a.to_ascii_lowercase() == *b)
                                {
                                    boundary = i == 0
                                        || matches!(
                                            hb[i - 1],
                                            b' ' | b'_' | b'-' | b'.' | b'(' | b'[' | b'/'
                                        );
                                    break;
                                }
                            }
                        }
                    } else if let Some(pos) = name.to_lowercase().find(&joined_lower) {
                        boundary = pos == 0
                            || name[..pos]
                                .chars()
                                .last()
                                .map(|prev| matches!(prev, ' ' | '_' | '-' | '.' | '(' | '[' | '/'))
                                .unwrap_or(false);
                    }
                    s += if boundary { 260 } else { 140 };
                }

                // Strong boost when user types an extension directly (e.g. `pdf` puts `.pdf` documents on top!)
                if let Some(ext_want) = ext_boost_term {
                    if eq_ignore_case(ext_str, ext_want) {
                        s += 650;
                    }
                }

                // Prefer shorter, cleaner filenames
                s += 48u32.saturating_sub(name.len() as u32);

                // Smooth recency boost
                let age_secs = now_unix.saturating_sub(e.modified);
                if age_secs < 7 * 86_400 {
                    s += 95;
                } else if age_secs < 30 * 86_400 {
                    s += 60;
                } else if age_secs < 365 * 86_400 {
                    s += 28;
                }

                // Smart intent-aware relevance: real user media/docs/apps strongly outrank tiny 1-2 KB code/config scraps
                // (unless the user explicitly filtered `type:code`, `scope == Code`, or typed a code extension!).
                let explicit_code_intent = req.scope == SearchScope::Code
                    || pq.types.contains(&FileKind::Code)
                    || matches!(
                        ext_boost_term,
                        Some("rs" | "py" | "js" | "ts" | "html" | "css" | "json" | "sql" | "toml" | "yaml")
                    );

                if !explicit_code_intent {
                    match kind {
                        FileKind::Video => {
                            s += 240;
                            if e.size >= 100 * 1024 * 1024 {
                                s += 260;
                            } else if e.size >= 10 * 1024 * 1024 {
                                s += 190;
                            } else if e.size >= 1024 * 1024 {
                                s += 120;
                            }
                        }
                        FileKind::Document => {
                            s += 190;
                            if e.size >= 100 * 1024 {
                                s += 80;
                            } else if e.size >= 10 * 1024 {
                                s += 45;
                            }
                        }
                        FileKind::Executable => {
                            s += 170;
                        }
                        FileKind::Audio => {
                            s += 160;
                            if e.size >= 1024 * 1024 {
                                s += 90;
                            } else if e.size >= 200 * 1024 {
                                s += 45;
                            }
                        }
                        FileKind::Image => {
                            if e.size >= 50 * 1024 {
                                s += 180;
                            } else if e.size >= 10 * 1024 {
                                s += 110;
                            } else {
                                // Tiny <= 10 KB icons/sprites
                                s = s.saturating_sub(210);
                            }
                        }
                        FileKind::Archive => {
                            s += 130;
                            if e.size >= 5 * 1024 * 1024 {
                                s += 100;
                            } else if e.size >= 500 * 1024 {
                                s += 55;
                            }
                        }
                        FileKind::Folder => {
                            s += 75;
                        }
                        FileKind::Code | FileKind::Other => {
                            if e.size <= 4 * 1024 {
                                s = s.saturating_sub(280);
                            } else if e.size <= 16 * 1024 {
                                s = s.saturating_sub(150);
                            }
                        }
                    }
                }

                // User-folder boost vs developer/cache/system noise penalty (keeps everything indexed & searchable!)
                let dir_l = store.dir_of(e);
                if contains_ignore_case(dir_l, "\\downloads\\")
                    || contains_ignore_case(dir_l, "\\desktop\\")
                    || contains_ignore_case(dir_l, "\\documents\\")
                    || contains_ignore_case(dir_l, "\\pictures\\")
                    || contains_ignore_case(dir_l, "\\videos\\")
                    || contains_ignore_case(dir_l, "\\music\\")
                    || contains_ignore_case(dir_l, "\\downloads")
                    || contains_ignore_case(dir_l, "\\videos")
                {
                    s += 130;
                }
                if contains_ignore_case(dir_l, "\\cache")
                    || contains_ignore_case(dir_l, "\\.antigravity\\extensions")
                    || contains_ignore_case(dir_l, "\\__pycache__")
                    || contains_ignore_case(dir_l, "\\site-packages\\")
                    || contains_ignore_case(dir_l, "\\.cargo\\")
                    || contains_ignore_case(dir_l, "\\node_modules\\")
                    || contains_ignore_case(dir_l, "\\target\\")
                    || contains_ignore_case(dir_l, "\\.git\\")
                    || contains_ignore_case(dir_l, "\\drawable-")
                    || contains_ignore_case(dir_l, "\\res\\drawable")
                    || contains_ignore_case(dir_l, "\\windows\\")
                    || contains_ignore_case(dir_l, "\\temp\\")
                {
                    s = s.saturating_sub(360);
                }
                s
            };

            if let Some(ref needle) = pq.content_filter {
                if is_dir || e.size > 16 * 1024 * 1024 {
                    return None;
                }
                let needle_norm = normalize_search_text(needle);
                if !file_contains_query(&store.full_path(e), needle_norm.as_ref()) {
                    return None;
                }
            }

            Some((idx, score))
        })
        .collect();

    // Pass 2: Conditional Nucleo SIMD Fuzzy Fallback when exact matches are scarce (< 40)
    if matched.len() < 40
        && joined_terms.len() >= 2
        && !has_wildcards
        && compiled_regex.is_none()
        && pq.content_filter.is_none()
        && current_gen.load(Ordering::Relaxed) == req.generation
    {
        let pat = Pattern::parse(&joined_terms, CaseMatching::Ignore, Normalization::Smart);
        let existing: std::collections::HashSet<usize> = matched.iter().map(|m| m.0).collect();
        let fuzzy_hits: Vec<(usize, u32)> = entries
            .par_iter()
            .enumerate()
            .map_init(
                || (Matcher::new(NucleoConfig::DEFAULT), Vec::<char>::new()),
                |(matcher, buf), (idx, e)| -> Option<(usize, u32)> {
                    if (idx & 4095) == 0 && current_gen.load(Ordering::Relaxed) != req.generation {
                        return None;
                    }
                    let kind = e.kind();
                    if existing.contains(&idx) || !req.scope.matches_file_kind(kind) {
                        return None;
                    }
                    if let Some(ref mask) = dir_mask {
                        if !mask.get(e.dir_idx as usize).copied().unwrap_or(false) {
                            return None;
                        }
                    }
                    if !pq.exts.is_empty() {
                        let ext = store.ext_of(e);
                        if !pq.exts.iter().any(|x| eq_ignore_case(ext, x)) {
                            return None;
                        }
                    }
                    if !pq.types.is_empty() && !pq.types.contains(&kind) {
                        return None;
                    }
                    buf.clear();
                    let hay = Utf32Str::new(store.name_of(e), buf);
                    match pat.score(hay, matcher) {
                        Some(fs) if fs >= 55 => Some((idx, fs)),
                        _ => None,
                    }
                },
            )
            .filter_map(|x| x)
            .collect();
        matched.extend(fuzzy_hits);
    }

    // Phase 1 & 2: Local bilingual AR<->EN concept/synonym matching + offline document content search!
    let mut doc_snippets: HashMap<usize, String> = HashMap::new();
    let term_synonyms: Vec<Vec<&'static str>> = if !terms_norm.is_empty()
        && !has_wildcards
        && compiled_regex.is_none()
        && ext_boost_term.is_none()
    {
        terms_norm.iter().map(|t| expand_term_synonyms(t)).collect()
    } else {
        Vec::new()
    };
    let has_any_synonym = term_synonyms.iter().any(|v| !v.is_empty());

    // Phase 1: Bilingual concept/synonym fallback across filenames when exact matches are sparse
    if has_any_synonym
        && matched.len() < 400
        && current_gen.load(Ordering::Relaxed) == req.generation
    {
        let existing: std::collections::HashSet<usize> = matched.iter().map(|x| x.0).collect();
        let syn_hits: Vec<(usize, u32)> = entries
            .par_iter()
            .enumerate()
            .filter_map(|(idx, e)| {
                if (idx & 8191) == 0 && current_gen.load(Ordering::Relaxed) != req.generation {
                    return None;
                }
                if existing.contains(&idx) {
                    return None;
                }
                let kind = e.kind();
                if !req.scope.matches_file_kind(kind) {
                    return None;
                }
                if let Some(ref mask) = dir_mask {
                    if !mask.get(e.dir_idx as usize).copied().unwrap_or(false) {
                        return None;
                    }
                }
                if !pq.exts.is_empty() {
                    let ext = store.ext_of(e);
                    if !pq.exts.iter().any(|x| eq_ignore_case(ext, x)) {
                        return None;
                    }
                }
                if !pq.types.is_empty() && !pq.types.contains(&kind) {
                    return None;
                }
                if let Some(min) = pq.size_min {
                    if e.is_dir() || e.size < min {
                        return None;
                    }
                }
                if let Some(max) = pq.size_max {
                    if e.is_dir() || e.size > max {
                        return None;
                    }
                }
                if let Some(after) = pq.modified_after {
                    if e.modified < after {
                        return None;
                    }
                }
                let name_norm = normalize_search_text(store.name_of(e));
                let mut ok = true;
                for (ti, t) in terms_norm.iter().enumerate() {
                    if name_norm.contains(t.as_str()) {
                        continue;
                    }
                    if let Some(syns) = term_synonyms.get(ti) {
                        if !syns.is_empty() && first_concept_match(&name_norm, syns).is_some() {
                            continue;
                        }
                    }
                    ok = false;
                    break;
                }
                if !ok {
                    return None;
                }
                let mut s = 340u32;
                if matches!(
                    kind,
                    FileKind::Document | FileKind::Video | FileKind::Image | FileKind::Audio
                ) && e.size >= 4096
                {
                    s += 120;
                }
                Some((idx, s))
            })
            .collect();
        matched.extend(syn_hits);
    }

    // Phase 2: Local offline document body/description search (Documents, Desktop, Downloads, custom roots)
    if req.semantic_index.len() > 0
        && !terms_norm.is_empty()
        && !has_wildcards
        && compiled_regex.is_none()
        && pq.content_filter.is_none()
        && current_gen.load(Ordering::Relaxed) == req.generation
    {
        let doc_hits = req.semantic_index.search(&terms_norm, &term_synonyms);
        if !doc_hits.is_empty() {
            let existing: std::collections::HashSet<usize> = matched.iter().map(|x| x.0).collect();
            let hit_dirs: std::collections::HashSet<String> = doc_hits
                .keys()
                .filter_map(|p| {
                    p.rfind('\\').map(|i| {
                        if i == 2 {
                            p[..3].to_string()
                        } else {
                            p[..i].to_string()
                        }
                    })
                })
                .collect();
            let hit_dir_mask: Vec<bool> = (0..store.dir_spans().len())
                .map(|di| hit_dirs.contains(&store.dir_at(di).to_lowercase()))
                .collect();

            for (idx, e) in entries.iter().enumerate() {
                if !hit_dir_mask.get(e.dir_idx as usize).copied().unwrap_or(false) {
                    continue;
                }
                if e.is_dir() {
                    continue;
                }
                let full_lower = store.full_path(e).to_lowercase();
                if let Some((doc_score, snippet)) = doc_hits.get(&full_lower) {
                    doc_snippets.insert(idx, snippet.clone());
                    if !existing.contains(&idx) {
                        let kind = e.kind();
                        if !req.scope.matches_file_kind(kind) {
                            continue;
                        }
                        if let Some(ref mask) = dir_mask {
                            if !mask.get(e.dir_idx as usize).copied().unwrap_or(false) {
                                continue;
                            }
                        }
                        if !pq.exts.is_empty() {
                            let ext = store.ext_of(e);
                            if !pq.exts.iter().any(|x| eq_ignore_case(ext, x)) {
                                continue;
                            }
                        }
                        if !pq.types.is_empty() && !pq.types.contains(&kind) {
                            continue;
                        }
                        matched.push((idx, 360 + *doc_score));
                    }
                }
            }
        }
    }

    let total_file_matches = matched.len();

    // 4. O(N) Partial Top-K Selection + Parallel Sort of only visible cap
    let desc = req.sort_desc;
    let limit = req.max_results.min(matched.len());
    let cmp_hits = |a: &(usize, u32), b: &(usize, u32)| -> std::cmp::Ordering {
        match req.sort_field {
            SortField::Relevance => {
                if pq.terms.is_empty() && compiled_regex.is_none() {
                    entries[b.0]
                        .modified
                        .cmp(&entries[a.0].modified)
                        .then_with(|| {
                            cmp_ignore_case(store.name_of(&entries[a.0]), store.name_of(&entries[b.0]))
                        })
                } else {
                    let ord = b
                        .1
                        .cmp(&a.1)
                        .then_with(|| entries[b.0].modified.cmp(&entries[a.0].modified));
                    if desc { ord } else { ord.reverse() }
                }
            }
            SortField::Recent => {
                let ord = entries[a.0].modified.cmp(&entries[b.0].modified);
                if desc { ord.reverse() } else { ord }
            }
            SortField::Size => {
                let ord = entries[a.0].size.cmp(&entries[b.0].size);
                if desc { ord.reverse() } else { ord }
            }
            SortField::Name => {
                let ord =
                    cmp_ignore_case(store.name_of(&entries[a.0]), store.name_of(&entries[b.0]));
                if desc { ord.reverse() } else { ord }
            }
            SortField::Type => {
                // Smart category grouping order: Folders, Apps, Images, Videos, Audio, Docs, Code, Archives, Other.
                let rank = |k: FileKind| -> u8 {
                    match k {
                        FileKind::Executable => 0,
                        FileKind::Folder => 1,
                        FileKind::Image => 2,
                        FileKind::Video => 3,
                        FileKind::Audio => 4,
                        FileKind::Document => 5,
                        FileKind::Code => 6,
                        FileKind::Archive => 7,
                        FileKind::Other => 8,
                    }
                };
                let ra = rank(entries[a.0].kind());
                let rb = rank(entries[b.0].kind());
                let ord = ra
                    .cmp(&rb)
                    .then_with(|| cmp_ignore_case(store.ext_of(&entries[a.0]), store.ext_of(&entries[b.0])))
                    .then_with(|| cmp_ignore_case(store.name_of(&entries[a.0]), store.name_of(&entries[b.0])));
                if desc { ord } else { ord.reverse() }
            }
        }
    };

    if limit > 0 && limit < matched.len() {
        matched.select_nth_unstable_by(limit, cmp_hits);
        matched.truncate(limit);
    }
    matched.par_sort_unstable_by(cmp_hits);

    let catalog_count = hits.len();
    for (idx, _score) in matched {
        hits.push(SearchHit::File { idx });
    }

    SearchResponse {
        generation: req.generation,
        hits,
        total_matches: total_file_matches + catalog_count,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        doc_snippets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_structured_query() {
        let pq = parse_query("ext:mp4,mkv size:>10mb dm:today !temp 4k", false);
        assert_eq!(pq.exts, vec!["mp4", "mkv"]);
        assert_eq!(pq.size_min, Some(10 * 1024 * 1024));
        assert!(pq.modified_after.is_some());
        assert_eq!(pq.excludes, vec!["temp"]);
        assert_eq!(pq.terms, vec!["4k"]);
    }

    #[test]
    fn test_calculator() {
        assert_eq!(
            evaluate_calculator("= 1920 * 1080"),
            Some(("1920 * 1080".into(), "2073600".into()))
        );
        assert_eq!(
            evaluate_calculator("(10 + 5) / 3"),
            Some(("(10 + 5) / 3".into(), "5".into()))
        );
        assert_eq!(
            evaluate_calculator("=1024mb to gb"),
            Some(("1024 MB".into(), "1 GB".into()))
        );
        assert_eq!(
            evaluate_calculator("0c to f"),
            Some(("0 °C".into(), "32 °F".into()))
        );
        assert_eq!(
            evaluate_calculator("254mm الى inch"),
            Some(("254 mm".into(), "10 in".into()))
        );
        assert_eq!(evaluate_calculator("hello world"), None);
    }

    #[test]
    fn test_wildcard() {
        assert!(wildcard_matches("report_202?.*", "report_2026.pdf"));
        assert!(!wildcard_matches("report_202?.*", "report_20266.pdf"));
    }

    #[test]
    fn test_arabic_and_english_intent_parsing() {
        let pq_ar = parse_query("ابحث عن فيديوهات كبيرة اليوم", false);
        assert!(pq_ar.types.contains(&FileKind::Video));
        assert_eq!(pq_ar.size_min, Some(50 * 1024 * 1024));
        assert!(pq_ar.modified_after.is_some());
        assert!(pq_ar.terms.is_empty());

        let pq_en = parse_query("find my big photos", false);
        assert!(pq_en.types.contains(&FileKind::Image));
        assert_eq!(pq_en.size_min, Some(50 * 1024 * 1024));
        assert!(pq_en.terms.is_empty());

        // Regression: "small light" or "big data" MUST keep words literal instead of hiding files!
        let pq_lit = parse_query("small light", false);
        assert_eq!(pq_lit.size_max, None);
        assert_eq!(pq_lit.terms, vec!["small", "light"]);
    }

    #[test]
    fn test_smart_search_folder_separator_arabic_and_ext_boost() {
        let mut store = IndexStore::default();
        let mut lk = std::collections::HashMap::new();
        let d_proj = store.intern_dir(r"D:\Talabia\Brand", &mut lk);
        let d_icon = store.intern_dir(r"C:\Users\me\.antigravity\extensions\icons", &mut lk);
        let d_docs = store.intern_dir(r"C:\Users\me\Documents", &mut lk);

        store.push_raw("logo.png", d_proj, 20_000, 1_700_000_000, false);
        store.push_raw("BlinkFind.exe", d_docs, 8_000_000, 1_700_000_000, false);
        store.push_raw("إبراهيم.pdf", d_docs, 500_000, 1_700_000_000, false);
        store.push_raw("picture_as_pdf.png", d_icon, 500, 1_700_000_000, false);
        store.push_raw("contract.pdf", d_docs, 120_000, 1_700_000_000, false);

        let arc_store = Arc::new(store);
        let catalog = Arc::new(Vec::new());
        let cur_gen = AtomicU64::new(1);

        let run = |q: &str| {
            execute_search(
                &SearchRequest {
                    generation: 1,
                    raw_query: q.into(),
                    scope: SearchScope::All,
                    drive_filter: None,
                    sort_field: SortField::Relevance,
                    sort_desc: true,
                    regex_mode: false,
                    include_system: false,
                    enable_calculator: false,
                    max_results: 20,
                    store: arc_store.clone(),
                    catalog: catalog.clone(),
                    semantic_index: Arc::new(SemanticIndex::default()),
                },
                &cur_gen,
            )
        };

        // 1. Folder + filename match
        let r1 = run("talabia logo");
        assert_eq!(r1.total_matches, 1);

        // 2. Separator-insensitive match
        let r2 = run("blink find");
        assert_eq!(r2.total_matches, 1);

        // 3. Arabic hamza normalization
        let r3 = run("ابراهيم");
        assert_eq!(r3.total_matches, 1);

        // 4. `pdf` ranks real .pdf above `picture_as_pdf.png` icon
        let r4 = run("pdf");
        let first_name = match r4.hits.first() {
            Some(SearchHit::File { idx }) => arc_store.name_of(&arc_store.entries()[*idx]),
            _ => "",
        };
        assert!(first_name.ends_with(".pdf"), "expected .pdf first, got {}", first_name);
    }

    #[test]
    fn test_video_outranks_tiny_code_file() {
        let mut store = IndexStore::default();
        let mut lk = std::collections::HashMap::new();
        let d_code = store.intern_dir(r"M:\project\crates\demo\src", &mut lk);
        let d_vid = store.intern_dir(r"E:\Videos", &mut lk);

        store.push_raw("sunset_config.rs", d_code, 1_500, 1_750_000_000, false);
        store.push_raw("sunset_clip.mp4", d_vid, 45 * 1024 * 1024, 1_740_000_000, false);

        let arc_store = Arc::new(store);
        let catalog = Arc::new(Vec::new());
        let cur_gen = AtomicU64::new(1);
        let res = execute_search(
            &SearchRequest {
                generation: 1,
                raw_query: "sunset".into(),
                scope: SearchScope::All,
                drive_filter: None,
                sort_field: SortField::Relevance,
                sort_desc: true,
                regex_mode: false,
                include_system: false,
                enable_calculator: false,
                max_results: 10,
                store: arc_store.clone(),
                catalog,
                semantic_index: Arc::new(SemanticIndex::default()),
            },
            &cur_gen,
        );
        let first = match res.hits.first() {
            Some(SearchHit::File { idx }) => arc_store.name_of(&arc_store.entries()[*idx]),
            _ => "",
        };
        assert_eq!(first, "sunset_clip.mp4");
    }
}
