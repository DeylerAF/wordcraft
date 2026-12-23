//! Where a word may be hyphenated.
//!
//! The proofing ([`wordcraft_proof::hyphen`]) has rules of its own for some languages and gets
//! the patterns of the others from the Language data embedded in a build or from an installed
//! Language pack. Where it has nothing for a word, the hyphenation dictionary the system has for
//! the word's language is used: the `hyph_LL_RR.dic` files of the Hyphen library
//! (`/usr/share/hyphen`), which other word processors read too.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use wordcraft_proof::ProofLang;
use wordcraft_proof::hyphen::{Limits, Patterns, Source, hyphen_points_in, word_breaks_in};

/// Where the system keeps its hyphenation dictionaries.
const FOLDERS: [&str; 2] = ["/usr/share/hyphen", "/usr/local/share/hyphen"];
/// The largest dictionary read. The longest one there is (Hungarian) has less than 2 MB.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Where `word`, a word in `lang`, may take a hyphen, within `limits`: char indices, the hyphen
/// going before that char.
pub fn points(word: &str, limits: &Limits, lang: ProofLang) -> Vec<usize> {
    let own = hyphen_points_in(word, limits, lang);
    if !own.is_empty() || word_breaks_in(word, lang).1 != Source::None {
        return own;
    }
    system(lang).map(|d| d.points(word, limits)).unwrap_or_default()
}

/// The system's dictionary for `lang`, read the first time it is asked for.
fn system(lang: ProofLang) -> Option<Arc<Dictionary>> {
    static READ: LazyLock<RwLock<HashMap<ProofLang, Option<Arc<Dictionary>>>>> = LazyLock::new(RwLock::default);
    if let Some(known) = READ.read().unwrap_or_else(PoisonError::into_inner).get(&lang) {
        return known.clone();
    }
    let found = FOLDERS.iter().find_map(|folder| find(Path::new(folder), lang)).map(Arc::new);
    READ.write().unwrap_or_else(PoisonError::into_inner).entry(lang).or_insert(found).clone()
}

/// The dictionary for `lang` in `folder`: the one of its region, else the language's own, else the
/// first of another region.
fn find(folder: &Path, lang: ProofLang) -> Option<Dictionary> {
    let tag = lang.tag();
    let mut parts = tag.split('-');
    let code = parts.next().filter(|c| !c.is_empty())?;
    // The languages the proofing tells apart without a region in their name.
    let regions: &[&str] = match lang {
        ProofLang::En => &["US"],
        ProofLang::EnGb => &["GB", "US"],
        ProofLang::EnAu => &["AU", "GB", "US"],
        ProofLang::EnCa => &["CA", "US"],
        ProofLang::EsMx => &["MX"],
        ProofLang::EsUy => &["UY"],
        ProofLang::Pt => &["BR", "PT"],
        _ => &[],
    };
    let said = parts.find(|p| p.len() == 2).map(str::to_ascii_uppercase);
    let mut names: Vec<String> = said.iter().map(String::as_str).chain(regions.iter().copied()).map(|r| format!("hyph_{code}_{r}.dic")).collect();
    names.push(format!("hyph_{code}.dic"));
    let start = format!("hyph_{code}_");
    let mut others: Vec<String> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(&start) && n.ends_with(".dic"))
        .collect();
    others.sort_unstable();
    names.append(&mut others);
    names.iter().find_map(|name| {
        let path = folder.join(name);
        // The folder holds links to the file several regions share.
        let about = std::fs::metadata(&path).ok()?;
        if !about.is_file() || about.len() > MAX_BYTES {
            return None;
        }
        Dictionary::parse(&std::fs::read(&path).ok()?)
    })
}

/// A dictionary of the Hyphen library: Liang's patterns, as TeX has them.
#[derive(Debug, Default)]
struct Dictionary {
    /// Fewest letters the language keeps before a hyphen, and after it.
    before: usize,
    after: usize,
    /// The patterns: a file with two levels finds the parts of a compound with the first and
    /// hyphenates them with the second.
    levels: Vec<Patterns>,
}

impl Dictionary {
    /// Reads a dictionary: the name of its encoding in the first line, then a pattern or a
    /// setting a line. `None` when it holds no pattern or its encoding isn't known.
    fn parse(bytes: &[u8]) -> Option<Dictionary> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let end = bytes.iter().position(|b| *b == b'\n')?;
        let label = std::str::from_utf8(bytes.get(..end)?).ok()?.trim();
        let label = label.strip_prefix("microsoft-").unwrap_or(label);
        let encoding = encoding_rs::Encoding::for_label(label.as_bytes())?;
        let (text, _) = encoding.decode_without_bom_handling(bytes.get(end + 1..)?);
        let mut read = Dictionary { levels: vec![Patterns::default()], ..Dictionary::default() };
        let mut letters = BTreeSet::new();
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let Some(word) = words.next() else { continue };
            let mut number = || words.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            match word {
                "LEFTHYPHENMIN" => read.before = number(),
                "RIGHTHYPHENMIN" => read.after = number(),
                "NEXTLEVEL" => read.levels.push(Patterns::default()),
                _ if word.starts_with(['%', '#']) || word.starts_with(|c: char| c.is_ascii_uppercase()) => {}
                _ => {
                    if let (Some(level), Some(pattern)) = (read.levels.last_mut(), pattern(word)) {
                        level.insert(&pattern);
                        letters.extend(pattern.chars().filter(|c| c.is_alphabetic()));
                    }
                }
            }
        }
        read.levels.retain(|level| !level.is_empty());
        // The first level of a file names few letters, and a word with an unknown one isn't cut.
        for level in &mut read.levels {
            level.add_letters(letters.iter().copied());
        }
        (!read.levels.is_empty()).then_some(read)
    }

    /// Where `word` may take a hyphen (char indices), each run of letters being a word of its own
    /// (`l'amour`).
    fn points(&self, word: &str, limits: &Limits) -> Vec<usize> {
        let before = limits.after_first.max(self.before).max(1);
        let after = limits.before_last.max(self.after).max(1);
        let chars: Vec<char> = word.chars().collect();
        let mut out = Vec::new();
        let mut start = 0;
        for run in chars.split(|c| !c.is_alphabetic()) {
            let letters = run.len();
            let capitalized = run.first().is_some_and(|c| c.is_uppercase());
            if letters >= limits.min_word.max(2) && (limits.capitalized || !capitalized) {
                let small: Vec<char> = run.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
                let all = self.levels.iter().filter_map(|level| level.points(&small)).flatten();
                out.extend(all.filter(|p| *p >= before && letters - *p >= after).map(|p| start + p));
            }
            start += letters + 1;
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// `word`, a pattern as the file has it, as the proofing takes it. A pattern that also changes the
/// letters at the hyphen (Dutch `omaatje`, `oma-tje`: `aa1tje./=,2,1`) keeps a hyphen away from
/// there, because words are cut here without changing them. `None` for a pattern about a hyphen or
/// another sign the word has.
fn pattern(word: &str) -> Option<String> {
    let (letters, changes) = word.split_once('/').map_or((word, false), |(letters, _)| (letters, true));
    if letters.contains(['-', '=', ',', '\'', '\u{2019}', '\u{2013}']) {
        return None;
    }
    // An odd figure allows a hyphen and an even one forbids it; the higher one of a place counts.
    let even = |c: char| match c.to_digit(10) {
        Some(9) => '8',
        Some(n) if n % 2 == 1 => char::from_digit(n + 1, 10).unwrap_or(c),
        _ => c,
    };
    Some(if changes { letters.chars().map(even).collect() } else { letters.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPANISH: &str =
        "UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 2\n% a comment\n1b\n1c\n1d\n1f\n1g\n1l\n1m\n1n\n1p\n1r\n1s\n1t\n2n1t\n2r1t\na\ne\ni\no\nu\n1\u{f1}\n";

    fn cut(d: &Dictionary, word: &str) -> String {
        let at = d.points(word, &Limits::default());
        word.chars().enumerate().flat_map(|(i, c)| at.contains(&i).then_some('-').into_iter().chain([c])).collect()
    }

    #[test]
    fn a_dictionary_of_the_system_cuts_words() {
        let d = Dictionary::parse(SPANISH.as_bytes()).unwrap();
        assert_eq!(cut(&d, "camino"), "ca-mi-no");
        assert_eq!(cut(&d, "Partido"), "Par-ti-do");
        assert_eq!(cut(&d, "monta\u{f1}a"), "mon-ta-\u{f1}a");
        // Two letters stay on each side, short words stay whole, and so does a word with a letter the file doesn't know.
        assert_eq!(cut(&d, "opera"), "ope-ra");
        assert_eq!(cut(&d, "mesa"), "mesa");
        assert_eq!(cut(&d, "caminow"), "caminow");
        // An apostrophe parts words.
        assert_eq!(cut(&d, "d'camino"), "d'ca-mi-no");
        let kept = Limits { capitalized: false, ..Limits::default() };
        assert!(d.points("Partido", &kept).is_empty());
        assert_eq!(d.points("camino", &Limits { after_first: 3, ..Limits::default() }), [4]);
    }

    #[test]
    fn a_dictionary_is_read_in_its_own_encoding() {
        let d = Dictionary::parse(b"ISO8859-1\n1t\n1\xf1\na\nm\nn\no\n").unwrap();
        assert_eq!(cut(&d, "monta\u{f1}a"), "mon-ta-\u{f1}a");
        assert!(Dictionary::parse(b"NOT-AN-ENCODING\n1a\n").is_none());
        assert!(Dictionary::parse(b"UTF-8\n% nothing\nLEFTHYPHENMIN 2\n").is_none());
        assert!(Dictionary::parse(b"UTF-8").is_none());
        assert!(Dictionary::parse(b"").is_none());
    }

    #[test]
    fn a_break_that_changes_the_word_is_not_offered() {
        // Dutch: "omaatje" is written "oma-tje" when it is cut.
        let d = Dictionary::parse(b"UTF-8\n1t\n1m\na\no\ne\nj\naa3tje./=,2,1\n1-1\n").unwrap();
        assert_eq!(cut(&d, "omaatje"), "omaatje");
        assert_eq!(cut(&d, "omaate"), "omaa-te");
    }

    #[test]
    fn both_levels_of_a_dictionary_count() {
        let d = Dictionary::parse(b"UTF-8\nLEFTHYPHENMIN 2\nCOMPOUNDLEFTHYPHENMIN 2\ns1h\nNEXTLEVEL\n1t\na\ne\nh\ni\ns\n").unwrap();
        assert_eq!(d.levels.len(), 2);
        assert_eq!(cut(&d, "ashita"), "as-hi-ta");
        assert_eq!(cut(&d, "teshite"), "tes-hi-te");
    }

    #[test]
    fn the_file_of_the_region_comes_first() {
        let folder = std::env::temp_dir().join(format!("wordcraft-hyphen-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let put = |name: &str, patterns: &str| std::fs::write(folder.join(name), format!("UTF-8\n{patterns}")).unwrap();
        put("hyph_en_US.dic", "a\n1b\nc\n");
        put("hyph_en_GB.dic", "a\nb\n1c\n");
        put("hyph_fr.dic", "a\n1b\nc\n");
        put("hyph_cs_CZ.dic", "a\nb\n1c\n");
        let cuts = |tag: &str, word: &str| find(&folder, ProofLang::from_tag(Some(tag))).map(|d| cut(&d, word));
        assert_eq!(cuts("en-US", "aabaacaa").as_deref(), Some("aa-baacaa"));
        assert_eq!(cuts("en-GB", "aabaacaa").as_deref(), Some("aabaa-caa"));
        assert_eq!(cuts("fr-CA", "aabaacaa").as_deref(), Some("aa-baacaa"), "the language's own file");
        assert_eq!(cuts("cs", "aabaacaa").as_deref(), Some("aabaa-caa"), "the only region there is");
        assert!(cuts("it", "aabaacaa").is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
