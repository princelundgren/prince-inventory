use icu_properties::props::{
    CanonicalCombiningClass, DefaultIgnorableCodePoint, Emoji, EmojiModifier, ExtendedPictographic,
    GeneralCategory, JoiningType, Script,
};
use icu_properties::{CodePointMapData, CodePointSetData};
use serde::Serialize;

/// England, Scotland and Wales: the only flags in general use that are written with tag
/// characters.
const TAG_FLAGS: [&str; 3] = [
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
];

/// `text` with every character that steers a terminal or cannot be seen replaced by what `escape`
/// makes of it, except where it does its work in an emoji or in the spelling of a word.
pub fn escape_hidden(text: &str, escape: impl Fn(char) -> String) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut rest = text;
    let mut escaped_up_to = 0;
    while let Some(c) = rest.chars().next() {
        let flag = TAG_FLAGS.iter().find(|flag| rest.starts_with(**flag));
        let (whole, after) = rest.split_at(flag.map_or(c.len_utf8(), |flag| flag.len()));
        let start = text.len() - rest.len();
        let follows_escape = start > 0 && start == escaped_up_to;
        let before = &text[escaped_up_to..start];
        if flag.is_none() && is_hidden(c) && (follows_escape || !has_work(before, c, after)) {
            shown.push_str(&escape(c));
            escaped_up_to = start + c.len_utf8();
        } else {
            shown.push_str(whole);
        }
        rest = after;
    }
    shown
}

/// `value` as pretty-printed JSON, every character [`escape_hidden`] replaces written as `\uXXXX`.
///
/// # Panics
///
/// If `value` cannot be written as JSON, as a map whose keys are not strings cannot.
pub fn json_text<T: Serialize>(value: &T) -> String {
    let pretty = serde_json::to_string_pretty(value).expect("API types serialize to JSON");
    // A raw line break is the printer's own: in a string it is already escaped.
    let lines: Vec<String> = pretty
        .split('\n')
        .map(|line| escape_hidden(line, json_escape))
        .collect();
    lines.join("\n")
}

/// `c` as JSON writes it by number: in two parts when it is above U+FFFF.
fn json_escape(c: char) -> String {
    c.encode_utf16(&mut [0; 2])
        .iter()
        .map(|unit| format!("\\u{unit:04x}"))
        .collect()
}

fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}' | '\u{fff9}'..='\u{fffb}')
        || CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(c)
}

/// Whether the hidden character `c` changes how the visible text around it is written. `before`
/// starts after the last escaped character, which nothing joins to.
fn has_work(before: &str, c: char, after: &str) -> bool {
    let previous = before.chars().next_back();
    let next = after.chars().next();
    match c {
        '\u{200c}' => is_beside_virama(previous, next) || parts_letters(before, after),
        '\u{200d}' => {
            is_beside_virama(previous, next)
                || connects_one_letter(before, after)
                || joins_emoji(before, next)
        }
        '\u{fe0e}' | '\u{fe0f}' => previous.is_some_and(|previous| {
            // Digits are emoji only as part of a keycap.
            CodePointSetData::new::<Emoji>().contains(previous)
                && (!previous.is_ascii() || next == Some('\u{20e3}'))
        }),
        '\u{180b}'..='\u{180d}' | '\u{180f}' => previous.is_some_and(is_mongolian_letter),
        '\u{180e}' => {
            previous.is_some_and(is_mongolian_letter) && next.is_some_and(is_mongolian_letter)
        }
        _ => false,
    }
}

/// RFC 5892, appendix A, allows a joiner only after a virama; Bengali also needs one before it.
fn is_beside_virama(previous: Option<char>, next: Option<char>) -> bool {
    let is_virama = |c: char| {
        CodePointMapData::<CanonicalCombiningClass>::new().get(c) == CanonicalCombiningClass::Virama
    };
    previous.is_some_and(is_virama) || next.is_some_and(is_virama)
}

/// Whether U+200C stands between two letters of a cursive script, or before a Khmer consonant
/// shifter, whose form it changes. The first letter may be one that never joins to the next:
/// Persian is often typed that way.
fn parts_letters(before: &str, after: &str) -> bool {
    let is_cursive = |joining| {
        matches!(
            joining,
            JoiningType::DualJoining | JoiningType::LeftJoining | JoiningType::RightJoining
        )
    };
    after.starts_with(['\u{17c9}', '\u{17ca}'])
        || (joining_before(before).is_some_and(is_cursive)
            && joining_after(after).is_some_and(is_cursive))
}

/// Whether U+200D makes a cursive letter on one side of it take a connected form. Beside a letter,
/// a tatweel or another U+200D that connects to it anyway, it changes nothing.
fn connects_one_letter(before: &str, after: &str) -> bool {
    let previous = joining_before(before);
    let next = joining_after(after);
    let connects_onwards = matches!(
        previous,
        Some(JoiningType::DualJoining | JoiningType::LeftJoining)
    );
    let connects_back = matches!(
        next,
        Some(JoiningType::DualJoining | JoiningType::RightJoining)
    );
    let is_joined = |joining| joining == Some(JoiningType::JoinCausing);
    connects_onwards != connects_back && !is_joined(previous) && !is_joined(next)
}

/// How the last character of `before` that is not a mark on a letter joins to the next.
fn joining_before(before: &str) -> Option<JoiningType> {
    before.chars().rev().find(|c| !is_mark(*c)).map(joining)
}

/// How the first character of `after` that is not a visible mark joins to the previous. A hidden
/// mark here will be escaped, so nothing joins across it.
fn joining_after(after: &str) -> Option<JoiningType> {
    after
        .chars()
        .find(|c| !is_mark(*c) || is_hidden(*c))
        .filter(|c| !is_mark(*c))
        .map(joining)
}

fn is_mark(c: char) -> bool {
    CodePointMapData::<GeneralCategory>::new().get(c) == GeneralCategory::NonspacingMark
}

fn joining(c: char) -> JoiningType {
    CodePointMapData::<JoiningType>::new().get(c)
}

fn joins_emoji(before: &str, next: Option<char>) -> bool {
    let pictures = CodePointSetData::new::<ExtendedPictographic>();
    let modifiers = CodePointSetData::new::<EmojiModifier>();
    let before = before.strip_suffix('\u{fe0f}').unwrap_or(before);
    before
        .chars()
        .next_back()
        .is_some_and(|c| pictures.contains(c) || modifiers.contains(c))
        && next.is_some_and(|c| pictures.contains(c))
}

fn is_mongolian_letter(c: char) -> bool {
    CodePointMapData::<Script>::new().get(c) == Script::Mongolian
        && CodePointMapData::<GeneralCategory>::new().get(c) == GeneralCategory::OtherLetter
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIDDEN: [char; 7] = [
        '\0',
        '\n',
        '\r',
        '\u{9b}',
        '\u{202e}',
        '\u{2028}',
        '\u{e0041}',
    ];

    fn shown(text: &str) -> String {
        escape_hidden(text, |c| format!("<{:x}>", u32::from(c)))
    }

    /// The flag of a region as Unicode spells it: a black flag, the region in tags, a cancel tag.
    fn tag_flag(region: &str) -> String {
        let tags = region
            .chars()
            .map(|c| char::from_u32(0xe0000 + u32::from(c)).unwrap());
        std::iter::once('\u{1f3f4}')
            .chain(tags)
            .chain(['\u{e007f}'])
            .collect()
    }

    #[test]
    fn hidden_characters_in_ordinary_text_are_escaped() {
        for c in [
            '\0',
            '\u{1f}',
            '\u{7f}',
            '\u{9f}',
            '\n',
            '\r',
            '\u{ad}',
            '\u{34f}',
            '\u{61c}',
            '\u{115f}',
            '\u{17b4}',
            '\u{180b}',
            '\u{180e}',
            '\u{200b}',
            '\u{200c}',
            '\u{200d}',
            '\u{200e}',
            '\u{200f}',
            '\u{2028}',
            '\u{2029}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2064}',
            '\u{2066}',
            '\u{2069}',
            '\u{206f}',
            '\u{3164}',
            '\u{fe00}',
            '\u{fe0e}',
            '\u{fe0f}',
            '\u{feff}',
            '\u{ffa0}',
            '\u{fff9}',
            '\u{fffb}',
            '\u{e0001}',
            '\u{e0041}',
            '\u{e007f}',
            '\u{e0100}',
            '\u{e01ef}',
        ] {
            let code = u32::from(c);

            assert_eq!(shown(&format!("a{c}b")), format!("a<{code:x}>b"));
            assert_eq!(shown(&c.to_string()), format!("<{code:x}>"));
        }
    }

    #[test]
    fn emoji_and_words_keep_the_hidden_characters_they_need() {
        for text in [
            " ~\u{a0}\u{202f}\u{3000}é",
            // Emoji: a family, a woman running with a skin tone, a rainbow flag, a keycap, and
            // the flags of England, Scotland and Wales
            "👨\u{200d}👩\u{200d}👧",
            "🏃🏽\u{200d}♀\u{fe0f}",
            "🏳\u{fe0f}\u{200d}🌈",
            "❤\u{fe0f} ☎\u{fe0e} 1\u{fe0f}\u{20e3}",
            &tag_flag("gbeng"),
            &tag_flag("gbsct"),
            &tag_flag("gbwls"),
            // Persian: "I want", "works", and a word with a vowel mark before the joiner
            "می\u{200c}خواهم",
            "کار\u{200c}ها",
            "نامه\u{650}\u{200c}ها",
            // A Persian abbreviation, whose joiner keeps the letter in its connected form
            "ه\u{200d}.ش",
            // A letter in its final form after one that never joins to the next
            "ا\u{200d}ب",
            // Hindi, Bengali and Sinhala
            "क्\u{200d}ष क्\u{200c}ष",
            "র\u{200d}্য",
            "ශ්\u{200d}රී",
            // Khmer: "beer"
            "ប\u{200c}៊ីយែរ",
            // Mongolian
            "ᠠ\u{180b} ᠠ\u{180c} ᠠ\u{180d} ᠠ\u{180f} ᠨ\u{180e}ᠠ ᠠ\u{180b}\u{200d}",
        ] {
            assert_eq!(shown(text), text);
        }
    }

    #[test]
    fn only_the_hidden_characters_with_work_to_do_are_kept() {
        for (text, expected) in [
            ("می\u{200c}\u{200c}خواهم", "می<200c><200c>خواهم"),
            ("می\u{200c}", "می<200c>"),
            ("می\u{200c}a", "می<200c>a"),
            ("क्\u{200d}\u{200d}ष", "क्\u{200d}<200d>ष"),
            ("👩\u{200d}a", "👩<200d>a"),
            ("a\u{200d}👩", "a<200d>👩"),
            ("❤\u{fe0f}\u{fe0f}", "❤\u{fe0f}<fe0f>"),
            ("1\u{fe0f}", "1<fe0f>"),
            ("葛\u{e0100}城", "葛<e0100>城"),
            ("葛\u{fe00}城", "葛<fe00>城"),
            ("ب\u{200d}ب", "ب<200d>ب"),
            ("ب\u{200d}\u{200d}ب", "ب<200d><200d>ب"),
            ("ب\u{200d}\u{200d}.", "ب<200d><200d>."),
            ("ب\u{200d}ـ", "ب<200d>ـ"),
            ("ـ\u{200d}ب", "ـ<200d>ب"),
            ("می\u{34f}\u{200c}خواهم", "می<34f><200c>خواهم"),
            ("می\u{200c}\u{34f}خواهم", "می<200c><34f>خواهم"),
            ("نامه\u{34f}\u{650}\u{200c}ها", "نامه<34f>\u{650}<200c>ها"),
            // A pictograph that is not an emoji
            ("\u{1f02c}\u{fe0f}\u{200d}👩", "\u{1f02c}<fe0f><200d>👩"),
            ("ا\u{200d}.", "ا<200d>."),
            ("a\u{fe0f}\u{200d}👩", "a<fe0f><200d>👩"),
            ("ᠠ\u{180e}", "ᠠ<180e>"),
            ("🏴\u{e0061}\u{e007f}", "🏴<e0061><e007f>"),
        ] {
            assert_eq!(shown(text), expected);
        }
        let scotland = tag_flag("gbsct");
        assert_eq!(
            shown(&format!("{scotland}\u{e0061}")),
            format!("{scotland}<e0061>")
        );
    }

    #[test]
    fn json_text_escapes_hidden_characters_as_json_does() {
        assert_eq!(json_text(&"a\u{9b}\u{e0041}b"), r#""a\u009b\udb40\udc41b""#);
        let plain = "👩\u{200d}👧 é";
        assert_eq!(json_text(&plain), format!("\"{plain}\""));
    }

    #[test]
    fn json_text_reads_back_to_the_same_value() {
        let stored: String = HIDDEN.iter().chain(&['"', '\\', 'å']).collect();
        let value = serde_json::json!({ "name": stored, "list": [1, null] });

        let written = json_text(&value);

        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&written).unwrap(),
            value
        );
        assert!(
            !HIDDEN.iter().any(|c| *c != '\n' && written.contains(*c)),
            "{written}"
        );
        assert!(written.contains("\n  "), "pretty-printed: {written}");
    }
}
