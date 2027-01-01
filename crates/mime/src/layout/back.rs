//! A layout written out as HTML ([`super::to_html`]) read back as it was written: each table, row
//! and cell in its place, the empty ones too, so it's written the same again. Read as anyone's
//! HTML is, a table with an empty cell was no columns, and a box over a picture came back as one
//! table more each time a draft was opened and saved.
//!
//! Only what MailCraft writes is read here, its texts marks in their places ([`EDITED`]); anything
//! else is `None`, for the reader of received mail.

use super::*;
use crate::css::{declarations, pick};
use crate::html::{Refs, attributes, decode_refs, marks::EDITED, tag_end};

/// `html` as the blocks it was written from, each text a line with its mark alone.
pub(crate) fn read_back(html: &str) -> Option<Vec<Block>> {
    let mut r = Reader { html, at: 0, cells: 0 };
    let blocks = r.blocks(0)?;
    (r.at >= html.len()).then_some(blocks)
}

struct Reader<'h> {
    html: &'h str,
    at: usize,
    cells: usize,
}

impl<'h> Reader<'h> {
    /// What comes next, past the line ends between tags, without going past it: a tag, `<` to
    /// before its `>`.
    fn next(&mut self) -> Option<&'h str> {
        let rest = self.html.get(self.at..)?;
        self.at += rest.len() - rest.trim_ascii_start().len();
        let end = tag_end(self.html.as_bytes(), self.at.checked_add(1)?)?;
        self.html.get(self.at..end).filter(|t| t.starts_with('<'))
    }

    fn take(&mut self, tag: &str) {
        self.at += tag.len() + 1;
    }

    /// The tag that comes next, when it's a `name`.
    fn open(&mut self, name: &str) -> Option<&'h str> {
        let tag = self.next().filter(|t| is(t, name))?;
        self.take(tag);
        Some(tag)
    }

    fn close(&mut self, name: &str) -> Option<()> {
        let tag = self.next()?;
        let named = tag.strip_prefix("</")?;
        self.take(tag);
        named.trim_ascii_end().eq_ignore_ascii_case(name).then_some(())
    }

    /// The texts and tables up to a tag that's neither, or the end.
    fn blocks(&mut self, depth: usize) -> Option<Vec<Block>> {
        if depth > MAX_DEPTH * 2 {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let rest = self.html.get(self.at..)?;
            let words = rest.get(..rest.find('<').unwrap_or(rest.len()))?;
            texts(words, &mut out)?;
            self.at += words.len();
            if self.at >= self.html.len() || !self.next().is_some_and(|t| is(t, "table")) {
                return Some(out);
            }
            out.push(Block::Table(self.table(depth)?));
        }
    }

    fn table(&mut self, depth: usize) -> Option<Table> {
        let tag = Tag::of(self.open("table")?)?;
        tag.only(&["cellpadding", "cellspacing", "border", "width", "align", "bgcolor", "background", "style"])?;
        let css = tag.css(&["border-collapse", "width", "margin", "border", "border-radius"])?;
        let width = tag.width("width")?;
        let mut t = Table {
            width,
            fit: width.is_none() && css.get("width").is_none(),
            align: tag.align()?,
            background: tag.color("bgcolor")?,
            background_image: tag.value("background").map(str::to_string),
            spacing: tag.count("cellspacing", 0..=MAX_ROOM)?.filter(|n| *n > 0),
            padding: tag.count("cellpadding", 0..=MAX_ROOM)?.filter(|n| *n > 0),
            radius: css.radius()?,
            border: css.line("border")?,
            beside: css.beside()?,
            ..Default::default()
        };
        // (A server that reads it as a browser does puts one around the rows.)
        let body = self.open("tbody").is_some();
        while self.open("tr").is_some() {
            let mut row = Vec::new();
            while let Some(td) = self.open("td") {
                row.push(self.cell(td, depth)?);
            }
            self.close("tr")?;
            t.rows.push(row);
        }
        if body {
            self.close("tbody")?;
        }
        self.close("table")?;
        let rows = t.rows.len();
        for (i, row) in t.rows.iter_mut().enumerate() {
            for c in row {
                c.rows = c.rows.min(u16::try_from(rows - i).unwrap_or(u16::MAX));
            }
        }
        Some(t)
    }

    fn cell(&mut self, td: &str, depth: usize) -> Option<Cell> {
        self.cells += 1;
        if self.cells > MAX_SHEET_CELLS {
            return None;
        }
        let tag = Tag::of(td)?;
        tag.only(&["valign", "width", "height", "colspan", "rowspan", "bgcolor", "align", "background", "style"])?;
        let css = tag.css(&["padding", "border-top", "border-right", "border-bottom", "border-left", "border-radius"])?;
        let mut c = Cell {
            width: tag.width("width")?,
            span: tag.count("colspan", 1..=MOST_COLUMNS)?.unwrap_or(1),
            rows: tag.count("rowspan", 1..=MOST_ROWS)?.unwrap_or(1),
            background: tag.color("bgcolor")?,
            align: tag.align()?,
            background_image: tag.value("background").map(str::to_string),
            padding: css.room()?,
            valign: match tag.value("valign")? {
                "top" => VAlign::Top,
                "middle" => VAlign::Middle,
                "bottom" => VAlign::Bottom,
                _ => return None,
            },
            height: tag.count("height", 0..=MAX_CELL_HEIGHT)?,
            radius: css.radius()?,
            borders: [css.line("border-top")?, css.line("border-right")?, css.line("border-bottom")?, css.line("border-left")?],
            ..Default::default()
        };
        // Boxes placed over what it holds: in one they're placed in.
        let over = self.next().is_some_and(|t| is(t, "div"));
        if over {
            let tag = Tag::of(self.open("div")?)?;
            tag.only(&["style"])?;
            (tag.css(&["position"])?.get("position") == Some("relative")).then_some(())?;
        }
        c.blocks = self.blocks(depth + 1)?;
        if over {
            while let Some(div) = self.open("div") {
                if c.overlays.len() >= MAX_OVERLAYS {
                    return None;
                }
                let placed = self.overlay(div, depth)?;
                c.overlays.push(placed);
            }
            self.close("div")?;
        }
        self.close("td")?;
        Some(c)
    }

    fn overlay(&mut self, div: &str, depth: usize) -> Option<Overlay> {
        let tag = Tag::of(div)?;
        tag.only(&["style"])?;
        let css = tag.css(&["position", "left", "right", "top", "bottom", "width", "background-color", "padding"])?;
        (css.get("position") == Some("absolute")).then_some(())?;
        let from = |near: &str, far: &str| match (css.number(near)?, css.number(far)?) {
            (Some(n), None) => Some((n, false)),
            (None, Some(n)) => Some((n, true)),
            _ => None,
        };
        let ((x, from_right), (y, from_bottom)) = (from("left", "right")?, from("top", "bottom")?);
        if x.abs() > MAX_OFFSET || y.abs() > MAX_OFFSET {
            return None;
        }
        let width = match css.get("width") {
            None => None,
            Some(w) => Some(wide(w.strip_suffix("px").unwrap_or(w))?),
        };
        let background = match css.get("background-color") {
            None => None,
            Some(c) => Some(color(c)?),
        };
        let blocks = self.blocks(depth + 1)?;
        self.close("div")?;
        Some(Overlay { x, y, from_right, from_bottom, width, background, blocks })
    }
}

/// The most columns and rows a cell is taken to span, as reading a message has it.
const MOST_COLUMNS: u16 = 50;
const MOST_ROWS: u16 = 1_000;

/// The marks in `words`, each a text; `None` when anything else is.
fn texts(words: &str, out: &mut Vec<Block>) -> Option<()> {
    for (i, part) in words.split(EDITED).enumerate() {
        if i % 2 == 0 {
            part.trim_ascii().is_empty().then_some(())?;
        } else {
            let text = format!("{EDITED}{part}{EDITED}");
            out.push(Block::Text(vec![vec![crate::Span { text, ..Default::default() }]]));
        }
    }
    words.matches(EDITED).count().is_multiple_of(2).then_some(())
}

fn is(tag: &str, name: &str) -> bool {
    tag.strip_prefix('<')
        .and_then(|t| t.get(..name.len()).zip(t.get(name.len()..)))
        .is_some_and(|(n, rest)| n.eq_ignore_ascii_case(name) && !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-'))
}

/// How wide `v` says: a number of pixels, or a share.
fn wide(v: &str) -> Option<Width> {
    match v.strip_suffix('%') {
        Some(share) => share.parse().ok().map(Width::Percent),
        None => v.parse().ok().map(Width::Px),
    }
}

/// A tag's attributes, by name.
struct Tag(Vec<(String, String)>);

impl Tag {
    fn of(tag: &str) -> Option<Tag> {
        let value = |v: std::ops::Range<usize>| Some(decode_refs(tag.get(v)?, Refs::Value).into_owned());
        attributes(tag).1.into_iter().map(|a| Some((a.name, value(a.value)?))).collect::<Option<Vec<_>>>().map(Tag)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn only(&self, names: &[&str]) -> Option<()> {
        self.0.iter().all(|(n, _)| names.contains(&n.as_str())).then_some(())
    }

    fn width(&self, name: &str) -> Option<Option<Width>> {
        self.value(name).map(wide).map_or(Some(None), |w| w.map(Some))
    }

    fn color(&self, name: &str) -> Option<Option<[u8; 3]>> {
        self.value(name).map(color).map_or(Some(None), |c| c.map(Some))
    }

    fn count(&self, name: &str, within: std::ops::RangeInclusive<u16>) -> Option<Option<u16>> {
        self.value(name).map(|v| v.parse().ok().filter(|n| within.contains(n))).map_or(Some(None), |n| n.map(Some))
    }

    fn align(&self) -> Option<Align> {
        match self.value("align") {
            None | Some("left") => Some(Align::Left),
            Some("center") => Some(Align::Center),
            Some("right") => Some(Align::Right),
            Some(_) => None,
        }
    }

    /// Its style, when it says nothing but of `props`.
    fn css(&self, props: &[&str]) -> Option<Css> {
        let style = self.value("style").unwrap_or_default();
        let css = declarations(style);
        let whole = css.len() == style.split(';').filter(|d| !d.trim().is_empty()).count();
        (whole && css.iter().all(|d| props.contains(&d.prop.as_str()))).then_some(Css(css))
    }
}

struct Css(Vec<crate::css::Decl>);

impl Css {
    fn get(&self, prop: &str) -> Option<&str> {
        pick(&self.0, prop)
    }

    /// A length in pixels.
    fn number(&self, prop: &str) -> Option<Option<i32>> {
        self.get(prop).map(px).map_or(Some(None), |n| n.map(Some))
    }

    /// A line: how wide, solid, its colour.
    fn line(&self, prop: &str) -> Option<Option<Line>> {
        let Some(said) = self.get(prop) else { return Some(None) };
        let mut parts = said.splitn(3, ' ');
        let width = px(parts.next()?).and_then(|w| u8::try_from(w).ok()).filter(|w| u32::from(*w) <= MAX_LINE)?;
        (parts.next() == Some("solid")).then_some(())?;
        Some(Some(Line { width, color: color(parts.next()?)? }))
    }

    fn radius(&self) -> Option<Option<u16>> {
        self.number("border-radius")?.map(u16::try_from).transpose().ok()
    }

    /// The room beside a table, right and left; `margin:0 auto` is its place in the middle.
    fn beside(&self) -> Option<[u16; 2]> {
        match self.get("margin") {
            None | Some("0 auto" | "0px auto") => Some([0, 0]),
            Some(m) => {
                let mut sides = m.split(' ').map(|p| if p == "0" { Some(0) } else { px(p).and_then(|n| u16::try_from(n).ok()) });
                let (_, right, _, left) = (sides.next()??, sides.next()??, sides.next()??, sides.next()??);
                Some([right, left])
            }
        }
    }

    /// The room inside a cell: one length for its sides, or one for each.
    fn room(&self) -> Option<Option<[u16; 4]>> {
        let Some(said) = self.get("padding") else { return Some(None) };
        let all: Vec<u16> = said.split(' ').map(|p| px(p).and_then(|n| u16::try_from(n).ok())).collect::<Option<_>>()?;
        match *all.as_slice() {
            [n] => Some(Some([n; 4])),
            [t, r, b, l] => Some(Some([t, r, b, l])),
            _ => None,
        }
    }
}

fn px(v: &str) -> Option<i32> {
    v.strip_suffix("px")?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::marks::EDITED;
    use crate::layout::write::frame;

    fn write(blocks: &[Block]) -> String {
        to_html(blocks, &mut |n| format!("{EDITED}{n}{EDITED}"))
    }

    fn page(html: &str) -> Vec<Block> {
        html_layout(&inline_css(html))
    }

    /// Every kind of mail the snapshots have, and the layouts a review found lost: written and read
    /// back, they're written the same again, through what's done to an original as it goes out.
    #[test]
    fn a_layout_is_written_the_same_again() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui-egui/src/tests/snapshots/mail");
        let mails = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "html"));
        let mut all: Vec<String> = mails.map(|p| std::fs::read_to_string(p).unwrap()).collect();
        assert!(all.len() > 5);
        all.extend([
            "<p>Hi</p><table width=\"100%\"><tr><td>Hello Ann</td><td>&nbsp;</td></tr></table><p>Regards</p>".into(),
            "<table align=\"center\"><tr><td>&nbsp;</td><td width=\"20\">a</td><td>b</td></tr></table>".into(),
            "<table align=\"right\" width=\"50%\"><tr><td style=\"border:1px solid #000\">word</td><td>&nbsp;</td></tr></table>".into(),
            "<div style=\"position:relative;width:300px\"><img src=\"cid:a@x\" width=\"300\"><div style=\"position:absolute;right:4px;top:10px;width:50%;background:#123456\">over</div></div>".into(),
            "<table background=\"https://x.example/a.png?b=1&amp;c='2'\" border=\"2\"><tr><td rowspan=\"2\" colspan=\"2\" style=\"padding:1px 2px 3px 4px;border-radius:6px\">a</td><td>b</td></tr><tr><td>c</td></tr></table>".into(),
        ]);
        let mut laid_out = 0;
        for html in all {
            let blocks = page(&html);
            laid_out += usize::from(!blocks.is_empty());
            let written = write(&blocks);
            let sent = crate::quote_html(&written, &[], &[]);
            let back = read_back(&sent).unwrap_or_else(|| panic!("{sent}"));
            assert_eq!(write(&back), written);
            assert_eq!(frame(&back, 0), frame(&blocks, 0));
            assert_eq!(text_blocks(&back).len(), text_blocks(&blocks).len());
            assert!(read_back(&sent.replace("<tr>", "<tbody><tr>").replace("</tr>", "</tr></tbody>")).is_none() || !sent.contains("</tr><tr>"));
        }
        assert!(laid_out > 10, "{laid_out}");
    }

    /// Seen in a browser: words at the left of a column went out centred, as the box around the
    /// newsletter is, and the line around a spreadsheet was drawn beside its cells' own.
    #[test]
    fn a_layout_looks_as_it_did() {
        let blocks = page("<center><table width=\"600\"><tr><td>Opening</td><td align=\"right\">24.00</td></tr></table></center>");
        let aligned: Vec<Align> = text_blocks(&blocks).into_iter().map(|(_, a)| a).collect();
        assert_eq!(aligned, [Align::Left, Align::Right]);
        let html = write(&blocks);
        assert!(html.contains(" align=\"left\">\u{E006}0") && html.contains(" align=\"right\">\u{E006}1"), "{html}");
        let lines = |cells: &str| write(&page(&format!("<table {cells}><tr><td>a</td><td>b</td></tr></table>"))).contains("border-collapse:collapse");
        assert!(lines("border=\"1\" style=\"border-collapse:collapse\""));
        assert!(!lines("border=\"1\" cellspacing=\"3\""));
    }

    /// Mail is anyone's: any cut of it, and what MailCraft doesn't write, is read without a fault.
    #[test]
    fn anything_else_is_left_to_the_reader_of_mail() {
        let html = write(&page("<table width=\"600\"><tr><td style=\"border:1px solid red\">a</td><td>b</td></tr></table>"));
        assert!(read_back(&html).is_some());
        for cut in 1..html.len() {
            for piece in [html.get(..cut), html.get(cut..)].into_iter().flatten() {
                let _ = read_back(piece);
            }
        }
        for other in [
            html.replace("solid #ff0000", "solid #ff0000;color:red"),
            html.replace("<td ", "<td onclick=\"x\" "),
            html.replace("<td ", "<td colspan=\"9999\" "),
            html.replace("</table>", ""),
            html.replace("<td", "<th"),
            format!("words{html}"),
            format!("{html}{EDITED}1"),
            "<table><tr><td valign=\"top\">".repeat(200),
        ] {
            assert!(read_back(&other).is_none(), "{other}");
        }
    }

    use proptest::prelude::*;

    fn width() -> impl Strategy<Value = Option<Width>> {
        prop_oneof![Just(None), (1u16..2_000).prop_map(|n| Some(Width::Px(n.into()))), (1u8..=100).prop_map(|n| Some(Width::Percent(n)))]
    }

    fn side() -> impl Strategy<Value = Align> {
        prop_oneof![Just(Align::Left), Just(Align::Center), Just(Align::Right)]
    }

    fn line() -> impl Strategy<Value = Option<Line>> {
        proptest::option::of((1u8..8, any::<[u8; 3]>()).prop_map(|(width, color)| Line { width, color }))
    }

    fn picture() -> impl Strategy<Value = Option<String>> {
        proptest::option::of("https://[a-z]{1,8}\\.example/[a-z0-9&=?;%+ '<>]{0,12}")
    }

    fn cell(blocks: impl Strategy<Value = Vec<Block>> + Clone + 'static) -> impl Strategy<Value = Cell> {
        let over = (-900i32..900, -900i32..900, any::<(bool, bool)>(), width(), proptest::option::of(any::<[u8; 3]>()), blocks.clone());
        let over = over.prop_map(|(x, y, (from_right, from_bottom), width, background, blocks)| Overlay {
            x,
            y,
            from_right,
            from_bottom,
            width,
            background,
            blocks,
        });
        let look = (width(), 1u16..4, 1u16..3, proptest::option::of(any::<[u8; 3]>()), side(), picture());
        let edges = (proptest::option::of(any::<[u8; 4]>()), proptest::option::of(1u16..40), [line(), line(), line(), line()]);
        let stands = (prop_oneof![Just(VAlign::Top), Just(VAlign::Middle), Just(VAlign::Bottom)], proptest::option::of(0..MAX_CELL_HEIGHT), beside());
        (look, edges, stands, blocks, proptest::collection::vec(over, 0..3)).prop_map(
            |(look, (padding, radius, borders), stands, blocks, overlays)| {
                let (valign, height, beside) = stands;
                let (width, span, rows, background, align, background_image) = look;
                let padding = padding.map(|p| p.map(u16::from));
                Cell { width, span, rows, background, align, background_image, padding, valign, height, radius, borders, beside, blocks, overlays }
            },
        )
    }

    fn beside() -> impl Strategy<Value = [u16; 2]> {
        prop_oneof![3 => Just([0, 0]), 1 => [0u16..60, 0u16..60]]
    }

    fn blocks() -> impl Strategy<Value = Vec<Block>> {
        let text = Just(Block::Text(vec![vec![crate::Span { text: "a".into(), ..Default::default() }]]));
        let leaf = proptest::collection::vec(text.clone(), 0..2);
        leaf.prop_recursive(3, 30, 3, move |inner| {
            let rows = proptest::collection::vec(proptest::collection::vec(cell(inner.boxed()), 0..4), 0..4);
            let look = (width(), side(), proptest::option::of(any::<[u8; 3]>()), picture(), line(), any::<bool>(), proptest::option::of(1u16..40));
            let room = || proptest::option::of(0u16..40);
            let table = (look, room(), room(), beside(), rows).prop_map(|(look, spacing, padding, beside, rows)| {
                let (width, align, background, background_image, border, fit, radius) = look;
                Block::Table(Table { width, align, background, background_image, border, rows, spacing, padding, fit, radius, beside })
            });
            proptest::collection::vec(prop_oneof![text.clone(), table], 0..4)
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]

        /// Any layout at all, written and read back, is the same with all it says, its texts in order.
        #[test]
        fn any_layout_is_written_the_same_again(blocks in blocks()) {
            let written = write(&blocks);
            let back = read_back(&written);
            prop_assert!(back.is_some(), "{written}");
            let back = back.unwrap_or_default();
            prop_assert_eq!(write(&back), written);
            prop_assert_eq!(frame(&back, 0), frame(&blocks, 0));
            prop_assert_eq!(text_blocks(&back).len(), text_blocks(&blocks).len());
        }
    }
}
