use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};
use proptest::prelude::*;

use super::*;

/// The tags a browser's parser reads.
#[derive(Default)]
struct Browser(RefCell<Vec<(String, bool)>>);

impl TokenSink for Browser {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let Token::TagToken(tag) = token else { return TokenSinkResult::Continue };
        let (name, end) = (tag.name.to_string(), tag.kind == TagKind::EndTag);
        self.0.borrow_mut().push((name.clone(), end));
        match name.as_str() {
            _ if end => TokenSinkResult::Continue,
            "script" => TokenSinkResult::RawData(RawKind::ScriptData),
            "textarea" | "title" => TokenSinkResult::RawData(RawKind::Rcdata),
            "style" | "xmp" | "iframe" | "noembed" | "noframes" => TokenSinkResult::RawData(RawKind::Rawtext),
            "plaintext" => TokenSinkResult::Plaintext,
            _ => TokenSinkResult::Continue,
        }
    }
}

fn browsers(html: &str) -> Vec<(String, bool)> {
    let tokens = Tokenizer::new(Browser::default(), TokenizerOpts::default());
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from(html));
    let _ = tokens.feed(&queue);
    tokens.end();
    tokens.sink.0.take()
}

fn ours(html: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    pieces(html, |tag, _| {
        if let Some(Tag { name, end, .. }) = tag {
            out.push((name.replace('\0', "\u{FFFD}"), end));
        }
        true
    });
    out
}

/// Found in review: a comment that ends at once (`<!-->`), a name with a `-` in it, a `</table>` in
/// what's read as a comment, and more, were read otherwise than the text converter reads them, and
/// a small message of tables one in another took minutes to open.
#[test]
fn tags_are_where_a_browser_reads_them() {
    for html in [
        "<!--><table>",
        "<!---><table>",
        "<!-- --!><table>",
        "<!-- a --b--><table>",
        "<table></table-x>",
        "<table></table\0>",
        "<title-x><table>",
        "<! </table><b>",
        "<? </table><b>",
        "</ </table><b>",
        "</><b>",
        "<1b><b>",
        "<![CDATA[</table>]]><b>",
        "<!doctype html \">\" ><b>",
        "<xmp></table></xmp><b>",
        "<iframe></table></iframe><b>",
        "<textarea><!--</textarea><table>",
        "<style></stylex></style ><b>",
        "<script><!--<script></script></table></script><b>",
        "<script><!--><script></script><b>",
        "<script><!--<script>--></script><b>",
        "<plaintext></plaintext><b>",
        "<a title=\">\" b='>'><b>",
        "<a \"><b>",
        "<a b=c\"><b>",
    ] {
        assert_eq!(ours(html), browsers(html), "{html:?}");
    }
}

/// A drawing's `<title/>` has no text; a page's has all up to its end.
#[test]
fn an_ended_tag_in_a_drawing_is_ended() {
    let names = |html: &str| ours(html).into_iter().map(|(n, end)| if end { format!("/{n}") } else { n }).collect::<Vec<_>>().join(" ");
    assert_eq!(names("<svg><title/><path/></svg><p>"), "svg title path /svg p");
    assert_eq!(names("<svg><style a=\"b\"/></svg><p>"), "svg style /svg p");
    assert_eq!(names("<svg/><title/><p>"), "svg title");
    assert_eq!(names("<svg><title a=b/></svg><p></title><b>"), "svg title /title b");
    assert_eq!(names("<svg><title>a<b></title></svg><p>"), "svg title /title /svg p");
}

proptest! {
    #[test]
    fn any_html_is_read_as_a_browser_reads_it(parts in prop::collection::vec(prop::sample::select(vec![
        "<", ">", "/", "!", "-", "--", "<!--", "-->", "--!>", "<!", "<?", "</", "=", "\"", "'", " ", "\n", "\r", "\0", "x", "1", "é", "&",
        "<table", "</table", "<b>", "</b>", "<a href=", "script", "<script", "</script", "<script>", "</script>", "<style>", "</style", "</style>",
        "<title>", "</title>", "<TEXTAREA>", "</textarea>", "<xmp>", "</xmp>", "<plaintext>", "<![CDATA[", "]]>", "<!doctype ",
    ]), 0..24)) {
        let html = parts.concat();
        prop_assert_eq!(ours(&html), browsers(&html), "{:?}", html);
    }
}
