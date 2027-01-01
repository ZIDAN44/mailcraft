//! What the text converter says of a run of text, as MailCraft has it say it: a small number for
//! each thing. It gives every word all that's said of it, one for each link, colour and `<b>` it's
//! in, copied; as things of their own (the converter's own `RichAnnotation`), a log whose lines
//! each leave a `<span style="color:…">` open took a second for two thousand lines, and minutes
//! for twenty thousand.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use html2text::Colour;
use html2text::render::{RichDecorator, TextDecorator};

/// One thing said of a run of text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(in crate::html) enum Said {
    #[default]
    Nothing,
    Link(String),
    Image(String),
    Italic,
    Bold,
    Strike,
    Code,
    Colour([u8; 3]),
    Behind([u8; 3]),
}

/// One of them, by its number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::html) struct Of(u32);

/// All that's said in a message, each once.
#[derive(Debug)]
pub(in crate::html) struct All {
    said: Vec<Said>,
    at: HashMap<Said, Of>,
}

impl Default for All {
    fn default() -> All {
        // (The converter's own default says nothing: the first.)
        All { said: vec![Said::Nothing], at: HashMap::from([(Said::Nothing, Of(0))]) }
    }
}

impl All {
    pub(super) fn of(&self, of: Of) -> &Said {
        self.said.get(of.0 as usize).unwrap_or(&Said::Nothing)
    }

    pub(in crate::html) fn say(&mut self, said: Said) -> Of {
        if let Some(of) = self.at.get(&said) {
            return *of;
        }
        // (More than there's a number for: nothing said.)
        let Ok(n) = u32::try_from(self.said.len()) else { return Of(0) };
        self.said.push(said.clone());
        self.at.insert(said, Of(n));
        Of(n)
    }
}

/// Writes what the converter's own [`RichDecorator`] does, and says it in numbers.
#[derive(Clone, Debug)]
pub(in crate::html) struct Marks {
    writes: RichDecorator,
    all: Rc<RefCell<All>>,
}

impl Marks {
    pub(in crate::html) fn new(all: &Rc<RefCell<All>>) -> Marks {
        Marks { writes: RichDecorator::new(), all: all.clone() }
    }

    fn say(&self, said: Said) -> Of {
        self.all.borrow_mut().say(said)
    }
}

impl TextDecorator for Marks {
    type Annotation = Of;

    fn decorate_link_start(&mut self, url: &str) -> (String, Of) {
        (self.writes.decorate_link_start(url).0, self.say(Said::Link(url.to_string())))
    }

    fn decorate_link_end(&mut self) -> String {
        self.writes.decorate_link_end()
    }

    fn decorate_em_start(&self) -> (String, Of) {
        (self.writes.decorate_em_start().0, self.say(Said::Italic))
    }

    fn decorate_em_end(&self) -> String {
        self.writes.decorate_em_end()
    }

    fn decorate_strong_start(&self) -> (String, Of) {
        (self.writes.decorate_strong_start().0, self.say(Said::Bold))
    }

    fn decorate_strong_end(&self) -> String {
        self.writes.decorate_strong_end()
    }

    fn decorate_strikeout_start(&self) -> (String, Of) {
        (self.writes.decorate_strikeout_start().0, self.say(Said::Strike))
    }

    fn decorate_strikeout_end(&self) -> String {
        self.writes.decorate_strikeout_end()
    }

    fn decorate_code_start(&self) -> (String, Of) {
        (self.writes.decorate_code_start().0, self.say(Said::Code))
    }

    fn decorate_code_end(&self) -> String {
        self.writes.decorate_code_end()
    }

    fn decorate_preformat_first(&self) -> Of {
        self.say(Said::Code)
    }

    fn decorate_preformat_cont(&self) -> Of {
        self.say(Said::Code)
    }

    fn decorate_image(&mut self, src: &str, title: &str) -> (String, Of) {
        (self.writes.decorate_image(src, title).0, self.say(Said::Image(src.to_string())))
    }

    fn header_prefix(&self, level: usize) -> String {
        self.writes.header_prefix(level)
    }

    fn quote_prefix(&self) -> String {
        self.writes.quote_prefix()
    }

    fn unordered_item_prefix(&self) -> String {
        self.writes.unordered_item_prefix()
    }

    fn ordered_item_prefix(&self, i: i64) -> String {
        self.writes.ordered_item_prefix(i)
    }

    fn make_subblock_decorator(&self) -> Marks {
        self.clone()
    }

    fn push_colour(&mut self, c: Colour) -> Option<Of> {
        Some(self.say(Said::Colour([c.r, c.g, c.b])))
    }

    fn pop_colour(&mut self) -> bool {
        true
    }

    fn push_bgcolour(&mut self, c: Colour) -> Option<Of> {
        Some(self.say(Said::Behind([c.r, c.g, c.b])))
    }

    fn pop_bgcolour(&mut self) -> bool {
        true
    }
}
