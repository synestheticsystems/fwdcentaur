//! The two kinds of string the view's document holds, so that whatever draws it can trust them: a
//! title, a principal's name, a tag's text, the first words of the reason of a hold or a byline is
//! plain text on one line, and each of `lines` one Markdown block. Neither holds a control
//! character but the newline between a block's own lines, nor a bidirectional embedding, override
//! or isolate, since a pane renders the strings as they are and those would draw a text as
//! something other than it is. Each kind has a cap, so that the document's size is bounded whatever
//! the records hold.

mod cited;
mod markdown;

pub(super) use cited::Cited;

use crate::references::code_ranges;

/// How many characters of a record's own text the view shows: past it the text is cut, saying so,
/// so that one long task or question cannot crowd out the rest of the document.
pub(super) const TEXT_LIMIT: usize = 1_500;
/// How many characters of a principal's name or a record's title the view shows.
pub(super) const TITLE_LIMIT: usize = 200;
/// How many characters of a question's text its row's title takes ([`opening_words`]) where the
/// question has no first line of its own to be titled by: two or three lines of a row, enough
/// to tell apart questions that open alike.
pub(super) const QUESTION_TITLE_LIMIT: usize = 120;
/// How many characters of a tag's text the view shows.
pub(super) const TAG_LIMIT: usize = 80;
/// How many characters of the reason of a hold a row gives as its first words
/// (`Row::hold_reason`), for a reader to show on a line or two under the row's title; the first
/// of the row's lines gives the reason whole.
pub(super) const HOLD_REASON_LIMIT: usize = 80;
/// How many characters of a line the view says of a list, of a row or of the whole document shows,
/// a reason it gives among them.
pub(super) const LINE_LIMIT: usize = 400;

/// Whether `c` may stand in a string of the document: no control character, and no bidirectional
/// embedding, override or isolate; a zero-width joiner, which some scripts need, is kept.
fn kept(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// `text` on one line: its whitespace, newlines included, made single spaces, and every character
/// [`kept`] refuses left out. What `fwd --format pane` says of a failure too.
pub fn one_line(text: &str) -> String {
    let kept: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| kept(*c)).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` as plain text on one line ([`one_line`]), cut to `limit` characters, the cut marked.
pub(super) fn plain(text: &str, limit: usize) -> String {
    let line = one_line(text);
    if line.chars().count() <= limit {
        return line;
    }
    let mut cut: String = line.chars().take(limit.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// `text` on one line ([`one_line`]): whole where it takes `limit` characters or fewer, and else its
/// words up to the last that ends within them, the cut marked after them. A first word longer than
/// that is cut inside, so that only a blank text gives an empty line.
pub(super) fn opening_words(text: &str, limit: usize) -> String {
    let line = one_line(text);
    let Some((end, next)) = line.char_indices().nth(limit) else { return line };
    let within = &line[..end];
    let words = if next == ' ' { within } else { within.rfind(' ').map_or(within, |space| &within[..space]) };
    format!("{words}…")
}

/// `text` parted after its first line, where it goes on after one: that line and the rest, each
/// without the whitespace around it. None for a text of one line; and none where the first line
/// break is inside code, a fenced block that the parting would leave open.
pub(super) fn first_line_and_rest(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    let end = text.find(['\n', '\r'])?;
    if code_ranges(text).iter().any(|code| code.contains(&end)) {
        return None;
    }
    Some((text[..end].trim_end(), text[end..].trim_start()))
}

/// `text` as one Markdown block, or none when it holds nothing but whitespace: its line breaks
/// made newlines, its tabs four spaces, every character [`kept`] refuses but the newline left out,
/// what could act or mislead shown as text ([`markdown::neutral`]), and, past [`TEXT_LIMIT`]
/// characters, cut at the last whitespace before the limit, with a code block it cut open closed
/// again and the cut said after it, with the page, which shows the record whole.
pub(super) fn block(text: &str) -> Option<String> {
    cut_block(text, "; the page shows it whole")
}

/// [`block`] for the text of a record the page does not show, an intention's or a memory's: its cut says how
/// much of it is shown, and names no page.
pub(super) fn unpaged_block(text: &str) -> Option<String> {
    cut_block(text, "")
}

/// [`block`], its cut said with `whole`, where the record is shown whole.
fn cut_block(text: &str, whole: &str) -> Option<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
    let kept: String = text.chars().filter(|c| *c == '\n' || kept(*c)).collect();
    let kept = markdown::neutral(kept.trim());
    if kept.is_empty() {
        return None;
    }
    let length = kept.chars().count();
    if length <= TEXT_LIMIT {
        return Some(kept);
    }
    let limit = kept.char_indices().nth(TEXT_LIMIT).map_or(kept.len(), |(at, _)| at);
    let cut = match kept[..limit].rfind(char::is_whitespace) {
        Some(at) if at > 0 => &kept[..at],
        _ => &kept[..limit],
    };
    let cut = cut.trim_end();
    let mut block = cut.to_string();
    // A fence left open would draw the rest of the block, and the cut's sentence, as code.
    if block.matches("```").count() % 2 == 1 {
        block.push_str("\n```");
    }
    let shown = cut.chars().count();
    block.push_str(&format!("\n\n*Cut at {shown} of {length} characters{whole}.*"));
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_one_line_without_control_or_direction_characters_and_capped() {
        assert_eq!(plain("Retry on\n\tdisconnect\u{1b}[31m  now\u{7}", 80), "Retry on disconnect[31m now");
        assert_eq!(plain(" \r\n ", 80), "");
        assert_eq!(plain("abc\u{202E}def\u{2066}g\u{200D}h", 80), "abcdefg\u{200D}h", "a joiner stays");
        assert_eq!(plain(&"x".repeat(300), 200).chars().count(), 200);
        assert!(plain(&"word ".repeat(100), 20).ends_with('…'));
    }

    /// The limit counts characters, never bytes, and the mark of the cut stands past it.
    #[test]
    fn a_texts_opening_is_the_whole_of_it_or_its_words_that_end_within_the_limit() {
        assert_eq!(opening_words(" Où est\n la  clé ?", 15), "Où est la clé ?", "no more than the limit");
        assert_eq!(opening_words("Où est la clé ?", 13), "Où est la clé…", "a word that ends at the limit stays");
        assert_eq!(opening_words("Où est la clé ?", 12), "Où est la…");
        assert_eq!(opening_words("Où est la clé ?", 10), "Où est la…", "the limit falls after a space");
        assert_eq!(opening_words("éééé la clé", 3), "ééé…", "a first word longer than the limit");
        assert_eq!(opening_words(" \n", 3), "");
    }

    #[test]
    fn a_text_parts_after_its_first_line_unless_it_has_one_line_or_the_break_is_inside_code() {
        let parted =
            first_line_and_rest("  Should the primer name the page?\r\n\n  It costs forty characters.\nA line.\n");
        assert_eq!(parted, Some(("Should the primer name the page?", "It costs forty characters.\nA line.")));
        assert_eq!(first_line_and_rest("May I cap the backoff? \n"), None, "one line, whatever ends it");
        assert_eq!(first_line_and_rest(""), None);
        assert_eq!(first_line_and_rest("```\nlet x = 1;\n```\nIs that right?"), None, "a fenced block opens it");
        let after_code = first_line_and_rest("Is `x = 1` right?\nOr `x = 2`?");
        assert_eq!(after_code, Some(("Is `x = 1` right?", "Or `x = 2`?")), "code within its first line");
    }

    #[test]
    fn a_block_keeps_its_lines_and_loses_every_other_control_character() {
        assert_eq!(
            block("First line\r\nsecond\tline\u{0}\rthird\u{1b}\u{202E}"),
            Some("First line\nsecond    line\nthird".into())
        );
        assert_eq!(block("  \n\t "), None, "nothing but whitespace is no block");
        let short = "x".repeat(TEXT_LIMIT);
        assert_eq!(block(&short), Some(short.clone()), "a text at the limit is not cut");
    }

    #[test]
    fn a_long_block_is_cut_at_a_word_saying_so_and_closes_a_code_block_it_cut_open() {
        let words = "word ".repeat(TEXT_LIMIT);
        let cut = block(&words).expect("a block");
        let (kept, said) = cut.split_once("\n\n").expect("the cut is said after the text");
        assert!(kept.chars().count() <= TEXT_LIMIT && kept.ends_with("word"), "{kept}");
        assert_eq!(
            said,
            format!("*Cut at {} of {} characters; the page shows it whole.*", kept.len(), words.trim().len())
        );
        let unpaged = unpaged_block(&words).expect("a block");
        assert!(
            unpaged.ends_with(&format!("*Cut at {} of {} characters.*", kept.len(), words.trim().len())),
            "no page"
        );

        let code = format!("Run this:\n```\n{}", "let x = 1;\n".repeat(TEXT_LIMIT));
        let cut = block(&code).expect("a block");
        assert_eq!(cut.matches("```").count(), 2, "the open fence is closed: {cut}");
        assert!(cut.ends_with("the page shows it whole.*"));
    }
}
