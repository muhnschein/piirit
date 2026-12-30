//! What message parsers must hold for any input.
//!
//! proptest (below) runs it on the same random cases in every PR, on new ones weekly;
//! libFuzzer (`rust/fuzz`, weekly) on inputs it grows. `rust/fuzz` compiles this file, the
//! four parsers and `entities.rs` by path, without Qt: they use nothing else of this crate, no
//! crate but `std` (proptest in tests).
//!
//! Failing input: add as unit test beside the parser, then fix.

use crate::connectivity::{quota_from_report, transport_reports};
use crate::html::to_text;
use crate::links::{clean_text, clean_url, url_spans};
use crate::markdown::render;

/// Characters Markdown may take out of the shown text.
const MARKERS: &str = "\\`*_~#";

/// `markdown::render`: only our tags (`shown`); nothing drawn that was not written; nothing
/// lost but markers, fence lines and (not checked) a labelled link's address; plain text asks
/// for no styling.
pub(crate) fn markdown(input: &str) {
    let styled = render(input);
    let plain = !input.contains("http")
        && !input.contains(|c| MARKERS.contains(c) || c == '[' || c == '\r');
    assert!(
        !plain || styled.is_empty(),
        "plain text styled: {input:?} -> {styled:?}"
    );
    if styled.is_empty() {
        return;
    }
    let shown = shown(&styled, input);
    assert!(
        !styled
            .split("<br>")
            .any(|line| line.starts_with([' ', '\t', '\u{a0}', '\u{3000}'])),
        "indent is dropped when drawn: {input:?} -> {styled:?}"
    );
    assert!(
        is_subsequence(&unspaced(&shown), &unspaced(input)),
        "text invented: {input:?} -> {styled:?}"
    );
    // `[label](address)` hides its address.
    if !input.contains("](") {
        let kept: Vec<&str> = input
            .split('\n')
            .filter(|line| !is_fence_line(line))
            .collect();
        assert!(
            is_subsequence(&unmarked(&kept.join("\n")), &unmarked(&shown)),
            "text lost: {input:?} -> {styled:?}"
        );
    }
}

/// Slice of `text`; panics when an offset is inside a character.
fn cut(text: &str, range: impl std::slice::SliceIndex<str, Output = str>) -> &str {
    text.get(range)
        .unwrap_or_else(|| panic!("cut inside a character: {text:?}"))
}

/// Only line `render` may hide: fence marks, at most a language word after. Other words
/// after the marks are shown.
fn is_fence_line(line: &str) -> bool {
    let line = line.trim();
    ["```", "~~~"].iter().any(|marks| {
        line.strip_prefix(marks).is_some_and(|after| {
            after
                .trim_start_matches(|c| marks.starts_with(c))
                .trim()
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-#._".contains(c))
        })
    })
}

/// Text a `Text.StyledText` label draws for `styled`. Panics on a tag, entity or bare markup
/// character `render` never writes, on a link that is not web or mail, on tags left open.
fn shown(styled: &str, input: &str) -> String {
    let fail = |what: &str| -> ! { panic!("{what}: {input:?} -> {styled:?}") };
    let mut shown = String::with_capacity(styled.len());
    let mut open: Vec<&str> = Vec::new();
    let mut rest = styled;
    while let Some(c) = rest.chars().next() {
        let after = rest.get(c.len_utf8()..).unwrap_or_default();
        match c {
            '<' => {
                let Some((tag, after_tag)) = after.split_once('>') else {
                    fail("tag never ends");
                };
                rest = after_tag;
                // Escaped text only: code and link labels are the peer's words.
                let in_leaf = matches!(open.last(), Some(&("a" | "tt" | "pre")));
                if let Some(name) = tag.strip_prefix('/') {
                    if open.pop() != Some(name) {
                        fail("tag closed out of turn");
                    }
                    continue;
                }
                if in_leaf {
                    fail("tag inside code or a link label");
                }
                match tag {
                    "b" | "i" | "tt" => open.push(tag),
                    "br" | "pre" => {
                        if !open.is_empty() {
                            fail("styling runs over a line end");
                        }
                        if tag == "br" {
                            shown.push('\n');
                        } else {
                            open.push(tag);
                        }
                    }
                    _ => {
                        if let Err(what) = link_tag(tag) {
                            fail(what);
                        }
                        open.push("a");
                    }
                }
            }
            '&' => {
                let Some((after_entity, c)) = entity(after) else {
                    fail("ampersand not escaped");
                };
                shown.push(c);
                rest = after_entity;
            }
            '>' | '"' => fail("markup character not escaped"),
            _ => {
                shown.push(c);
                rest = after;
            }
        }
    }
    if !open.is_empty() {
        fail("tag left open");
    }
    shown
}

/// What is wrong with `tag` as the opening tag of a link `render` writes.
fn link_tag(tag: &str) -> Result<(), &'static str> {
    let href = tag
        .strip_prefix("a href=\"")
        .and_then(|href| href.strip_suffix('"'))
        .ok_or("tag not ours")?;
    if href.contains(['"', '\'', '<']) {
        return Err("address can end its own attribute");
    }
    let address = href.strip_prefix("piirit-ask:").unwrap_or(href);
    if ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| address.starts_with(scheme))
    {
        Ok(())
    } else {
        Err("link neither web nor mail")
    }
}

/// Text after one of the entities `render` writes, and the character it stands for.
fn entity(after_ampersand: &str) -> Option<(&str, char)> {
    [
        ("amp;", '&'),
        ("lt;", '<'),
        ("gt;", '>'),
        ("quot;", '"'),
        ("nbsp;", ' '),
    ]
    .into_iter()
    .find_map(|(name, c)| Some((after_ampersand.strip_prefix(name)?, c)))
}

/// `links`: spans are whole links, in order; cleaning only removes; a cleaned link has
/// nothing more to lose; text without links is untouched.
///
/// Amazon's `/ref=` cut takes the host along when a user name starts `ref=`
/// (`https://ref=x@amazon.de/`): what is left is no link, and not checked as one.
pub(crate) fn links(input: &str) {
    let spans = url_spans(input);
    let mut from = 0;
    for &(start, end) in &spans {
        assert!(
            from <= start && start < end,
            "span order: {input:?} {spans:?}"
        );
        let Some(link) = input.get(start..end) else {
            panic!("span splits a character: {input:?} {spans:?}");
        };
        assert!(
            link.starts_with("http://") || link.starts_with("https://"),
            "span is no link: {input:?} {spans:?}"
        );
        assert!(
            !link.contains(|c: char| c.is_whitespace() || "<>\"“”„«»".contains(c))
                && !link.ends_with(['\'', '‘', '’']),
            "link runs past its end: {input:?} {spans:?}"
        );
        let cleaned = clean_url(link);
        assert!(
            is_subsequence(&cleaned, link),
            "cleaning added to link: {link:?} -> {cleaned:?}"
        );
        // Only parameters go, and Amazon's `/ref=` with what follows it.
        let address = link.split(['?', '#']).next().unwrap_or(link);
        assert!(
            cleaned.starts_with(address) || link.contains("/ref="),
            "address cut: {link:?} -> {cleaned:?}"
        );
        // Fragment is the page's own, trackers in it too: kept byte for byte.
        let fragment = |url: &str| url.split_once('#').map(|(_, fragment)| fragment.to_owned());
        assert_eq!(
            fragment(&cleaned),
            fragment(link),
            "fragment changed: {link:?} -> {cleaned:?}"
        );
        if cleaned.starts_with("http://") || cleaned.starts_with("https://") {
            assert_eq!(
                clean_url(&cleaned),
                cleaned,
                "cleaned link not clean: {link:?}"
            );
        }
        from = end;
    }
    // Text between links as written: a lost period or bracket is no tracker.
    let mut expected = String::with_capacity(input.len());
    let mut at = 0;
    for &(start, end) in &spans {
        expected.push_str(cut(input, at..start));
        expected.push_str(&clean_url(cut(input, start..end)));
        at = end;
    }
    expected.push_str(cut(input, at..));
    assert_eq!(
        clean_text(input),
        expected,
        "text around links changed: {input:?}"
    );
}

/// `html::to_text`: trimmed, never two blank lines; text without markup keeps every word.
pub(crate) fn html(input: &str) {
    let text = to_text(input);
    assert_eq!(text, text.trim(), "not trimmed: {input:?}");
    assert!(
        !text.contains("\n\n\n"),
        "two blank lines: {input:?} -> {text:?}"
    );
    if !input.contains(['<', '&']) {
        assert_eq!(unspaced(&text), unspaced(input), "words lost: {input:?}");
    }
}

/// `connectivity`: listed relays have a name, tidy words; own quota is the one listed under
/// own relay (sole relay: whatever the address).
pub(crate) fn connectivity(report: &str, address: &str) {
    let blocks = report.matches("<li class=\"transport\">").count();
    let relays = transport_reports(report);
    let own = quota_from_report(report, address);
    assert!(
        relays.len() <= blocks,
        "more relays than blocks: {report:?}"
    );
    for relay in &relays {
        assert!(
            !relay.domain.is_empty() && relay.domain == relay.domain.trim(),
            "relay name: {report:?} -> {relay:?}"
        );
        assert!(
            relay.dot != "dot" && !relay.dot.contains(char::is_whitespace),
            "dot colour: {report:?} -> {relay:?}"
        );
        assert!(
            is_collapsed(&relay.status),
            "status: {report:?} -> {relay:?}"
        );
    }
    for quota in relays
        .iter()
        .filter_map(|relay| relay.quota.as_ref())
        .chain(&own)
    {
        assert!(
            is_collapsed(&quota.text),
            "quota words: {report:?} -> {quota:?}"
        );
    }
    if blocks == 1 {
        if let [only] = relays.as_slice() {
            assert_eq!(
                own, only.quota,
                "sole relay's quota: {report:?} {address:?}"
            );
        }
        return;
    }
    let mut seen: Vec<&str> = Vec::new();
    for relay in &relays {
        let repeat = seen
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&relay.domain));
        seen.push(&relay.domain);
        // Address ends at its last `@`: such a name is no address's domain.
        if repeat || relay.domain.contains('@') {
            continue;
        }
        assert_eq!(
            quota_from_report(report, &format!("ada@{}", relay.domain)),
            relay.quota,
            "quota of {:?}: {report:?}",
            relay.domain
        );
    }
}

/// Every character of `part` found in `whole`, in order.
fn is_subsequence(part: &str, whole: &str) -> bool {
    let mut whole = whole.chars();
    part.chars().all(|wanted| whole.any(|c| c == wanted))
}

fn unspaced(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn unmarked(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !MARKERS.contains(*c))
        .collect()
}

/// One space between words, none around.
fn is_collapsed(text: &str) -> bool {
    text.split_whitespace().collect::<Vec<_>>().join(" ") == text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::sample::{select, Index};
    use proptest::test_runner::RngSeed;

    use super::{cut, MARKERS};
    use crate::connectivity::{quota_from_report, transport_reports, Quota, TransportReport};
    use crate::html::to_text;
    use crate::links::{clean_text, clean_url, url_spans};
    use crate::markdown::render;

    /// Same cases every run: red must come from the change, not from the draw (no re-runs;
    /// a parser bug met by chance would block someone else's PR). New ones: `PROPTEST_RNG_SEED`,
    /// more: `PROPTEST_CASES` (weekly: `ci/fuzz.sh`). No regression files: failing input
    /// becomes a named unit test.
    fn config() -> ProptestConfig {
        let mut config = ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        };
        if std::env::var_os("PROPTEST_RNG_SEED").is_none() {
            config.rng_seed = RngSeed::Fixed(154);
        }
        config
    }

    /// Where byte offsets go wrong: wide, joined, combining, direction-turning, invisible.
    const ODD: &[&str] = &[
        "é",
        "ß",
        "中",
        "😀",
        "👨‍👩‍👧",
        "e\u{301}",
        "\u{202e}",
        "\u{a0}",
        "\u{2028}",
        "\0",
        "\r",
        "\n",
        "\t",
        " ",
    ];

    const MARKDOWN: &[&str] = &[
        "*",
        "**",
        "_",
        "__",
        "~~",
        "`",
        "```",
        "~~~",
        "#",
        "# ",
        "\\",
        "[",
        "]",
        "(",
        ")",
        "](",
        "](https://",
        "https://",
        "http://",
        "mailto:",
        "example.org/a_b",
        "<",
        ">",
        "&",
        "\"",
        "'",
        "\n",
        " ",
        "a",
    ];

    const LINKS: &[&str] = &[
        "http",
        "https://",
        "http://",
        "://",
        "www.",
        "m.",
        "amazon.",
        "amazon.de",
        "youtube.com",
        "/ref=",
        "?",
        "&",
        "=",
        "#",
        "utm_source=",
        "fbclid",
        "si=",
        "@",
        ":",
        "/",
        ".",
        ",",
        ")",
        "(",
        "]",
        "[",
        "<",
        ">",
        "\"",
        "'",
        "\n",
        " ",
        "a",
    ];

    const HTML: &[&str] = &[
        "<",
        ">",
        "</",
        "/>",
        "<br>",
        "<br/>",
        "<p>",
        "</p>",
        "<head",
        "</head>",
        "<script",
        "</script",
        "<STYLE>",
        "</style>",
        "<!--",
        "-->",
        "<ab",
        "&",
        "&amp;",
        "&lt;",
        "&gt;",
        "&nbsp;",
        "&quot;",
        "&#39;",
        ";",
        "\n",
        " ",
        "a",
        "&#",
        "&#x",
        "27;",
        "&#10;",
        "&#x85;",
        "&rsquo;",
        "<td>",
        "</td>",
        "<div>",
        "<blockquote",
        "<!-->",
        "<![endif]",
    ];

    /// What ends a line, and little else: blank lines pile up.
    const LINES: &[&str] = &["<br>", "<br/>", "<p>", "</p>", "</div>", "\n", " ", "a"];

    const REPORT: &[&str] = &[
        "<li class=\"transport\">",
        "<li>",
        "</li>",
        "<ul>",
        "<b>",
        ":</b>",
        "</b>",
        "<br />",
        "<br",
        "<span class=\"",
        "dot",
        "green",
        "\">",
        "\"",
        "<div",
        "class=\"progress",
        "</div>",
        "%",
        "67",
        "1.34",
        "0,5",
        "GiB",
        "kB",
        "B",
        "of",
        "used",
        "@",
        "example.org",
        "&",
        "&amp;",
        "&nbsp;",
        "&#x27;",
        "&#",
        "<",
        ">",
        " ",
        "a",
    ];

    /// Pieces of a parser's own vocabulary, odd characters and anything else, in any order.
    fn soup(words: &'static [&'static str]) -> impl Strategy<Value = String> {
        let piece = prop_oneof![
            4 => select(words).prop_map(str::to_owned),
            1 => select(ODD).prop_map(str::to_owned),
            1 => any::<char>().prop_map(String::from),
            1 => "[a-z0-9 ]{1,6}",
        ];
        vec(piece, 0..48).prop_map(|pieces| pieces.concat())
    }

    /// `text` cut short, with a gap or a stretch doubled, at any character: half a tag, half
    /// a link.
    fn mangled(text: impl Strategy<Value = String>) -> impl Strategy<Value = String> {
        (text, any::<Index>(), any::<Index>(), 0..4_u8).prop_map(|(text, one, other, how)| {
            let cuts: Vec<usize> = text
                .char_indices()
                .map(|(at, _)| at)
                .chain([text.len()])
                .collect();
            let (one, other) = (cuts[one.index(cuts.len())], cuts[other.index(cuts.len())]);
            let (from, to) = (one.min(other), one.max(other));
            match how {
                0 => cut(&text, ..to).to_owned(),
                1 => format!("{}{}", cut(&text, ..from), cut(&text, to..)),
                2 => format!("{}{}", cut(&text, ..to), cut(&text, from..)),
                _ => text,
            }
        })
    }

    /// Markup of `text` with some tags (each with the text after it) swapped with the next:
    /// a bar before its list item, a close before its open.
    fn swapped(text: impl Strategy<Value = String>) -> impl Strategy<Value = String> {
        (text, vec(any::<Index>(), 1..8)).prop_map(|(text, swaps)| {
            let mut tags: Vec<String> = Vec::new();
            for c in text.chars() {
                if c == '<' || tags.is_empty() {
                    tags.push(String::new());
                }
                if let Some(tag) = tags.last_mut() {
                    tag.push(c);
                }
            }
            for swap in swaps {
                if tags.len() > 1 {
                    let at = swap.index(tags.len() - 1);
                    tags.swap(at, at + 1);
                }
            }
            tags.concat()
        })
    }

    /// One stretch of a Markdown line: source, rendered, whether rendering needs `StyledText`.
    fn markdown_span() -> impl Strategy<Value = (String, String, bool)> {
        let word = || "[a-zA-Z0-9äß中😀]{1,6}";
        let path = || "[a-z0-9_]{0,6}";
        let wrapped = |marker: &'static str, tag: &'static str| {
            word().prop_map(move |word| {
                (
                    format!("{marker}{word}{marker}"),
                    format!("<{tag}>{word}</{tag}>"),
                    true,
                )
            })
        };
        prop_oneof![
            4 => word().prop_map(|word| (word.clone(), word, false)),
            // Markers and markup that are neither.
            2 => select(vec![
                ("a<b", "a&lt;b"),
                ("x&y", "x&amp;y"),
                ("x   y", "x &nbsp;&nbsp;y"),
                ("\"q\">", "&quot;q&quot;&gt;"),
                ("snake_case_name", "snake_case_name"),
                ("a_b_", "a_b_"),
                ("2 * 3 * 4", "2 * 3 * 4"),
                ("a ** b", "a ** b"),
                ("~~", "~~"),
                ("~~no~~", "~~no~~"),
                ("2*3", "2*3"),
                ("Freund*innen", "Freund*innen"),
                ("*.*", "*.*"),
                ("[x](javascript:alert(1))", "[x](javascript:alert(1))"),
                ("[x](file:///etc/passwd)", "[x](file:///etc/passwd)"),
            ])
            .prop_map(|(source, rendered)| (source.to_owned(), rendered.to_owned(), false)),
            1 => wrapped("**", "b"),
            1 => wrapped("__", "b"),
            1 => wrapped("*", "i"),
            1 => wrapped("_", "i"),
            1 => wrapped("`", "tt"),
            // Code between fence marks on one line, also first on it.
            1 => wrapped("```", "tt"),
            1 => (word(), word()).prop_map(|(command, option)| (
                format!("``` {command} -{option}```"),
                format!("<tt>{command} -{option}</tt>"),
                true,
            )),
            1 => (word(), word()).prop_map(|(bold, italic)| (
                format!("**{bold} _{italic}_**"),
                format!("<b>{bold} <i>{italic}</i></b>"),
                true,
            )),
            1 => select(MARKERS.chars().chain(['[']).collect::<Vec<_>>())
                .prop_map(|marker| (format!("\\{marker}"), marker.to_string(), true)),
            1 => path().prop_map(|path| {
                let url = format!("https://example.org/{path}");
                (url.clone(), format!("<a href=\"{url}\">{url}</a>"), true)
            }),
            1 => (word(), path()).prop_map(|(label, path)| (
                format!("[{label}](https://example.org/{path})"),
                format!("<a href=\"piirit-ask:https://example.org/{path}\">{label}</a>"),
                true,
            )),
            1 => (word(), path()).prop_map(|(label, path)| (
                format!("[{label}](https://example.org/{path}_({label}))"),
                format!(
                    "<a href=\"piirit-ask:https://example.org/{path}_({label})\">{label}</a>"
                ),
                true,
            )),
            // Address that would end its own attribute, or the tag.
            1 => word().prop_map(|label| (
                format!("[{label}](https://example.org/'\"<>)"),
                format!("<a href=\"piirit-ask:https://example.org/%27%22%3C%3E\">{label}</a>"),
                true,
            )),
        ]
    }

    /// Line of text or heading, as [`markdown_span`]. Seven hashes are no heading.
    fn markdown_line() -> impl Strategy<Value = (String, String, bool)> {
        (0..=7_usize, vec(markdown_span(), 1..5)).prop_map(|(hashes, spans)| {
            let join = |part: fn(&(String, String, bool)) -> &str| {
                spans.iter().map(part).collect::<Vec<_>>().join(" ")
            };
            let (source, rendered) = (join(|span| &span.0), join(|span| &span.1));
            let styled = spans.iter().any(|span| span.2);
            let marks = "#".repeat(hashes);
            match hashes {
                0 => (source, rendered, styled),
                1..=6 => (
                    format!("{marks} {source}"),
                    format!("<b>{rendered}</b>"),
                    true,
                ),
                _ => (
                    format!("{marks} {source}"),
                    format!("{marks} {rendered}"),
                    styled,
                ),
            }
        })
    }

    /// Words no language word: fence marks before them still open or close a block.
    const WORDS: &str = "[a-z0-9]{1,6} [a-z0-9;=]{1,6}";

    /// Code block without its closing fence: source, rendered, closing marks and words to put
    /// after them. Shown as typed, words after the opening marks first.
    fn markdown_code() -> impl Strategy<Value = (String, String, (String, Option<String>))> {
        let code = select(vec![
            ("**x** _y_", "**x** _y_"),
            ("<b> & \"", "&lt;b&gt; &amp; &quot;"),
            ("# https://example.org/", "# https://example.org/"),
            ("let é = 😀;", "let é = 😀;"),
            // Fences of other marks, or fewer.
            ("``` ls", "``` ls"),
            ("~~~", "~~~"),
            ("", ""),
        ]);
        let opener = prop_oneof![
            select(vec![
                "````",
                "~~~~",
                "````rust",
                "  ````",
                "````c++ ",
                "~~~~objective-c",
                "````` .env_1#",
            ])
            .prop_map(|marks| (marks.to_owned(), None)),
            (select(vec!["````", "~~~~ ", "`````"]), WORDS)
                .prop_map(|(marks, words)| (format!("{marks}{words}"), Some(words))),
        ];
        (opener, vec(code, 1..4), proptest::option::of(WORDS)).prop_map(
            |((opener, first), lines, after)| {
                let (typed, drawn): (Vec<&str>, Vec<&str>) = lines.into_iter().unzip();
                let drawn: Vec<&str> = first.iter().map(String::as_str).chain(drawn).collect();
                let marks: String = opener.chars().filter(|c| matches!(c, '`' | '~')).collect();
                (
                    format!("{opener}\n{}", typed.join("\n")),
                    format!("<pre>{}</pre>", drawn.join("\n")),
                    (marks, after),
                )
            },
        )
    }

    /// Markdown written by the rules, and the `StyledText` it should become (empty: nothing
    /// to style). Last code block in a message may stay open.
    fn markdown_text() -> impl Strategy<Value = (String, String)> {
        // No fences, all of the line shown: two marks, code closed on its line.
        let no_fence = prop_oneof![
            select(vec!["``", "~~", "~~ ~~"]).prop_map(|marks| (marks.to_owned(), None)),
            "[a-z0-9]{1,6}"
                .prop_map(|code| (format!("```{code}```"), Some(format!("<tt>{code}</tt>")))),
        ]
        .prop_map(|(source, code)| {
            let styled = code.is_some();
            (source.clone(), code.unwrap_or(source), styled, None)
        });
        let block = prop_oneof![
            6 => markdown_line().prop_map(|(source, rendered, styled)| (source, rendered, styled, None)),
            2 => no_fence,
            2 => markdown_code().prop_map(|(source, rendered, after)| (source, rendered, true, Some(after))),
        ];
        (vec(block, 1..5), any::<bool>()).prop_map(|(blocks, closed)| {
            let (mut source, mut rendered) = (String::new(), String::new());
            let mut after_code = false;
            for (index, (block, drawn, _, code)) in blocks.iter().enumerate() {
                if index > 0 {
                    source.push('\n');
                    // `<pre>` breaks the line itself.
                    if !after_code && code.is_none() {
                        rendered.push_str("<br>");
                    }
                }
                source.push_str(block);
                rendered.push_str(drawn);
                after_code = code.is_some();
                if let Some((marks, after)) =
                    code.as_ref().filter(|_| closed || index + 1 < blocks.len())
                {
                    source.push('\n');
                    source.push_str(marks);
                    // Words after the closing marks: text again.
                    if let Some(after) = after {
                        source.push_str(after);
                        rendered.push_str(after);
                        after_code = false;
                    }
                }
            }
            if blocks.iter().any(|block| block.2) {
                (source, rendered)
            } else {
                (source, String::new())
            }
        })
    }

    /// Link with content and tracking parameters mixed, and the link without the trackers.
    fn link() -> impl Strategy<Value = (String, String)> {
        /// Parameters only these sites track, as `links.rs` lists them. `ref` also names
        /// Amazon's path segment.
        const SITES: &[(&str, &[&str])] = &[
            ("www.youtube.com", &["si"]),
            ("music.youtube.com", &["si"]),
            ("m.facebook.com", &["__tn__", "ref"]),
            ("smile.amazon.de", &["tag", "pf_rd_r", "ref"]),
            ("www.amazon.co.uk", &["tag", "pf_rd_r", "ref"]),
            // Same words, other sites.
            ("example.org", &[]),
            ("notamazon.example", &[]),
            ("youtube.com.example", &[]),
            ("notyoutube.com", &[]),
            ("ada@sub.example.co.uk:8080", &[]),
            ("bücher.example", &[]),
        ];
        let value = || "[a-zA-Z0-9]{0,6}";
        // Some(name): gone where `tracked` says so. None: gone everywhere.
        let param = prop_oneof![
            // Names no rule lists.
            3 => (select(vec!["id", "v", "q", "page", "lang"]), value())
                .prop_map(|(name, value)| (format!("{name}={value}"), Some(""))),
            2 => (select(vec!["si", "__tn__", "tag", "pf_rd_r", "ref"]), value())
                .prop_map(|(name, value)| (format!("{name}={value}"), Some(name))),
            2 => (
                select(vec![
                    "fbclid",
                    "gclid",
                    "utm_source",
                    "UTM_Medium",
                    "mtm_campaign",
                    "_hsenc",
                    "pk_kwd",
                ]),
                value(),
            )
                .prop_map(|(name, value)| (format!("{name}={value}"), None)),
            1 => select(vec!["utm_term", ""]).prop_map(|param| (param.to_owned(), None)),
        ];
        (
            select(vec!["https", "http"]),
            select(SITES),
            // Brackets a link opens are its own.
            "(/[a-z0-9_-]{1,5}){0,3}(/Joe's_\\(bar\\))?",
            // Amazon's click source, a path segment.
            proptest::option::of("/ref=[a-z0-9_]{1,5}"),
            vec(param, 0..6),
            // `?` and trackers after `#` are the fragment's own: app routes too.
            prop_oneof![
                Just(String::new()),
                "#[a-z0-9=&?_]{0,7}z",
                "#(/[a-z0-9_-]{1,5}){1,2}\\?(utm_source|fbclid|si|ref)=[a-z0-9]{0,4}(&(gclid|tag)=[a-z0-9]{0,3})?z",
            ],
        )
            .prop_map(|(scheme, (host, tracked), path, click, params, fragment)| {
                let query = |cleaned: bool| {
                    let params: Vec<&str> = params
                        .iter()
                        .filter(|(_, name)| {
                            !cleaned || name.is_some_and(|name| !tracked.contains(&name))
                        })
                        .map(|(param, _)| param.as_str())
                        .collect();
                    if params.is_empty() {
                        String::new()
                    } else {
                        format!("?{}", params.join("&"))
                    }
                };
                let click = click.unwrap_or_default();
                let kept_click = if tracked.contains(&"ref") && host.contains("amazon") {
                    ""
                } else {
                    click.as_str()
                };
                (
                    format!("{scheme}://{host}{path}{click}{}{fragment}", query(false)),
                    format!(
                        "{scheme}://{host}{path}{kept_click}{}{fragment}",
                        query(true)
                    ),
                )
            })
    }

    /// Prose with links in it, the prose with them cleaned, and where the links are.
    fn prose() -> impl Strategy<Value = (String, String, Vec<(usize, usize)>)> {
        // No `:`, `/`: a word is never a link.
        let word = "[a-zA-Z0-9.,()<>\"'äß😀-]{1,8}".prop_map(|word| (word.clone(), word, None));
        let around = select(vec![
            ("", ""),
            ("(", ")"),
            ("", "."),
            ("", ","),
            ("<", ">"),
            ("\"", "\""),
            ("'", "'."),
            ("“", "”"),
            ("„", "“,"),
            ("«", "»"),
            ("[", "]"),
            ("(", ")!"),
        ]);
        // Trailing `?` is the sentence's, not the link's.
        let whole = link().prop_filter("ends in `?`", |(url, _)| !url.ends_with('?'));
        let linked = (whole, around).prop_map(|((url, cleaned), (before, after))| {
            (
                format!("{before}{url}{after}"),
                format!("{before}{cleaned}{after}"),
                Some((before.len(), before.len() + url.len())),
            )
        });
        let tokens = vec(
            (
                prop_oneof![2 => word, 1 => linked],
                select(vec![" ", "\n", "\t", "\u{a0}", "\u{3000}"]),
            ),
            0..8,
        );
        // Message may end right after a link and its punctuation.
        (tokens, any::<bool>()).prop_map(|(tokens, bare_end)| {
            let (mut text, mut cleaned, mut spans) = (String::new(), String::new(), Vec::new());
            for ((source, clean, span), gap) in tokens {
                if let Some((start, end)) = span {
                    spans.push((text.len() + start, text.len() + end));
                }
                text.push_str(&source);
                text.push_str(gap);
                cleaned.push_str(&clean);
                cleaned.push_str(gap);
            }
            if bare_end {
                text.pop();
                cleaned.pop();
            }
            (text, cleaned, spans)
        })
    }

    /// Shown in no generated mail: only hidden parts hold it.
    const UNSEEN: char = 'θ';

    /// Where a tag breaks the line in what [`mail`] expects.
    const BREAK: char = '\u{1}';

    /// Lines with words on them, word by word. ASCII gaps only: no-break space left in text
    /// shows.
    fn worded<'text>(lines: impl Iterator<Item = &'text str>) -> Vec<String> {
        lines
            .map(|line| line.split_ascii_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|line| !line.is_empty())
            .collect()
    }

    /// Character reference in mail, and what a reader sees of it.
    fn mail_entity() -> impl Strategy<Value = (String, String)> {
        select(vec![
            ("&amp;", "&"),
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&#39;", "'"),
            ("&apos;", "'"),
            ("&nbsp;", " "),
            ("&#10;", "\n"),
            // Core's apostrophe, Word's, mail's.
            ("&#x27;", "'"),
            ("&#146;", "\u{2019}"),
            ("&#8217;", "\u{2019}"),
            ("&rsquo;", "\u{2019}"),
            ("&Eacute;", "É"),
            ("&#x1F600;", "😀"),
            ("&#xD800;", "\u{fffd}"),
            // Escaped entity: decoded once.
            ("&amp;lt;", "&lt;"),
            ("&amp;amp;", "&amp;"),
            ("&amp;#39;", "&#39;"),
            ("&bogus;", "&bogus;"),
            ("&#+39;", "&#+39;"),
        ])
        .prop_map(|(entity, c)| (entity.to_owned(), c.to_owned()))
    }

    /// What may stand in a tag after its name.
    fn mail_attributes() -> impl Strategy<Value = &'static str> {
        select(vec![
            "",
            " class=\"x\"",
            " href=\"https://e.org/?a=1&amp;b=2\"",
            " /",
            "\n",
            // Markup and quotes in a value are the value's.
            " title='<!-- θ'",
            " alt=\"a > <script\"",
            " title=it's",
        ])
    }

    /// Part of a mail no reader sees: `head`, `script`, `style`, comment.
    fn mail_unseen() -> impl Strategy<Value = (String, String)> {
        let hidden = (
            select(vec![
                ("head", "HEAD"),
                ("script", "script"),
                ("STYLE", "style"),
            ]),
            mail_attributes(),
            "[θ{};=< ]{0,10}",
        )
            .prop_map(|((open, close), attributes, unseen)| {
                (
                    format!("<{open}{attributes}>{unseen}</{close}>"),
                    String::new(),
                )
            });
        // `>` ends no comment: Outlook's `<!--[if mso]>...<![endif]-->`.
        let comment = prop_oneof![
            "[θ a-z-]{0,10}".prop_map(|unseen| format!("<!--{unseen}-->")),
            "[θ a-z]{1,3}[θ a-z<>!\\[\\]]{0,10}".prop_map(|unseen| format!("<!--{unseen}-->")),
            select(vec!["<!-->", "<!--->"]).prop_map(str::to_owned),
        ]
        .prop_map(|comment| (comment, String::new()));
        prop_oneof![hidden, comment]
    }

    /// Mail HTML and the lines of words a reader should see of it.
    fn mail() -> impl Strategy<Value = (String, Vec<String>)> {
        // `>` alone is text.
        let word = "[a-zA-Z0-9.,:;!?>äß中😀]{1,8}".prop_map(|word| (word.clone(), word));
        // `<` before a space opens no tag: "3 < 4".
        let space = select(vec![
            (" ", " "),
            ("\n", "\n"),
            ("\t", "\t"),
            ("\r\n", "\r\n"),
            ("< ", "< "),
        ])
        .prop_map(|(space, seen)| (space.to_owned(), seen.to_owned()));
        let entity = mail_entity();
        let tag = (
            // `header` is not `head`.
            select(vec![
                "b",
                "I",
                "span",
                "a",
                "p",
                "DIV",
                "br",
                "hr",
                "li",
                "h1",
                "header",
                "td",
                "TH",
                "blockquote",
                "table",
            ]),
            mail_attributes(),
            any::<bool>(),
        )
            .prop_map(|(name, attributes, closing)| {
                let tag = if closing {
                    format!("</{name}>")
                } else {
                    format!("<{name}{attributes}>")
                };
                // Break tags and blocks either way; a cell parts words.
                let seen = match name {
                    "br" | "hr" | "p" | "DIV" | "li" | "h1" | "blockquote" => BREAK,
                    "td" | "TH" => ' ',
                    _ => return (tag, String::new()),
                };
                (tag, seen.to_string())
            });
        let pieces = vec(
            prop_oneof![
                4 => word,
                3 => space,
                3 => tag,
                1 => entity,
                2 => mail_unseen(),
            ],
            0..24,
        );
        // Tag cut off by the end of the mail: text. Comment cut off: comment.
        let cut = select(vec![
            ("", ""),
            ("", ""),
            ("<b", "<b"),
            ("</p", "</p"),
            ("<a href=\"x", "<a href=\"x"),
            ("<!-- θ<p>θ</p>", ""),
        ]);
        (pieces, cut).prop_map(|(pieces, (cut, cut_seen))| {
            let (source, seen): (Vec<String>, Vec<String>) = pieces.into_iter().unzip();
            let (source, seen) = (source.concat() + cut, seen.concat() + cut_seen);
            // Markup: tags break lines, its newlines are spaces. None: newlines as typed.
            let lines = if source.contains('<') {
                worded(seen.split(BREAK))
            } else {
                worded(seen.lines())
            };
            (source, lines)
        })
    }

    /// `text` as core's escaper writes it into HTML.
    fn escaped(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#x27;")
    }

    /// Lines of a message, and the HTML part core keeps of it once it cuts the text.
    fn long_message() -> impl Strategy<Value = (Vec<String>, String)> {
        let word = "[a-zA-Z0-9.,;#'\"&<>äß中😀-]{1,8}";
        vec(vec(word, 0..5), 1..8).prop_map(|lines| {
            let lines: Vec<String> = lines.iter().map(|words| words.join(" ")).collect();
            let mut body = String::new();
            for line in &lines {
                body.push_str(&escaped(line));
                body.push_str("<br/>\n");
            }
            let html = format!(
                "<!DOCTYPE html>\n<html><head>\n\
                 <meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\" />\n\
                 </head><body dir=\"auto\" style=\"unicode-bidi: plaintext\">\n\
                 {body}</body></html>\n"
            );
            (lines, html)
        })
    }

    /// Number, unit, unit's bytes.
    type Amount = (u32, &'static str, u64);

    /// One relay as the core reports it.
    #[derive(Debug, Clone)]
    struct Relay {
        name: String,
        /// Colour, and whether it is written before `dot`.
        dot: Option<(&'static str, bool)>,
        words: Vec<String>,
        /// Percent, then used and limit.
        quota: Option<(u32, [Amount; 2])>,
        /// Off the core's shape, read the same: spaces around name, bar a `span`.
        loose: bool,
    }

    impl Relay {
        fn html(&self) -> String {
            let dot = match self.dot {
                Some((colour, true)) => format!("<span class=\"{colour} dot\"></span> "),
                Some((colour, false)) => format!("<span class=\"dot {colour}\"></span> "),
                None => String::new(),
            };
            let (tag, pad) = if self.loose {
                ("span", " ")
            } else {
                ("div", "")
            };
            let bar = self.quota.map_or_else(String::new, |(percent, _)| {
                format!(
                    "<ul class=\"quota-list\"><li>{}<div class=\"bar\">\
                     <{tag} class=\"progress grey\" style=\"width: {}%\">{percent}%</{tag}></div>\
                     </li></ul>",
                    self.quota_words(),
                    percent.min(100),
                )
            });
            let words = escaped(&self.words.join(" "));
            format!(
                "<li class=\"transport\">{dot}<b>{pad}{}{pad}:</b> {words}<br />{bar}</li>",
                self.name,
            )
        }

        fn quota_words(&self) -> String {
            self.quota.map_or_else(String::new, |(_, [used, limit])| {
                format!("{} {} of {} {} used", used.0, used.1, limit.0, limit.1)
            })
        }

        fn quota(&self) -> Option<Quota> {
            let (percent, [used, limit]) = self.quota?;
            Some(Quota {
                percent,
                text: self.quota_words(),
                used_bytes: u64::from(used.0) * used.2,
                limit_bytes: u64::from(limit.0) * limit.2,
            })
        }

        fn report(&self) -> TransportReport {
            TransportReport {
                domain: self.name.clone(),
                dot: self
                    .dot
                    .map_or_else(String::new, |(colour, _)| colour.to_owned()),
                status: self.words.join(" "),
                quota: self.quota(),
            }
        }
    }

    /// Relays of one profile, each under a name of its own.
    fn relays() -> impl Strategy<Value = Vec<Relay>> {
        let amount = || {
            (
                0..5000_u32,
                select(vec![
                    ("B", 1),
                    ("kB", 1000),
                    ("KiB", 1 << 10),
                    ("MB", 1_000_000),
                    ("MiB", 1 << 20),
                    ("GiB", 1 << 30),
                    ("TiB", 1_u64 << 40),
                ]),
            )
                .prop_map(|(number, (unit, bytes))| (number, unit, bytes))
        };
        let relay = (
            "[a-z]{1,6}\\.(org|net|example)",
            proptest::option::of((
                select(vec!["green", "yellow", "red", "grey"]),
                any::<bool>(),
            )),
            vec("[a-zA-Z0-9.:äß😀'&<>\"]{1,8}", 1..4),
            proptest::option::of((0..200_u32, [amount(), amount()])),
            any::<bool>(),
        );
        vec(relay, 1..4).prop_map(|relays| {
            relays
                .into_iter()
                .enumerate()
                .map(|(index, (name, dot, words, quota, loose))| Relay {
                    name: format!("r{index}.{name}"),
                    dot,
                    words,
                    quota,
                    loose,
                })
                .collect()
        })
    }

    /// Connectivity report in the core's shape.
    fn report_of(relays: &[Relay]) -> String {
        let blocks: String = relays.iter().map(Relay::html).collect();
        format!(
            "<html><body><h3>Incoming messages</h3><ul>{blocks}</ul>\
             <h3>Outgoing messages</h3><ul><li>Connected</li></ul></body></html>"
        )
    }

    proptest! {
        #![proptest_config(config())]

        #[test]
        fn any_text_renders_to_tags_of_ours_around_the_words_written(
            text in prop_oneof![soup(MARKDOWN), mangled(markdown_text().prop_map(|(source, _)| source))],
        ) {
            super::markdown(&text);
        }

        #[test]
        fn markdown_written_by_the_rules_becomes_its_tags((source, rendered) in markdown_text()) {
            prop_assert_eq!(render(&source), rendered);
        }

        #[test]
        fn any_text_keeps_all_but_what_cleaning_a_link_removes(
            text in prop_oneof![soup(LINKS), mangled(prose().prop_map(|(text, _, _)| text))],
        ) {
            super::links(&text);
        }

        #[test]
        fn a_link_keeps_what_it_points_at_and_loses_its_trackers((url, cleaned) in link()) {
            prop_assert_eq!(clean_url(&url), cleaned);
        }

        #[test]
        fn links_in_prose_are_found_where_they_are_and_cleaned_there((text, cleaned, spans) in prose()) {
            prop_assert_eq!(url_spans(&text), spans);
            prop_assert_eq!(clean_text(&text), cleaned);
        }

        #[test]
        fn any_html_comes_back_as_tidy_text(
            html in prop_oneof![
                soup(HTML),
                soup(LINES),
                mangled(mail().prop_map(|(source, _)| source)),
                swapped(mail().prop_map(|(source, _)| source)),
            ],
        ) {
            super::html(&html);
        }

        #[test]
        fn mail_keeps_its_words_line_by_line_and_loses_what_was_never_for_the_reader(
            (source, lines) in mail(),
        ) {
            let text = to_text(&source);
            prop_assert!(!text.contains(UNSEEN), "{text:?}");
            prop_assert_eq!(worded(text.lines()), lines);
        }

        #[test]
        fn a_long_message_comes_back_as_typed((lines, html) in long_message()) {
            let typed = worded(lines.iter().map(String::as_str));
            prop_assert_eq!(worded(to_text(&html).lines()), typed);
            // Without tags too: one line, escaped, gaps as mail writes them.
            for line in &lines {
                prop_assert_eq!(
                    worded(to_text(&escaped(line).replace(' ', "&nbsp;")).lines()),
                    worded([line.as_str()].into_iter())
                );
            }
        }

        #[test]
        fn any_report_is_read_the_same_way_for_the_rows_and_for_the_bar(
            report in prop_oneof![
                soup(REPORT),
                mangled(relays().prop_map(|relays| report_of(&relays))),
                swapped(relays().prop_map(|relays| report_of(&relays))),
            ],
            address in prop_oneof![soup(REPORT), Just("ada@example.org".to_owned())],
        ) {
            super::connectivity(&report, &address);
        }

        #[test]
        fn a_report_in_the_cores_shape_is_read_back_relay_by_relay(relays in relays()) {
            let report = report_of(&relays);
            let listed: Vec<TransportReport> = relays.iter().map(Relay::report).collect();
            prop_assert_eq!(transport_reports(&report), listed);
            for relay in &relays {
                // Configured address may differ in case from the name core writes.
                let address = format!("Ada@{}", relay.name.to_uppercase());
                prop_assert_eq!(quota_from_report(&report, &address), relay.quota());
            }
            // Sole relay is the profile's whatever its name; among several, only its own.
            let elsewhere = quota_from_report(&report, "ada@elsewhere.example");
            let expected = match relays.as_slice() {
                [only] => only.quota(),
                _ => None,
            };
            prop_assert_eq!(elsewhere, expected);
        }
    }
}
