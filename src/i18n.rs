use crate::config::AppLang;
use crate::index::FileKind;
use crate::query::{SearchScope, SortField};
use std::borrow::Cow;

/// Contextual Arabic Presentation Forms-B table: (isolated, final, initial, medial).
/// None for initial/medial indicates right-joining-only letters (ا أ إ آ د ذ ر ز و ؤ ة ى).
fn arabic_forms(c: char) -> Option<(char, char, Option<char>, Option<char>)> {
    Some(match c {
        '\u{0621}' => ('\u{FE80}', '\u{FE80}', None, None), // ء
        '\u{0622}' => ('\u{FE81}', '\u{FE82}', None, None), // آ
        '\u{0623}' => ('\u{FE83}', '\u{FE84}', None, None), // أ
        '\u{0624}' => ('\u{FE85}', '\u{FE86}', None, None), // ؤ
        '\u{0625}' => ('\u{FE87}', '\u{FE88}', None, None), // إ
        '\u{0626}' => ('\u{FE89}', '\u{FE8A}', Some('\u{FE8B}'), Some('\u{FE8C}')), // ئ
        '\u{0627}' => ('\u{FE8D}', '\u{FE8E}', None, None), // ا
        '\u{0628}' => ('\u{FE8F}', '\u{FE90}', Some('\u{FE91}'), Some('\u{FE92}')), // ب
        '\u{0629}' => ('\u{FE93}', '\u{FE94}', None, None), // ة
        '\u{062A}' => ('\u{FE95}', '\u{FE96}', Some('\u{FE97}'), Some('\u{FE98}')), // ت
        '\u{062B}' => ('\u{FE99}', '\u{FE9A}', Some('\u{FE9B}'), Some('\u{FE9C}')), // ث
        '\u{062C}' => ('\u{FE9D}', '\u{FE9E}', Some('\u{FE9F}'), Some('\u{FEA0}')), // ج
        '\u{062D}' => ('\u{FEA1}', '\u{FEA2}', Some('\u{FEA3}'), Some('\u{FEA4}')), // ح
        '\u{062E}' => ('\u{FEA5}', '\u{FEA6}', Some('\u{FEA7}'), Some('\u{FEA8}')), // خ
        '\u{062F}' => ('\u{FEA9}', '\u{FEAA}', None, None), // د
        '\u{0630}' => ('\u{FEAB}', '\u{FEAC}', None, None), // ذ
        '\u{0631}' => ('\u{FEAD}', '\u{FEAE}', None, None), // ر
        '\u{0632}' => ('\u{FEAF}', '\u{FEB0}', None, None), // ز
        '\u{0633}' => ('\u{FEB1}', '\u{FEB2}', Some('\u{FEB3}'), Some('\u{FEB4}')), // س
        '\u{0634}' => ('\u{FEB5}', '\u{FEB6}', Some('\u{FEB7}'), Some('\u{FEB8}')), // ش
        '\u{0635}' => ('\u{FEB9}', '\u{FEBA}', Some('\u{FEBB}'), Some('\u{FEBC}')), // ص
        '\u{0636}' => ('\u{FEBD}', '\u{FEBE}', Some('\u{FEBF}'), Some('\u{FEC0}')), // ض
        '\u{0637}' => ('\u{FEC1}', '\u{FEC2}', Some('\u{FEC3}'), Some('\u{FEC4}')), // ط
        '\u{0638}' => ('\u{FEC5}', '\u{FEC6}', Some('\u{FEC7}'), Some('\u{FEC8}')), // ظ
        '\u{0639}' => ('\u{FEC9}', '\u{FECA}', Some('\u{FECB}'), Some('\u{FECC}')), // ع
        '\u{063A}' => ('\u{FECD}', '\u{FECE}', Some('\u{FECF}'), Some('\u{FED0}')), // غ
        '\u{0640}' => ('\u{0640}', '\u{0640}', Some('\u{0640}'), Some('\u{0640}')), // ـ tatweel
        '\u{0641}' => ('\u{FED1}', '\u{FED2}', Some('\u{FED3}'), Some('\u{FED4}')), // ف
        '\u{0642}' => ('\u{FED5}', '\u{FED6}', Some('\u{FED7}'), Some('\u{FED8}')), // ق
        '\u{0643}' => ('\u{FED9}', '\u{FEDA}', Some('\u{FEDB}'), Some('\u{FEDC}')), // ك
        '\u{0644}' => ('\u{FEDD}', '\u{FEDE}', Some('\u{FEDF}'), Some('\u{FEE0}')), // ل
        '\u{0645}' => ('\u{FEE1}', '\u{FEE2}', Some('\u{FEE3}'), Some('\u{FEE4}')), // م
        '\u{0646}' => ('\u{FEE5}', '\u{FEE6}', Some('\u{FEE7}'), Some('\u{FEE8}')), // ن
        '\u{0647}' => ('\u{FEE9}', '\u{FEEA}', Some('\u{FEEB}'), Some('\u{FEEC}')), // ه
        '\u{0648}' => ('\u{FEED}', '\u{FEEE}', None, None), // و
        '\u{0649}' => ('\u{FEEF}', '\u{FEF0}', None, None), // ى
        '\u{064A}' => ('\u{FEF1}', '\u{FEF2}', Some('\u{FEF3}'), Some('\u{FEF4}')), // ي
        // Extended Persian/Kurdish/Iraqi forms often found in filenames
        '\u{067E}' => ('\u{FB56}', '\u{FB57}', Some('\u{FB58}'), Some('\u{FB59}')), // پ
        '\u{0686}' => ('\u{FB7A}', '\u{FB7B}', Some('\u{FB7C}'), Some('\u{FB7D}')), // چ
        '\u{0698}' => ('\u{FB8A}', '\u{FB8B}', None, None), // ژ
        '\u{06A9}' => ('\u{FB8E}', '\u{FB8F}', Some('\u{FB90}'), Some('\u{FB91}')), // ک
        '\u{06AF}' => ('\u{FB92}', '\u{FB93}', Some('\u{FB94}'), Some('\u{FB95}')), // گ
        '\u{06CC}' => ('\u{FBFC}', '\u{FBFD}', Some('\u{FBFE}'), Some('\u{FBFF}')), // ی
        _ => return None,
    })
}

#[inline]
fn is_arabic_diacritic(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}')
}

#[inline]
fn is_arabic_char(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

#[inline]
pub fn contains_arabic(s: &str) -> bool {
    !s.is_ascii() && s.chars().any(is_arabic_char)
}

#[inline]
fn connects_to_next(c: char) -> bool {
    arabic_forms(c).map(|(_, _, init, _)| init.is_some()).unwrap_or(false)
}

#[inline]
fn connects_to_prev(c: char) -> bool {
    c != '\u{0621}' && arabic_forms(c).is_some()
}

fn lam_alef_ligature(alef: char, prev_connects: bool) -> Option<char> {
    match (alef, prev_connects) {
        ('\u{0622}', false) => Some('\u{FEF5}'), // لآ isolated
        ('\u{0622}', true) => Some('\u{FEF6}'),  // لآ final
        ('\u{0623}', false) => Some('\u{FEF7}'), // لأ isolated
        ('\u{0623}', true) => Some('\u{FEF8}'),  // لأ final
        ('\u{0625}', false) => Some('\u{FEF9}'), // لإ isolated
        ('\u{0625}', true) => Some('\u{FEFA}'),  // لإ final
        ('\u{0627}', false) => Some('\u{FEFB}'), // لا isolated
        ('\u{0627}', true) => Some('\u{FEFC}'),  // لا final
        _ => None,
    }
}

fn mirror_bracket(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        _ => c,
    }
}

/// Normalizes Arabic text for forgiving search matching:
/// - Strips diacritics (تشكيل) and tatweel (`ـ`)
/// - Folds `أ / إ / آ / ٱ -> ا`, `ة -> ه`, `ى -> ي`, `ؤ -> و`, `ئ -> ي`, `ک -> ك`, `ی -> ي`
/// - Lowercases ASCII characters
pub fn normalize_search_text(s: &str) -> Cow<'_, str> {
    if s.is_ascii() {
        if s.bytes().any(|b| b.is_ascii_uppercase()) {
            return Cow::Owned(s.to_ascii_lowercase());
        }
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if is_arabic_diacritic(c) || c == '\u{0640}' {
            continue;
        }
        let mapped = match c {
            '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0671}' => '\u{0627}', // آ أ إ ٱ -> ا
            '\u{0629}' => '\u{0647}',                                       // ة -> ه
            '\u{0649}' => '\u{064A}',                                       // ى -> ي
            '\u{0624}' => '\u{0648}',                                       // ؤ -> و
            '\u{0626}' => '\u{064A}',                                       // ئ -> ي
            '\u{06A9}' => '\u{0643}',                                       // ک -> ك
            '\u{06CC}' => '\u{064A}',                                       // ی -> ي
            _ if c.is_ascii_uppercase() => c.to_ascii_lowercase(),
            _ => c,
        };
        out.push(mapped);
    }
    Cow::Owned(out)
}

/// Applies contextual Arabic shaping (joining + Lam-Alef ligatures) in logical order.
fn shape_arabic_logical(s: &str) -> Vec<char> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::with_capacity(chars.len());
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let c = chars[i];
        if is_arabic_diacritic(c) {
            out.push(c);
            i += 1;
            continue;
        }

        // Find nearest non-diacritic previous char
        let mut p = i;
        let mut prev_char = None;
        while p > 0 {
            p -= 1;
            if !is_arabic_diacritic(chars[p]) {
                prev_char = Some(chars[p]);
                break;
            }
        }
        let prev_conn = prev_char.map(connects_to_next).unwrap_or(false);

        // Check Lam-Alef ligature (ل + ا/أ/إ/آ)
        if c == '\u{0644}' {
            let mut n = i + 1;
            while n < len && is_arabic_diacritic(chars[n]) {
                n += 1;
            }
            if n < len {
                if let Some(lig) = lam_alef_ligature(chars[n], prev_conn) {
                    out.push(lig);
                    i = n + 1;
                    continue;
                }
            }
        }

        if let Some((iso, fin, init, med)) = arabic_forms(c) {
            // Find nearest non-diacritic next char
            let mut n = i + 1;
            let mut next_char = None;
            while n < len {
                if !is_arabic_diacritic(chars[n]) {
                    next_char = Some(chars[n]);
                    break;
                }
                n += 1;
            }
            let next_conn = next_char.map(connects_to_prev).unwrap_or(false) && init.is_some();

            let shaped = match (prev_conn, next_conn) {
                (true, true) => med.unwrap_or(fin),
                (true, false) => fin,
                (false, true) => init.unwrap_or(iso),
                (false, false) => iso,
            };
            out.push(shaped);
        } else {
            out.push(c);
        }
        i += 1;
    }

    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunKind {
    Rtl,
    Ltr,
    Neutral,
}

#[inline]
fn classify_char(c: char) -> RunKind {
    if is_arabic_char(c) {
        RunKind::Rtl
    } else if c.is_ascii_alphanumeric() || (c.is_alphabetic() && !is_arabic_char(c)) {
        RunKind::Ltr
    } else {
        RunKind::Neutral
    }
}

/// Shapes Arabic letters into connected Presentation Forms and reorders mixed RTL/LTR runs
/// visually so `egui` renders crisp, connected, properly ordered Arabic text!
/// Zero-allocation fast path for pure ASCII/English strings.
pub fn shape_rtl(s: &str) -> Cow<'_, str> {
    if s.is_ascii() || !s.chars().any(is_arabic_char) {
        return Cow::Borrowed(s);
    }

    let shaped = shape_arabic_logical(s);

    // Determine base paragraph direction: default to RTL whenever Arabic is present,
    // except for file paths starting with a drive letter or `~/` (e.g. `~/Desktop/ملف`).
    let is_path_like = s.starts_with("~/")
        || s.starts_with('/')
        || (s.len() >= 3 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':');
    let base_rtl = !is_path_like;

    // Group into directional runs (resolving neutral punctuation like '.' '/' ':' '+' '-' inside LTR tokens)
    let mut runs: Vec<(bool, Vec<char>)> = Vec::new();
    let n = shaped.len();
    let mut i = 0;

    while i < n {
        let k = classify_char(shaped[i]);
        let is_rtl_run = match k {
            RunKind::Rtl => true,
            RunKind::Ltr => false,
            RunKind::Neutral => {
                // Keep internal LTR separators (., /, \, :, +, -, _) attached to surrounding LTR tokens
                let prev_ltr = runs.last().map(|(rtl, _)| !*rtl).unwrap_or(false);
                let mut next_strong = RunKind::Neutral;
                let mut j = i + 1;
                while j < n {
                    let cj = classify_char(shaped[j]);
                    if cj != RunKind::Neutral {
                        next_strong = cj;
                        break;
                    }
                    j += 1;
                }
                if prev_ltr
                    && next_strong == RunKind::Ltr
                    && matches!(shaped[i], '.' | '/' | '\\' | ':' | '+' | '-' | '_' | ' ')
                {
                    false
                } else {
                    base_rtl
                }
            }
        };

        if let Some((last_rtl, buf)) = runs.last_mut() {
            if *last_rtl == is_rtl_run {
                buf.push(shaped[i]);
                i += 1;
                continue;
            }
        }
        runs.push((is_rtl_run, vec![shaped[i]]));
        i += 1;
    }

    let mut visual = String::with_capacity(s.len() + 16);
    if base_rtl {
        for (is_rtl, mut buf) in runs.into_iter().rev() {
            if is_rtl {
                buf.reverse();
                for ch in buf {
                    visual.push(mirror_bracket(ch));
                }
            } else {
                for ch in buf {
                    visual.push(ch);
                }
            }
        }
    } else {
        for (is_rtl, mut buf) in runs {
            if is_rtl {
                buf.reverse();
                for ch in buf {
                    visual.push(mirror_bracket(ch));
                }
            } else {
                for ch in buf {
                    visual.push(ch);
                }
            }
        }
    }

    Cow::Owned(visual)
}

/// Helper: picks Arabic or English string and shapes it for `egui` display.
#[inline]
pub fn t(lang: AppLang, ar: &'static str, en: &'static str) -> Cow<'static, str> {
    match lang {
        AppLang::Ar => shape_rtl(ar),
        AppLang::En => Cow::Borrowed(en),
    }
}

pub fn sort_label(lang: AppLang, field: SortField, is_light: bool) -> &'static str {
    match lang {
        AppLang::Ar => match field {
            SortField::Relevance => "الأفضل",
            SortField::Recent => "الأحدث",
            SortField::Size => "الحجم",
            SortField::Name => if is_light { "أ-ي" } else { "الاسم" },
            SortField::Type => "النوع",
        },
        AppLang::En => {
            if is_light {
                match field {
                    SortField::Name => "A-Z",
                    SortField::Recent => "New",
                    _ => field.label(),
                }
            } else {
                field.label()
            }
        }
    }
}

pub fn scope_label(lang: AppLang, scope: SearchScope) -> Cow<'static, str> {
    match lang {
        AppLang::En => Cow::Borrowed(scope.label()),
        AppLang::Ar => shape_rtl(match scope {
            SearchScope::All => "الكل",
            SearchScope::Files => "الملفات",
            SearchScope::Images => "الصور",
            SearchScope::Videos => "الفيديو",
            SearchScope::Audio => "الصوت",
            SearchScope::Docs => "المستندات",
            SearchScope::Code => "البرمجة",
            SearchScope::Archives => "الأرشيف",
            SearchScope::Folders => "المجلدات",
            SearchScope::Apps => "التطبيقات",
            SearchScope::Settings => "الإعدادات",
        }),
    }
}

pub fn kind_label(lang: AppLang, kind: FileKind) -> Cow<'static, str> {
    match lang {
        AppLang::En => Cow::Borrowed(kind.label()),
        AppLang::Ar => shape_rtl(match kind {
            FileKind::Folder => "مجلد",
            FileKind::Image => "صورة",
            FileKind::Video => "فيديو",
            FileKind::Audio => "صوت",
            FileKind::Document => "مستند",
            FileKind::Code => "برمجة",
            FileKind::Archive => "أرشيف",
            FileKind::Executable => "تطبيق",
            FileKind::Other => "ملف",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ascii_passthrough() {
        let out = shape_rtl("BlinkFind 1.0");
        assert!(matches!(out, Cow::Borrowed(_)));
        assert_eq!(out, "BlinkFind 1.0");
    }

    #[test]
    fn test_arabic_joining_and_lam_alef() {
        let out = shape_rtl("سلام");
        // Logical: س(init) + لا(final ligature) + م(iso) -> Visual reversed: م + لا + س
        let chars: Vec<char> = out.chars().collect();
        assert_eq!(chars.len(), 3);
        assert_eq!(chars[0], '\u{FEE1}'); // م isolated
        assert_eq!(chars[1], '\u{FEFC}'); // لا final ligature
        assert_eq!(chars[2], '\u{FEB3}'); // س initial
    }

    #[test]
    fn test_mixed_arabic_and_english_keeps_latin_ltr() {
        let out = shape_rtl("اضغط Enter للفتح");
        assert!(out.contains("Enter"));
    }

    #[test]
    fn test_arabic_search_normalization() {
        assert_eq!(normalize_search_text("إبراهيمٌ"), normalize_search_text("ابراهيم"));
        assert_eq!(normalize_search_text("مَدرسة"), normalize_search_text("مدرسه"));
        assert_eq!(normalize_search_text("مصطفى"), normalize_search_text("مصطفي"));
        assert_eq!(normalize_search_text("BlinkFind"), "blinkfind");
    }
}
