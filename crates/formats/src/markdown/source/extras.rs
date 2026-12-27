//! What a Markdown file says that a document has no place for, to know whether a save still has it.

use std::collections::HashMap;

use super::{closes, fence, opening};

/// How many times a text says each thing that a document has no place for: a comment, where a picture is, a tag, the
/// language of some code, that some lines of an item are code, and a rule. What is written in some code is letters like any other.
pub(super) fn extras(text: &str) -> HashMap<String, usize> {
    let mut found = HashMap::new();
    let mut add = |one: String| *found.entry(one).or_insert(0) += 1;
    let (mut code, mut empty, mut comment) = (None, true, false);
    // the text without its code
    let mut plain = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let says = line.get(opening(line)..).unwrap_or("").trim();
        let bare = line.trim_matches([' ', '\t', '>', '\n']);
        if let Some(signs) = code {
            code = Some(signs).filter(|signs| !closes(bare, *signs));
        } else if !comment && fence(says).1 > 0 {
            code = Some(fence(says));
            let language = says.trim_start_matches(fence(says).0).trim();
            if !language.is_empty() || is_in_item(line) {
                add(format!("```{language}"));
            }
        } else {
            if !comment && is_rule(bare, empty) {
                add("---".into());
            }
            comment = if comment { !line.contains("-->") } else { says.starts_with("<!--") && !line.contains("-->") };
            plain.push_str(line);
        }
        empty = bare.is_empty();
    }
    let mut rest = plain.as_str();
    while let Some(at) = rest.find(['\\', '`', '<', '!']) {
        let (sign, from) = (rest.as_bytes()[at], &rest[at..]);
        let len = match sign {
            // the reader makes a picture of `\\![` too
            b'\\' if from.starts_with("\\![") => 1,
            b'\\' => 1 + from[1..].chars().next().map_or(0, char::len_utf8),
            b'`' => {
                let signs = from.len() - from.trim_start_matches('`').len();
                let (open, after) = from.split_at(signs);
                // as many signs end it, before an empty line
                let after = after.split("\n\n").next().unwrap_or("");
                let end = after.match_indices(open).find(|(at, _)| !after[at + signs..].starts_with('`') && !after[..*at].ends_with('`'));
                end.map_or(signs, |(at, _)| signs + at + signs)
            }
            b'<' if from.starts_with("<!--") => {
                let len = from.find("-->").map_or(from.len(), |end| end + 3);
                add(from[..len].to_string());
                len
            }
            b'<' => match from.find('>').filter(|_| is_tag(from)) {
                Some(end) => {
                    add(from[..=end].split_whitespace().collect::<Vec<_>>().join(" "));
                    end + 1
                }
                None => 1,
            },
            _ => {
                if let Some((_, place)) = picture(from) {
                    add(format!("![{place}"));
                }
                1
            }
        };
        rest = &from[len..];
    }
    found
}

/// Whether the line that opens some code is one of an item: the document has the lines of that as text of the item.
fn is_in_item(line: &str) -> bool {
    !line.trim_start().starts_with('>') && opening(line) > 1
}

/// The code in the lines of an item: what it says, and the line that opens it.
pub(super) fn codes(text: &str) -> Vec<(String, &str)> {
    let mut found: Vec<(String, &str)> = Vec::new();
    let mut code = None;
    for line in text.lines() {
        let bare = line.trim();
        match (code, found.last_mut()) {
            (Some(signs), _) if closes(bare, signs) => code = None,
            (Some(_), Some((says, _))) => says.extend([bare, "\n"]),
            _ => {
                code = Some(fence(line.get(opening(line)..).unwrap_or("").trim())).filter(|(_, length)| *length > 0);
                found.extend(code.is_some().then(|| (String::new(), line)));
            }
        }
    }
    found
}

/// The words of the picture that a text starts with and where it is, or its name.
fn picture(text: &str) -> Option<(&str, &str)> {
    let (words, rest) = text.strip_prefix("![")?.split_once(']')?;
    let end = match rest.chars().next()? {
        '(' => rest.find(')')?,
        '[' => rest.find(']')?,
        _ => return None,
    };
    Some((words, rest.get(..end)?))
}

/// The words of the pictures in a text, and all that says each.
pub(super) fn pictures(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.match_indices("![").filter_map(|(at, _)| {
        let from = text.get(at..)?;
        let (words, place) = picture(from)?;
        // the sign that ends the place too
        Some((words, from.get(..="![]".len() + words.len() + place.len())?))
    })
}

/// Whether a text starts with a tag, and not with a link between two signs. A document has the end of a line.
pub(super) fn is_tag(text: &str) -> bool {
    let name = text.trim_start_matches(['<', '/']);
    let end = name.find(|at: char| !at.is_ascii_alphanumeric() && at != '-').unwrap_or(name.len());
    let ends = name.get(end..).is_some_and(|rest| rest.starts_with(['>', '/']) || rest.starts_with(char::is_whitespace));
    ends && name.starts_with(|at: char| at.is_ascii_alphabetic()) && !name[..end].eq_ignore_ascii_case("br")
}

/// Whether `line` is a rule, and not the line under a heading: this comes after its words.
fn is_rule(line: &str, after_empty: bool) -> bool {
    let is_of = |sign: char| line.matches(sign).count() > 2 && line.chars().all(|at| at == sign || at == ' ' || at == '\t');
    is_of('*') || is_of('_') || is_of('-') && (after_empty || line.contains(' '))
}

/// Whether some footnotes or tasks of a file, `was`, are only their letters in the text written for it now.
pub(super) fn letters_only(was: &str, text: &str) -> bool {
    let count = |text: &str, sign: &str| text.matches(sign).count();
    // fewer of one than there were, and more of its letters
    let went = |sign: &str| {
        let letters = sign.replace('[', "\\[").replace(']', "\\]");
        count(text, sign) < count(was, sign) && count(text, &letters) > count(was, &letters)
    };
    let notes = was.match_indices("[^").filter_map(|(at, _)| was.get(at..)?.split_inclusive(']').next());
    let mut notes: Vec<&str> = notes.filter(|name| name.ends_with(']') && !name.contains('\n')).collect();
    notes.sort_unstable();
    notes.dedup();
    notes.into_iter().chain(["[ ]", "[x]", "[X]"]).any(went)
}
