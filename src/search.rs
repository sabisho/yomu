//! Case-insensitive library search helpers, independent of gpui.

use std::cell::OnceCell;
use std::path::Path;

/// Pre-parsed search query that folds Unicode characters once per search instead of per book.
pub enum PreparedQuery<'a> {
    Empty,
    Ascii {
        bytes: &'a [u8],
        chars: OnceCell<Vec<char>>,
    },
    Unicode(Vec<char>),
}

impl<'a> PreparedQuery<'a> {
    /// Prepare a query string for repeated matching across many books.
    pub fn new(query: &'a str) -> Self {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            Self::Empty
        } else if trimmed.is_ascii() {
            Self::Ascii {
                bytes: trimmed.as_bytes(),
                chars: OnceCell::new(),
            }
        } else {
            let chars: Vec<char> = trimmed.chars().flat_map(|c| c.to_lowercase()).collect();
            if chars.is_empty() {
                Self::Empty
            } else {
                Self::Unicode(chars)
            }
        }
    }

    /// Case-insensitive substring check against `haystack`.
    pub fn contains_ignore_case(&self, haystack: &str) -> bool {
        match self {
            Self::Empty => true,
            Self::Ascii { bytes: n, chars } => {
                if haystack.is_ascii() {
                    if haystack.len() < n.len() {
                        return false;
                    }
                    return haystack
                        .as_bytes()
                        .windows(n.len())
                        .any(|w| w.iter().zip(*n).all(|(a, b)| a.eq_ignore_ascii_case(b)));
                }
                let needle_chars = chars.get_or_init(|| {
                    n.iter()
                        .map(|&b| (b as char).to_ascii_lowercase())
                        .collect()
                });
                stream_contains_chars(haystack, needle_chars)
            }
            Self::Unicode(needle_chars) => stream_contains_chars(haystack, needle_chars),
        }
    }

    /// Match this prepared query against a book's display title, source path, or assigned series.
    pub fn matches(&self, title: &str, path: &Path, series: Option<&str>) -> bool {
        if matches!(self, Self::Empty) {
            return true;
        }
        if self.contains_ignore_case(title) {
            return true;
        }
        if let Some(s) = series
            && self.contains_ignore_case(s)
        {
            return true;
        }
        if let Some(p) = path.to_str() {
            self.contains_ignore_case(p)
        } else {
            self.contains_ignore_case(&path.to_string_lossy())
        }
    }
}

fn stream_contains_chars(haystack: &str, needle: &[char]) -> bool {
    let n = needle.len();
    if n == 0 {
        return true;
    }
    if n <= 64 {
        let mut ring = ['\0'; 64];
        let mut count = 0usize;
        for ch in haystack.chars().flat_map(|c| c.to_lowercase()) {
            ring[count % n] = ch;
            count += 1;
            if count >= n {
                let start = count % n;
                let mut matched = true;
                for (i, &nc) in needle.iter().enumerate() {
                    if ring[(start + i) % n] != nc {
                        matched = false;
                        break;
                    }
                }
                if matched {
                    return true;
                }
            }
        }
        false
    } else {
        let haystack_chars: Vec<char> = haystack.chars().flat_map(|c| c.to_lowercase()).collect();
        if haystack_chars.len() < n {
            return false;
        }
        haystack_chars.windows(n).any(|w| w == needle)
    }
}

/// Case-insensitive substring match with zero heap allocations on the common paths.
pub fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.is_ascii() {
        PreparedQuery::Ascii {
            bytes: needle.as_bytes(),
            chars: OnceCell::new(),
        }
        .contains_ignore_case(haystack)
    } else {
        let needle_chars: Vec<char> = needle.chars().flat_map(|c| c.to_lowercase()).collect();
        if needle_chars.is_empty() {
            return true;
        }
        PreparedQuery::Unicode(needle_chars).contains_ignore_case(haystack)
    }
}

/// Match a query against a book's display title, source path, or assigned series.
///
/// An empty or whitespace-only query matches every book. Matching is substring based and
/// case-insensitive; the stored title and path are never modified.
pub fn matches(title: &str, path: &Path, series: Option<&str>, query: &str) -> bool {
    PreparedQuery::new(query).matches(title, path, series)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_empty_or_whitespace_query() {
        let path = Path::new("/comics/naruto.cbz");
        assert!(matches("Naruto Vol. 1", path, None, ""));
        assert!(matches("Naruto Vol. 1", path, None, "   "));
    }

    #[test]
    fn matches_case_insensitively_on_title() {
        let path = Path::new("/comics/naruto.cbz");
        assert!(matches("Naruto Vol. 1", path, None, "naruto"));
        assert!(matches("Naruto Vol. 1", path, None, "VOL"));
        assert!(matches("Naruto Vol. 1", path, None, "1"));
        assert!(!matches("Naruto Vol. 1", path, None, "One Piece"));
    }

    #[test]
    fn matches_on_path_and_series() {
        let path = Path::new("/media/Manga/Bleach/ch01.cbz");
        assert!(matches("Chapter 1", path, Some("Bleach"), "bleach"));
        assert!(matches("Chapter 1", path, None, "manga"));
        assert!(matches("Chapter 1", path, None, "ch01"));
    }

    #[test]
    fn matches_unicode_case_folding_changing_byte_length() {
        // Kelvin sign U+212A (3 UTF-8 bytes) folds to 'k' (1 byte).
        assert!(contains_ignore_case("k", "\u{212A}"));
        assert!(contains_ignore_case("kelvin", "\u{212A}elvin"));
        assert!(contains_ignore_case("\u{212A}elvin", "kelvin"));

        // Turkish capital I with dot U+0130 (2 bytes) folds to "i\u{0307}" (3 bytes).
        assert!(contains_ignore_case("\u{0130}stanbul", "i\u{0307}stanbul"));
        assert!(contains_ignore_case("i\u{0307}stanbul", "\u{0130}stanbul"));

        // Capital sharp S U+1E9E (3 bytes) folds to 'ß' U+00DF (2 bytes).
        assert!(contains_ignore_case("ß", "\u{1E9E}"));
        assert!(contains_ignore_case("\u{1E9E}", "ß"));
    }

    #[test]
    fn prepared_query_handles_ascii_unicode_and_long_needles() {
        let path = Path::new("/manga/進撃の巨人/vol01.cbz");
        let pq_empty = PreparedQuery::new("   ");
        assert!(pq_empty.matches("進撃の巨人", path, None));

        let pq_ascii = PreparedQuery::new("VOL01");
        assert!(pq_ascii.matches("進撃の巨人", path, None));

        let pq_unicode = PreparedQuery::new("進撃");
        assert!(pq_unicode.matches("進撃の巨人", path, None));
        assert!(!pq_unicode.matches("Naruto", Path::new("/manga/naruto.cbz"), None));

        // Long (>64 char) Unicode needle exercises the non-ring-buffer fallback path.
        let long_needle = format!("{}ß", "a".repeat(70));
        let long_haystack = format!("prefix_{}\u{1E9E}_suffix", "A".repeat(70));
        let pq_long = PreparedQuery::new(&long_needle);
        assert!(pq_long.contains_ignore_case(&long_haystack));
        assert!(!pq_long.contains_ignore_case("short"));
    }
}
