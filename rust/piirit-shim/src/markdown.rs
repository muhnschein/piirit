//! Markdown in messages, rendered to `Text.StyledText`.
//!
//! Sailfish Qt 5.6 has no Markdown (`Text` got it in 5.14); other clients send it. Typed subset:
//! emphasis, code, headings, links; no block model. `~~struck~~` stays as typed: `StyledText`
//! has no tag for it before Qt 5.12, skips unknown ones without a trace.
//!
//! Safe: text escaped, hrefs percent-encoded (`push_href`); only tags are ours.
//! `<img src="https://tracker/p.gif">` stays text (hence plain labels, `tests/qml_syntax.rs`).
//! Links reach network only on tap. Rendered or off; no marker-stripping mode.

use std::collections::HashMap;

use crate::links::url_spans;

/// Message as `Text.StyledText`: escaped, Markdown to Qt tags; "" when that is the text as
/// written (most messages: label lays it out plain, no styled parse per row). `\r` stays
/// styled: plain label breaks line there.
pub(crate) fn render(text: &str) -> String {
    let styled = styled(text);
    let mut plain = String::with_capacity(text.len());
    push_escaped(&mut plain, text);
    if !text.contains('\r') && styled == plain.replace('\n', "<br>") {
        String::new()
    } else {
        spaces_kept(&styled)
    }
}

/// `StyledText` drops spaces after a break and folds a run into one: those as `&nbsp;`, as
/// `Emoji.js` writes them. Tab: four, ideographic space: two. `<pre>` keeps its own.
fn spaces_kept(styled: &str) -> String {
    let mut out = String::with_capacity(styled.len());
    let (mut in_tag, mut in_pre, mut after_space) = (false, false, true);
    for (index, c) in styled.char_indices() {
        if c == '<' {
            in_tag = true;
            let tag = styled.get(index..).unwrap_or_default();
            in_pre = tag.starts_with("<pre>") || (in_pre && !tag.starts_with("</pre>"));
            after_space |= tag.starts_with("<br>") || tag.starts_with("</pre>");
        }
        if in_tag || in_pre {
            out.push(c);
            in_tag &= c != '>';
            continue;
        }
        let spaces = match c {
            ' ' => 1,
            '\t' => 4,
            '\u{3000}' => 2,
            '\u{a0}' => {
                out.push_str("&nbsp;");
                after_space = false;
                continue;
            }
            _ => {
                out.push(c);
                after_space = false;
                continue;
            }
        };
        for _ in 0..spaces {
            out.push_str(if after_space { "&nbsp;" } else { " " });
            after_space = true;
        }
    }
    out
}

/// [`render`] without the plain case. Line by line (fences, headings are lines).
fn styled(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut fence = Fence::default();
    for line in text.split('\n') {
        let mut line = line;
        if let Some((marks, words)) =
            fence_words(line.trim_start()).filter(|(marks, _)| fence.crossed_by(marks))
        {
            fence.cross(marks, &mut lines);
            if words.is_empty() {
                continue;
            }
            line = words;
        }
        let trimmed = line.trim_start();
        let mut out = String::with_capacity(line.len().saturating_add(8));
        if fence.opening {
            out.push_str("<pre>");
            fence.opening = false;
        }
        if fence.inside {
            push_escaped(&mut out, line);
        } else {
            block(line, trimmed, &mut out);
        }
        lines.push(out);
    }
    fence.finish(&mut lines);
    join_styled(&lines)
}

/// Fence line: three or more backticks or tildes first. Those marks, and what follows: "" for
/// nothing or a language word (hidden), else words to show: first code line of block they open, text
/// after block they close (other chat apps take code so). Marks again on the line
/// (` ```ls``` `): no fence, `code_span`.
fn fence_words(trimmed: &str) -> Option<(&str, &str)> {
    let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let after = trimmed.trim_start_matches(mark);
    let marks = trimmed.strip_suffix(after)?;
    if marks.len() < 3 || after.contains(trimmed.get(..3)?) {
        return None;
    }
    let words = after.trim();
    let language = words
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "+-#._".contains(c));
    Some((marks, if language { "" } else { words }))
}

/// Code-block state between lines.
#[derive(Default)]
struct Fence<'text> {
    /// Inside block: escaped, never styled.
    inside: bool,
    /// Marks that opened it.
    marks: &'text str,
    /// Next drawn line opens a block.
    opening: bool,
}

impl<'text> Fence<'text> {
    /// Block closes only at its own marks, as many or more: others are code.
    fn crossed_by(&self, marks: &str) -> bool {
        !self.inside || marks.starts_with(self.marks)
    }

    /// Fence marks (language word too): never shown, leave no line; block opens or closes.
    /// Open tag goes on next line, close on line before. Nothing drawn since open: no block.
    fn cross(&mut self, marks: &'text str, lines: &mut [String]) {
        if !self.inside {
            self.marks = marks;
            self.opening = true;
        } else if self.opening {
            self.opening = false;
        } else {
            close_block(lines);
        }
        self.inside = !self.inside;
    }

    /// Text ended: unclosed block still closes.
    fn finish(&self, lines: &mut [String]) {
        if self.inside && !self.opening {
            close_block(lines);
        }
    }
}

/// End block on last line drawn.
fn close_block(lines: &mut [String]) {
    if let Some(last) = lines.last_mut() {
        last.push_str("</pre>");
    }
}

/// Lines joined with `<br>` (newline is whitespace in `Text.StyledText`), none at `<pre>`: Qt
/// breaks there, `<br>` adds blank line. Checked by `qml_message_lines.rs`.
fn join_styled(lines: &[String]) -> String {
    let mut out = String::new();
    let mut in_pre = false;
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with("<pre>") {
            in_pre = true;
        }
        out.push_str(line);
        let closes = line.ends_with("</pre>");
        if closes {
            in_pre = false;
        }
        let Some(next) = lines.get(index.saturating_add(1)) else {
            continue;
        };
        if closes || next.starts_with("<pre>") {
            // Tag is the break.
        } else if in_pre {
            // In block: newline kept.
            out.push('\n');
        } else {
            out.push_str("<br>");
        }
    }
    out
}

/// One line outside code: heading or text.
fn block(line: &str, trimmed: &str, out: &mut String) {
    // Heading: 1-6 hashes, space, text.
    let hashes = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    let heading = trimmed
        .get(hashes..)
        .and_then(|after| after.strip_prefix(' '))
        .filter(|_| (1..=6).contains(&hashes));
    if let Some(heading) = heading {
        let heading = heading.trim();
        out.push_str("<b>");
        inline(heading, out);
        out.push_str("</b>");
        return;
    }
    inline(line, out);
}

/// Chars `StyledText` reads as markup, escaped.
fn push_escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

/// URL as `StyledText` href. Qt reads attribute raw (`&amp;` stays literal), value ends at any
/// quote: `'` would let message add own href (#401). `>` encoded too: `Emoji.js` ends tag at
/// first `>`. Rest kept.
fn push_href(out: &mut String, url: &str) {
    for c in url.chars() {
        match c {
            '"' => out.push_str("%22"),
            '\'' => out.push_str("%27"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            _ => out.push(c),
        }
    }
}

/// One line of text: emphasis, code, links, rest escaped.
fn inline(line: &str, out: &mut String) {
    let mut links = url_spans(line).into_iter().peekable();
    let mut at = 0;
    let mut searches = Searches::default();
    while let Some(rest) = line.get(at..).filter(|rest| !rest.is_empty()) {
        // Links in order; `at` only grows.
        while links.next_if(|(start, _)| *start < at).is_some() {}
        // Link chars never markup: `_` in path stays.
        if let Some((_, end)) = links.next_if(|(start, _)| *start == at) {
            if let Some(url) = line.get(at..end) {
                push_link(out, url, url);
                at = end;
                continue;
            }
        }
        // Backslash escapes next marker.
        if let Some(after) = rest.strip_prefix('\\') {
            if let Some(next) = after.chars().next() {
                if "\\`*_~[]()#".contains(next) {
                    push_escaped(out, next.encode_utf8(&mut [0; 4]));
                    at = at.saturating_add(1).saturating_add(next.len_utf8());
                    continue;
                }
            }
        }
        if let Some(consumed) = code_span(rest, out)
            .or_else(|| link_span(line, at, &mut searches, out))
            .or_else(|| emphasis_span(line, at, &mut searches, out))
        {
            at = at.saturating_add(consumed);
            continue;
        }
        let Some(c) = rest.chars().next() else {
            break;
        };
        push_escaped(out, c.encode_utf8(&mut [0; 4]));
        at = at.saturating_add(c.len_utf8());
    }
}

/// `` `code` ``, or ` ```code``` ` on one line: shown as typed, markers and all.
fn code_span(rest: &str, out: &mut String) -> Option<usize> {
    let (marks, typed, code) = ["```", "`"].into_iter().find_map(|marks| {
        let (typed, _) = rest.strip_prefix(marks)?.split_once(marks)?;
        let code = if marks.len() == 1 {
            typed
        } else {
            typed.trim()
        };
        (!code.is_empty()).then_some((marks, typed, code))
    })?;
    out.push_str("<tt>");
    push_escaped(out, code);
    out.push_str("</tt>");
    Some(typed.len().saturating_add(marks.len().saturating_mul(2)))
}

/// Href mark of link whose label is not its address, or whose host may not show: tap shows
/// address first (`OpenLinkDialog.qml`).
const ASK_FIRST: &str = "piirit-ask:";

/// `[text](https://...)`: text shown, link on tap. Web and mail only; no `file:`, `javascript:`.
/// Label not the address: marked [`ASK_FIRST`], label can name another site (#401).
fn link_span(line: &str, at: usize, searches: &mut Searches, out: &mut String) -> Option<usize> {
    if !line.get(at..)?.starts_with('[') {
        return None;
    }
    let bytes = line.as_bytes();
    let text_start = at.saturating_add(1);
    let close = searches
        .bracket
        .find(text_start, |from| next_byte(bytes, from, b']'))?;
    if bytes.get(close.saturating_add(1)) != Some(&b'(') {
        return None;
    }
    let url_start = close.saturating_add(2);
    // Skip leading spaces; none left: no URL.
    let url_from = searches.url.find(url_start, |from| {
        next_char(line, from, |c| !c.is_whitespace())
    })?;
    // Word after space inside URL: no link. Remembered: rereading per opener is quadratic on
    // repeated `[x](https://`.
    let next_word = searches
        .space
        .find(url_from, |from| next_char(line, from, char::is_whitespace))
        .and_then(|space| {
            searches
                .after_space
                .find(space, |from| next_char(line, from, |c| !c.is_whitespace()))
        });
    let in_url = |end: &usize| !next_word.is_some_and(|word| word < *end);
    // Its own `)`: address may hold pairs. Not closed before next word: next one.
    let url_end = searches
        .pairs
        .get_or_insert_with(|| paren_pairs(bytes))
        .get(&url_start)
        .copied()
        .filter(in_url)
        .or_else(|| {
            searches
                .paren
                .find(url_start, |from| next_byte(bytes, from, b')'))
        })
        .filter(in_url)?;
    let text = line.get(text_start..close)?;
    let url_typed = line.get(url_start..url_end)?;
    let url = line.get(url_from..url_end)?;
    if text.is_empty()
        || !(url.starts_with("https://")
            || url.starts_with("http://")
            || url.starts_with("mailto:"))
    {
        return None;
    }
    let url = url.trim_end();
    if text.trim() == url {
        push_link(out, url, text);
    } else {
        push_link(out, &format!("{ASK_FIRST}{url}"), text);
    }
    Some(text.len().saturating_add(url_typed.len()).saturating_add(4))
}

fn push_link(out: &mut String, url: &str, text: &str) {
    out.push_str("<a href=\"");
    if has_userinfo(url) {
        out.push_str(ASK_FIRST);
    }
    push_href(out, url);
    out.push_str("\">");
    push_escaped(out, text);
    out.push_str("</a>");
}

/// Web address with `user:password@`: long one pushes host past bubble's cut (#463).
/// Slashes after scheme skipped, as browser does.
fn has_userinfo(url: &str) -> bool {
    ["https://", "http://"]
        .into_iter()
        .find_map(|scheme| url.strip_prefix(scheme))
        .and_then(|rest| rest.trim_start_matches('/').split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.contains('@'))
}

/// Emphasis markers and tags; doubled first, so `**` beats `*`.
const MARKERS: [(&str, &str); 4] = [("**", "b"), ("__", "b"), ("*", "i"), ("_", "i")];

/// `**bold**`, `__bold__`, `*italic*`, `_italic_`. Only around whole words, and only if there
/// is one: `2*3 + 4*5`, `Kolleg*innen`, `snake_case_names`, `*_*` stay. `**` looser, rare in
/// other text: may end inside a word (`**Note:**text`), hold a lone sign (`**+**`).
fn emphasis_span(
    line: &str,
    at: usize,
    searches: &mut Searches,
    out: &mut String,
) -> Option<usize> {
    let rest = line.get(at..)?;
    let (kind, &(marker, tag)) = MARKERS
        .iter()
        .enumerate()
        .find(|(_, (marker, _))| rest.starts_with(marker))?;
    let underscore = marker.starts_with('_');
    let loose = marker == "**";
    let inner = rest.strip_prefix(marker)?;
    // Text hugs markers: `a * b * c` is arithmetic.
    let first = inner.chars().next().filter(|c| !c.is_whitespace())?;
    let before = line.get(..at)?.chars().next_back();
    // `(1+2)*3`, `*#*#4636#*#*`, `src/**/*.rs`.
    let sign = matches!(before, Some(')' | ']'))
        || (matches!(before, Some('#' | '/')) && first.is_ascii_punctuation());
    if sign || glued(before, first, underscore) {
        return None;
    }
    let start = at.saturating_add(marker.len());
    let close =
        searches
            .closers
            .get_mut(kind)?
            .closer(line.as_bytes(), start, marker.as_bytes())?;
    let text = line.get(start..close)?;
    let last = text.chars().next_back().filter(|c| !c.is_whitespace())?;
    let end = close.saturating_add(marker.len());
    let mut after = line.get(end..)?.chars();
    let next = after.next();
    if !loose && glued(next, last, underscore) {
        return None;
    }
    // `*.jpg,*.png`: second star opens next word, closes nothing.
    if first.is_ascii_punctuation()
        && last.is_ascii_punctuation()
        && next.is_some_and(|c| c.is_ascii_punctuation())
        && is_word(after.next())
    {
        return None;
    }
    // Remembered: rereading punctuation per opener would be quadratic.
    let word = searches.word.find(start, |from| {
        next_char(line, from, |c| {
            !c.is_whitespace() && !c.is_ascii_punctuation()
        })
    });
    if !loose && !word.is_some_and(|word| word < close) {
        return None;
    }
    out.push('<');
    out.push_str(tag);
    out.push('>');
    inline(text, out);
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
    Some(end.saturating_sub(at))
}

/// Marker between `outside` and `inside` stands in a word, so is a character of it. Stars work
/// inside a line of a script written without spaces: `这是**重点**内容`.
fn glued(outside: Option<char>, inside: char, underscore: bool) -> bool {
    let spaced = |c: char| underscore || !is_unspaced(c);
    is_word(outside.filter(|c| spaced(*c))) && spaced(inside)
}

/// Scripts without spaces between words, or where particles hug the word: Hebrew and Arabic,
/// Thai to Myanmar, Jamo, Khmer, Chinese and Japanese, Hangul syllables, half-width kana.
fn is_unspaced(c: char) -> bool {
    matches!(
        c,
        '\u{590}'..='\u{8ff}'
            | '\u{e00}'..='\u{109f}'
            | '\u{1100}'..='\u{11ff}'
            | '\u{1780}'..='\u{17ff}'
            | '\u{2e80}'..='\u{a4cf}'
            | '\u{ac00}'..='\u{d7ff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{ff66}'..='\u{ff9f}'
            | '\u{20000}'..='\u{3ffff}'
    )
}

/// Where `marker` closes text at `start`, skipping one leaving text empty. Single never matches
/// half a doubled one: `*a **b** c*` closes at lone star.
fn find_closer(line: &[u8], start: usize, marker: &[u8]) -> Option<usize> {
    let single = marker.len() == 1;
    let mut from = start;
    loop {
        let offset = line
            .get(from..)?
            .windows(marker.len())
            .position(|window| window == marker)?;
        let index = from.saturating_add(offset);
        if index == start {
            from = start.saturating_add(marker.len());
            continue;
        }
        if single && line.get(index.saturating_add(1)) == marker.first() {
            from = index.saturating_add(2);
            continue;
        }
        return Some(index);
    }
}

/// Word char: marker beside it joins the word.
fn is_word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Index of each `)` that closes a `(`, by index after that `(`.
fn paren_pairs(line: &[u8]) -> HashMap<usize, usize> {
    let mut open = Vec::new();
    let mut pairs = HashMap::new();
    for (index, byte) in line.iter().enumerate() {
        if *byte == b'(' {
            open.push(index.saturating_add(1));
        } else if *byte == b')' {
            if let Some(start) = open.pop() {
                pairs.insert(start, index);
            }
        }
    }
    pairs
}

/// Next `byte` in `line` from `from`.
fn next_byte(line: &[u8], from: usize, byte: u8) -> Option<usize> {
    let offset = line.get(from..)?.iter().position(|b| *b == byte)?;
    Some(from.saturating_add(offset))
}

/// Next char matching `wanted` from `from`.
fn next_char(line: &str, from: usize, wanted: impl Fn(char) -> bool) -> Option<usize> {
    let (offset, _) = line.get(from..)?.char_indices().find(|(_, c)| wanted(*c))?;
    Some(from.saturating_add(offset))
}

/// Searches along one line, remembered: repeat openers read once.
#[derive(Default)]
struct Searches {
    /// Closer for each emphasis kind, in `MARKERS` order.
    closers: [Seek; 4],
    /// Next char neither space nor punctuation: something to emphasise.
    word: Seek,
    /// Next `]`: end of link text.
    bracket: Seek,
    /// `paren_pairs`, once a link asks.
    pairs: Option<HashMap<usize, usize>>,
    /// Next `)`: end of URL whose own is missing.
    paren: Seek,
    /// Next non-space: URL start.
    url: Seek,
    /// Next space from there.
    space: Seek,
    /// Next non-space after that space.
    after_space: Seek,
}

/// One search with last answer: also next match from anywhere up to it (past here, if none).
/// Walk only forward: re-asking reads only past last answer.
#[derive(Default)]
struct Seek {
    /// Where last search started, and its result.
    last: Option<(usize, Option<usize>)>,
}

impl Seek {
    /// First place from `from` that `search` finds; reuses a held answer.
    fn find(&mut self, from: usize, search: impl FnOnce(usize) -> Option<usize>) -> Option<usize> {
        if let Some((start, found)) = self.last {
            if start <= from && !found.is_some_and(|found| found < from) {
                return found;
            }
        }
        self.search(from, search)
    }

    /// First place from `from` that `search` finds.
    fn search(
        &mut self,
        from: usize,
        search: impl FnOnce(usize) -> Option<usize>,
    ) -> Option<usize> {
        let found = search(from);
        self.last = Some((from, found));
        found
    }

    /// `find_closer`, remembered. Not plain next-of (skips marker at `start`, steps doubled in
    /// pairs), but from non-marker char matches earlier search; from marker: read afresh.
    fn closer(&mut self, line: &[u8], start: usize, marker: &[u8]) -> Option<usize> {
        let search = |from| find_closer(line, from, marker);
        if line.get(start) == marker.first() {
            self.search(start, search)
        } else {
            self.find(start, search)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{render, styled};

    #[test]
    fn emphasis_code_and_headings_become_tags() {
        assert_eq!(render("**bold** and *it*"), "<b>bold</b> and <i>it</i>");
        assert_eq!(render("__bold__ _it_"), "<b>bold</b> <i>it</i>");
        assert_eq!(render("say `a < b` here"), "say <tt>a &lt; b</tt> here");
        // `<br>`, not newline: see `join_styled`.
        assert_eq!(render("# Title\nbody"), "<b>Title</b><br>body");
        // Not at code block edges: its tags break the line.
        assert_eq!(render("```\nx = 1\n```\nafter"), "<pre>x = 1</pre>after");
        assert_eq!(
            render("before\n```rust\nlet x;\n```"),
            "before<pre>let x;</pre>"
        );
        assert_eq!(render("```\n```\nx"), "x");
        assert_eq!(render("~~~~\n*x*\n~~~~"), "<pre>*x*</pre>");
        assert_eq!(render("``` c++ \nx\n```"), "<pre>x</pre>");
        assert_eq!(render("```\nopen"), "<pre>open</pre>");
        assert_eq!(render("**bold *and* more**"), "<b>bold <i>and</i> more</b>");
    }

    #[test]
    fn code_between_fence_marks_on_one_line_is_code_not_a_fence() {
        assert_eq!(render("see:\n```ls```"), "see:<br><tt>ls</tt>");
        assert_eq!(
            render("```ls -la``` lists files\n**then** go"),
            "<tt>ls -la</tt> lists files<br><b>then</b> go"
        );
        assert_eq!(render("``` a < b ``` c"), "<tt>a &lt; b</tt> c");
        assert_eq!(
            render("run ```x``` and `y`"),
            "run <tt>x</tt> and <tt>y</tt>"
        );
        // Inside a block: code like any other, block stays open.
        assert_eq!(
            render("```\n```ls```\nmore\n```"),
            "<pre>```ls```\nmore</pre>"
        );
        // Spaces alone are code only between single marks.
        assert_eq!(styled("` `"), "<tt> </tt>");
        assert_eq!(styled("``` ```"), "``<tt> </tt>``");
        assert_eq!(styled("~~~no fence~~~"), "~~~no fence~~~");
    }

    #[test]
    fn words_after_fence_marks_are_shown_and_the_block_still_opens_and_closes() {
        // More than a language word: first line of the code, as other chat apps take it.
        assert_eq!(
            render("Try:\n```sudo apt update\nsudo apt upgrade\n```\nThen *reboot*"),
            "Try:<pre>sudo apt update\nsudo apt upgrade</pre>Then <i>reboot</i>"
        );
        assert_eq!(
            render("```{r}\nx <- 1\n```\n*after*"),
            "<pre>{r}\nx &lt;- 1</pre><i>after</i>"
        );
        assert_eq!(styled("``` hello *world*"), "<pre>hello *world*</pre>");
        assert_eq!(styled("~~~ not closed\nx"), "<pre>not closed\nx</pre>");
        // After the closing marks: text again.
        assert_eq!(
            render("```\ncode\n``` and *then* text\nmore"),
            "<pre>code</pre>and <i>then</i> text<br>more"
        );
        assert_eq!(render("```\n``` only *text*"), "only <i>text</i>");
        // Two marks are none.
        assert_eq!(styled("``\n*x*"), "``<br><i>x</i>");
    }

    #[test]
    fn a_block_closes_only_at_marks_like_those_that_opened_it() {
        assert_eq!(
            render("```\nfirst\n~~~\nsecond\n```\nafter"),
            "<pre>first\n~~~\nsecond</pre>after"
        );
        assert_eq!(
            render("````\n```sh\nls\n```\n````\nafter"),
            "<pre>```sh\nls\n```</pre>after"
        );
        // More marks close too.
        assert_eq!(
            render("~~~\n<b>\n~~~~~\nafter"),
            "<pre>&lt;b&gt;</pre>after"
        );
    }

    #[test]
    fn every_line_of_a_message_is_drawn_on_a_line_of_its_own() {
        // Bug: to-do lines ran together.
        assert_eq!(styled("one\ntwo\nthree"), "one<br>two<br>three");
        assert_eq!(styled("one\n\nthree"), "one<br><br>three");
        // Inside code, newlines stay; `<pre>` tags break outside.
        assert_eq!(render("a\n```\nx\ny\n```\nb"), "a<pre>x\ny</pre>b");
        assert_eq!(styled("\nx\n"), "<br>x<br>");
    }

    #[test]
    fn what_is_not_markdown_is_left_alone() {
        assert_eq!(styled("2 * 3 * 4"), "2 * 3 * 4");
        assert_eq!(styled("snake_case_name"), "snake_case_name");
        assert_eq!(styled("a ** b"), "a ** b");
        assert_eq!(styled("*unclosed"), "*unclosed");
        assert_eq!(styled("**"), "**");
        // Qt 5.6 draws no line through text.
        assert_eq!(
            styled("Meeting ~~Monday~~ Tuesday"),
            "Meeting ~~Monday~~ Tuesday"
        );
        assert_eq!(render(r"\*not\*"), "*not*");
        assert_eq!(render(""), "");
    }

    #[test]
    fn marks_in_a_word_or_around_no_word_are_text() {
        for text in [
            "2*3 + 4*5",
            "5*3*2=30",
            "2*milk, 3*bread",
            "2*(3+4)*5",
            "Liebe Kolleg*innen, liebe Freund*innen",
            "*100*1#",
            "f**k this s**t",
            "*_*",
            "*** ***",
            "*.jpg,*.png",
            "(a+b)*(c+d) = 2*(e+f)",
            "(1+2)*3 + 4*(5+6)",
            "*#*#4636#*#*",
            "src/**/*.rs tests/**/*.rs",
            "/usr/*/lib/*/x",
            "def f(*args, **kwargs)",
            "a_b*c_d*e",
        ] {
            assert_eq!(styled(text), text);
        }
    }

    #[test]
    fn marks_at_the_edge_of_a_word_still_work() {
        for (text, rendered) in [
            ("*Hello!*", "<i>Hello!</i>"),
            (
                "(*so*), \u{201e}**so**\u{201c}!",
                "(<i>so</i>), \u{201e}<b>so</b>\u{201c}!",
            ),
            ("**Note:** x", "<b>Note:</b> x"),
            ("(*really?*).", "(<i>really?</i>)."),
            ("- **a**: *b*/**c**", "- <b>a</b>: <i>b</i>/<b>c</b>"),
            ("**😀**", "<b>😀</b>"),
            ("*_so_*", "<i><i>so</i></i>"),
            // No spaces between words, or an ending that hugs the word.
            ("这是**重点**内容", "这是<b>重点</b>内容"),
            ("使用**重点**GPT", "使用<b>重点</b>GPT"),
            ("これは*大事*です", "これは<i>大事</i>です"),
            ("คำ**เน้น**คำ", "คำ<b>เน้น</b>คำ"),
            ("*Seoul*은", "<i>Seoul</i>은"),
            ("API**注意**", "API<b>注意</b>"),
            ("**注意:**内容", "<b>注意:</b>内容"),
            ("וה**API**", "וה<b>API</b>"),
            // Bold may end in a word, or before a sign and a word.
            ("**Note:**text", "<b>Note:</b>text"),
            ("**K**ünstliche", "<b>K</b>ünstliche"),
            ("**5%.**[1]", "<b>5%.</b>[1]"),
            ("**Preis:**$5", "<b>Preis:</b>$5"),
            ("press **+**", "press <b>+</b>"),
        ] {
            assert_eq!(render(text), rendered);
        }
        // Underscore: not even there.
        assert_eq!(styled("中_文_字"), "中_文_字");
    }

    #[test]
    fn text_with_nothing_to_style_renders_to_nothing() {
        // Row then lays body out plain, as written: no styled parse per message.
        for text in [
            "2 * 3 * 4",
            "snake_case_name",
            "a ** b",
            "**",
            "a & b < c",
            "  two  spaces",
        ] {
            assert_eq!(render(text), "", "{text}");
        }
        assert_eq!(render("a\nb"), "");
        assert_eq!(render("<b>plain</b>"), "");
        // Styled still: markup, links, and `\r` (plain label would break there).
        assert_eq!(render("a\n*b*"), "a<br><i>b</i>");
        assert_eq!(
            render("see https://example.org"),
            "see <a href=\"https://example.org\">https://example.org</a>"
        );
        assert_eq!(render("a\r\nb"), "a\r<br>b");
    }

    #[test]
    fn indents_and_columns_keep_their_spaces_beside_formatting() {
        assert_eq!(
            render("- **fruit**\n    - apples"),
            "- <b>fruit</b><br>&nbsp;&nbsp;&nbsp;&nbsp;- apples"
        );
        assert_eq!(
            render("  *a*  b\tc `x  y`"),
            "&nbsp;&nbsp;<i>a</i> &nbsp;b &nbsp;&nbsp;&nbsp;c <tt>x &nbsp;y</tt>"
        );
        assert_eq!(
            render("*a*\n\tb\n\u{3000}c\n5\u{a0}kg \u{a0}d"),
            "<i>a</i><br>&nbsp;&nbsp;&nbsp;&nbsp;b<br>&nbsp;&nbsp;c<br>5&nbsp;kg &nbsp;d"
        );
        // Block keeps its own; line after it starts anew.
        assert_eq!(
            render("a\n```\n  x  y\n```\n  z"),
            "a<pre>  x  y</pre>&nbsp;&nbsp;z"
        );
        // Tag's own space stays.
        assert_eq!(
            render("a https://x.example/"),
            "a <a href=\"https://x.example/\">https://x.example/</a>"
        );
    }

    #[test]
    fn openers_that_never_close_cost_one_read_of_the_line() {
        // Unclosed openers each read to line end: slow.
        let underscores = "a__".repeat(7000);
        assert_eq!(styled(&underscores), underscores);
        let brackets = "[".repeat(20_000);
        assert_eq!(styled(&brackets), brackets);
        let spaced = format!("{}a]({})", "[".repeat(5000), " ".repeat(5000));
        assert_eq!(styled(&spaced), spaced);
        let links = format!("{})", "[x](https://".repeat(5000));
        assert!(styled(&links).ends_with("</a>"));
        // Nothing to emphasise up to a far closer.
        let marks = format!("{}_", "__!".repeat(20_000));
        assert_eq!(styled(&marks), marks);
    }

    #[test]
    fn a_closer_found_for_one_opener_is_the_right_one_for_the_next() {
        // Remembered searches: where an old answer would go wrong.
        assert_eq!(render("a__b _c_ d_"), "a__b <i>c</i> d_");
        assert_eq!(render("_a_b _c_"), "_a_b <i>c</i>");
        assert_eq!(render("a __b__ __c d__"), "a <b>b</b> <b>c d</b>");
        assert_eq!(render("*a **b* c*"), "<i>a **b</i> c*");
        assert_eq!(
            render("[a [b](https://x.org/) c]"),
            "<a href=\"piirit-ask:https://x.org/\">a [b</a> c]"
        );
        assert_eq!(
            render("[a](mailto:x y) [b]( mailto:z ) [c](http://q)"),
            "[a](mailto:x y) <a href=\"piirit-ask:mailto:z\">b</a> \
             <a href=\"piirit-ask:http://q\">c</a>"
        );
    }

    #[test]
    fn links_are_anchors_and_only_web_and_mail_ones() {
        assert_eq!(
            render("see https://example.org/a_b?x=1, ok"),
            "see <a href=\"https://example.org/a_b?x=1\">https://example.org/a_b?x=1</a>, ok"
        );
        assert_eq!(
            render("[the page](https://example.org/)"),
            "<a href=\"piirit-ask:https://example.org/\">the page</a>"
        );
        assert_eq!(
            render("[mail](mailto:a@example.org)"),
            "<a href=\"piirit-ask:mailto:a@example.org\">mail</a>"
        );
        assert_eq!(
            styled("[x](javascript:alert(1))"),
            "[x](javascript:alert(1))"
        );
        assert_eq!(styled("[x](file:///etc/passwd)"), "[x](file:///etc/passwd)");
    }

    #[test]
    fn a_labelled_link_keeps_the_parentheses_of_its_address() {
        let link = |address: &str| format!("<a href=\"piirit-ask:{address}\">x</a>");
        for (text, rendered) in [
            (
                "([x](https://w.example/Mercury_(planet))) b)",
                format!("({}) b)", link("https://w.example/Mercury_(planet)")),
            ),
            (
                "[x](https://w.example/a_(b_(c))?d=(e)) (f)",
                format!("{} (f)", link("https://w.example/a_(b_(c))?d=(e)")),
            ),
            // Opened, never closed.
            (
                "[x](https://w.example/a_(b)",
                link("https://w.example/a_(b"),
            ),
            (
                "([x](https://w.example/a_(b) and c)",
                format!("({} and c)", link("https://w.example/a_(b")),
            ),
        ] {
            assert_eq!(render(text), rendered);
        }
    }

    #[test]
    fn a_label_that_is_not_its_address_is_marked_to_ask_first() {
        // Label naming one site, link to another (#401).
        assert_eq!(
            render("[https://bank.example/login](https://evil.example/login)"),
            "<a href=\"piirit-ask:https://evil.example/login\">https://bank.example/login</a>"
        );
        // Quote must not end href: Qt would take message's own second href, unmarked.
        assert_eq!(
            render("[https://bank.example/](https://bank.example/'href='https://evil.example/)"),
            "<a href=\"piirit-ask:https://bank.example/%27href=%27https://evil.example/\">\
             https://bank.example/</a>"
        );
        assert_eq!(
            render("[x](https://a.example/\"<b>)"),
            "<a href=\"piirit-ask:https://a.example/%22%3Cb%3E\">x</a>"
        );
        // Label that is the address hides nothing.
        assert_eq!(
            render("[ https://example.org/a ]( https://example.org/a )"),
            "<a href=\"https://example.org/a\">&nbsp;https://example.org/a </a>"
        );
        assert_eq!(
            render("go to https://example.org/a"),
            "go to <a href=\"https://example.org/a\">https://example.org/a</a>"
        );
    }

    #[test]
    fn an_address_with_userinfo_asks_first() {
        // Host stands after `@`: past bubble's cut, if what comes before is long (#463).
        for address in [
            "https://bank.example:aaa@evil.example/",
            "http://bank.example@evil.example",
            "https:///bank.example:a@evil.example/",
        ] {
            let asked = format!("<a href=\"piirit-ask:{address}\">{address}</a>");
            assert_eq!(render(address), asked);
            // Label the address, marked once.
            assert_eq!(render(&format!("[{address}]({address})")), asked);
        }
        // `@` past host is no userinfo.
        for address in [
            "https://example.org/@ada",
            "https://example.org?to=a@b.example",
            "https://example.org#a@b.example",
        ] {
            assert_eq!(
                render(address),
                format!("<a href=\"{address}\">{address}</a>")
            );
        }
        // Labelled one: mark not doubled.
        assert_eq!(
            render("[x](https://a@b.example/)"),
            "<a href=\"piirit-ask:https://a@b.example/\">x</a>"
        );
    }

    #[test]
    fn markup_in_a_message_stays_text() {
        // Labels plain: tracking pixels must not fetch on draw.
        let rendered = render("<img src=\"https://tracker/p.gif\"> & <a href=\"x\">y</a>");
        assert!(!rendered.contains("<img"), "{rendered}");
        assert!(!rendered.contains("<a href=\"x\""), "{rendered}");
        // Address still a link: followed on tap only.
        assert_eq!(
            rendered,
            "&lt;img src=&quot;<a href=\"https://tracker/p.gif\">https://tracker/p.gif</a>&quot;&gt; \
             &amp; &lt;a href=&quot;x&quot;&gt;y&lt;/a&gt;"
        );
        assert_eq!(styled("<b>plain</b>"), "&lt;b&gt;plain&lt;/b&gt;");
        assert_eq!(render("`<b>`"), "<tt>&lt;b&gt;</tt>");
        assert_eq!(
            render("[<i>](https://example.org/?a=1&b=2)"),
            "<a href=\"piirit-ask:https://example.org/?a=1&b=2\">&lt;i&gt;</a>"
        );
    }

    #[test]
    fn many_links_on_one_line_are_each_found_once() {
        // Used to search every link per char: seconds.
        let line = "https://a.example/ ".repeat(20_000);
        let rendered = render(&line);
        assert_eq!(rendered.matches("<a href=").count(), 20_000);
        // Link in code span stays code; next still a link.
        assert_eq!(
            render("`https://a.example/` https://b.example/"),
            "<tt>https://a.example/</tt> \
             <a href=\"https://b.example/\">https://b.example/</a>"
        );
    }

    #[test]
    fn the_marks_the_setting_names_do_what_it_says() {
        let page = include_str!("../../../qml/pages/SettingsMessagesPage.qml");
        let sentence = page
            .lines()
            .find_map(|line| line.trim().strip_prefix("description: qsTr(\"Formats "))
            .and_then(|line| line.strip_suffix(" in messages.\")"));
        assert_eq!(
            sentence.map(render).as_deref(),
            Some("<b>bold</b>, <i>italic</i> and <tt>code</tt>")
        );
    }
}
