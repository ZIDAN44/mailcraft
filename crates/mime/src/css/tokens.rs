//! CSS parted into its tokens, as browsers part it (CSS Syntax): for the text an AI agent reads
//! ([`super::seen`], issue #255). What a string, an address or brackets hold is theirs, whatever
//! it looks like: a quote in `url(https://x/it's.png)`, a `}` in a string or a line that ends one
//! took the rules after them along, and what those hide came as seen.

/// A token. Names are in lower case where CSS makes no difference, their escapes read.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Tok {
    Ident(String),
    /// A name and its `(`, which it opens.
    Function(String),
    At(String),
    /// `#name`, and whether it could be an element's.
    Hash(String, bool),
    Str(String),
    /// `url(…)` without quotes.
    Url,
    /// A string its line ends, or an address with what it can't hold.
    Bad,
    /// A number and its unit (`%`; empty: none).
    Num(f32, String),
    Colon,
    Semi,
    Comma,
    Open(char),
    Close(char),
    Space,
    /// `<!--` or `-->`.
    Mark,
    Delim(char),
}

#[derive(Debug)]
struct Token {
    tok: Tok,
    /// Where it is in what was read.
    at: usize,
    end: usize,
    /// Of what opens brackets, the token that closes them ([`usize::MAX`]: none does); of what
    /// closes some, itself when they were never open.
    mate: usize,
}

/// CSS as its tokens.
#[derive(Debug)]
pub(super) struct Tokens<'s> {
    src: &'s str,
    all: Vec<Token>,
}

/// Numbers past this are as good as this.
const FAR: f32 = 1e9;

fn starts_name(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || !c.is_ascii()
}

fn in_name(c: char) -> bool {
    starts_name(c) || c.is_ascii_digit() || c == '-'
}

fn new_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{c}')
}

fn space(c: char) -> bool {
    new_line(c) || c == ' ' || c == '\t'
}

/// Where the reading is.
struct Reader<'s> {
    src: &'s str,
    at: usize,
}

impl Reader<'_> {
    fn peek(&self, n: usize) -> Option<char> {
        self.src.get(self.at..)?.chars().nth(n)
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn next_if(&mut self, is: impl Fn(char) -> bool) -> Option<char> {
        if is(self.peek(0)?) { self.next() } else { None }
    }

    /// Whether an escape is `n` characters on: a `\` that isn't at its line's end.
    fn escape_at(&self, n: usize) -> bool {
        self.peek(n) == Some('\\') && !self.peek(n + 1).is_some_and(new_line)
    }

    fn name_at(&self, n: usize) -> bool {
        match self.peek(n) {
            Some('-') => self.peek(n + 1).is_some_and(|c| starts_name(c) || c == '-') || self.escape_at(n + 1),
            Some(c) => starts_name(c) || self.escape_at(n),
            None => false,
        }
    }

    fn number_at(&self) -> bool {
        let digit = |n: usize| self.peek(n).is_some_and(|c| c.is_ascii_digit());
        let sign = usize::from(matches!(self.peek(0), Some('+' | '-')));
        digit(sign) || (self.peek(sign) == Some('.') && digit(sign + 1))
    }

    /// The character an escape stands for, past its `\`.
    fn escaped(&mut self) -> char {
        const NONE: char = '\u{fffd}';
        let mut code = None;
        for _ in 0..6 {
            let Some(d) = self.peek(0).and_then(|c| c.to_digit(16)) else { break };
            code = Some(code.unwrap_or(0u32) * 16 + d);
            self.next();
        }
        match code {
            Some(n) => {
                if self.next_if(|c| c == '\r').is_none() || self.peek(0) == Some('\n') {
                    self.next_if(space);
                }
                char::from_u32(n).filter(|c| *c != '\0').unwrap_or(NONE)
            }
            None => self.next().unwrap_or(NONE),
        }
    }

    fn name(&mut self) -> String {
        let mut name = String::new();
        loop {
            if let Some(c) = self.next_if(in_name) {
                name.push(c);
            } else if self.escape_at(0) {
                self.next();
                name.push(self.escaped());
            } else {
                return name;
            }
        }
    }

    fn number(&mut self) -> Tok {
        let start = self.at;
        let digits = |r: &mut Self| while r.next_if(|c| c.is_ascii_digit()).is_some() {};
        self.next_if(|c| c == '+' || c == '-');
        digits(self);
        if self.peek(0) == Some('.') && self.peek(1).is_some_and(|c| c.is_ascii_digit()) {
            self.next();
            digits(self);
        }
        if matches!(self.peek(0), Some('e' | 'E')) {
            let sign = usize::from(matches!(self.peek(1), Some('+' | '-')));
            if self.peek(1 + sign).is_some_and(|c| c.is_ascii_digit()) {
                self.next();
                self.next_if(|c| c == '+' || c == '-');
                digits(self);
            }
        }
        let n = self.src.get(start..self.at).and_then(|n| n.parse::<f32>().ok()).unwrap_or(0.0).clamp(-FAR, FAR);
        let unit = if self.name_at(0) { self.name().to_ascii_lowercase() } else { self.next_if(|c| c == '%').map(String::from).unwrap_or_default() };
        Tok::Num(n, unit)
    }

    /// A string, past its `quote`.
    fn string(&mut self, quote: char) -> Tok {
        let mut text = String::new();
        loop {
            match self.peek(0) {
                None => return Tok::Str(text),
                Some(c) if new_line(c) => return Tok::Bad,
                Some(c) => {
                    self.next();
                    if c == quote {
                        return Tok::Str(text);
                    }
                    if c != '\\' {
                        text.push(c);
                    } else if self.peek(0).is_some_and(new_line) {
                        // The line goes on.
                        if self.next() == Some('\r') {
                            self.next_if(|c| c == '\n');
                        }
                    } else if self.peek(0).is_some() {
                        text.push(self.escaped());
                    }
                }
            }
        }
    }

    /// An address without quotes, past its `url(`.
    fn address(&mut self) -> Tok {
        while self.next_if(space).is_some() {}
        let mut bad = false;
        // White space ends it: only its `)` can follow.
        let mut over = false;
        while let Some(c) = self.next() {
            match c {
                ')' => return if bad { Tok::Bad } else { Tok::Url },
                c if space(c) => over = true,
                '\\' if !self.peek(0).is_some_and(new_line) => {
                    self.escaped();
                    bad |= over;
                }
                '"' | '\'' | '(' | '\\' => bad = true,
                c => bad |= over || (c.is_control() && c != '\0'),
            }
        }
        if bad { Tok::Bad } else { Tok::Url }
    }

    /// The next token; `None` for a comment.
    fn token(&mut self, c: char) -> Option<Tok> {
        let rest = self.src.get(self.at..).unwrap_or("");
        if rest.starts_with("/*") {
            self.at += rest.get(2..).and_then(|r| r.find("*/")).map_or(rest.len(), |e| e + 4);
            return None;
        }
        if let Some(mark) = ["<!--", "-->"].into_iter().find(|m| rest.starts_with(m)) {
            self.at += mark.len();
            return Some(Tok::Mark);
        }
        if self.number_at() {
            return Some(self.number());
        }
        if self.name_at(0) {
            let name = self.name();
            if self.next_if(|c| c == '(').is_none() {
                return Some(Tok::Ident(name));
            }
            let name = name.to_ascii_lowercase();
            let quoted = || self.src.get(self.at..).unwrap_or("").trim_start_matches(space).starts_with(['"', '\'']);
            return Some(if name == "url" && !quoted() { self.address() } else { Tok::Function(name) });
        }
        self.next();
        Some(match c {
            c if space(c) => {
                while self.next_if(space).is_some() {}
                Tok::Space
            }
            '"' | '\'' => self.string(c),
            '#' if self.peek(0).is_some_and(in_name) || self.escape_at(0) => {
                let named = self.name_at(0);
                Tok::Hash(self.name(), named)
            }
            '@' if self.name_at(0) => Tok::At(self.name().to_ascii_lowercase()),
            ':' => Tok::Colon,
            ';' => Tok::Semi,
            ',' => Tok::Comma,
            '(' | '[' | '{' => Tok::Open(c),
            ')' | ']' | '}' => Tok::Close(c),
            c => Tok::Delim(c),
        })
    }
}

impl<'s> Tokens<'s> {
    pub(super) fn read(src: &'s str) -> Tokens<'s> {
        let mut r = Reader { src, at: 0 };
        let mut all: Vec<Token> = Vec::new();
        // What's open: the token, and what closes it.
        let mut open: Vec<(usize, char)> = Vec::new();
        while let Some(c) = r.peek(0) {
            let at = r.at;
            let Some(tok) = r.token(c) else { continue };
            let me = all.len();
            let mut mate = usize::MAX;
            match &tok {
                Tok::Function(_) | Tok::Open('(') => open.push((me, ')')),
                Tok::Open('[') => open.push((me, ']')),
                Tok::Open(_) => open.push((me, '}')),
                Tok::Close(c) => {
                    mate = me;
                    if let Some((opens, _)) = open.pop_if(|(_, closes)| closes == c) {
                        mate = opens;
                        if let Some(t) = all.get_mut(opens) {
                            t.mate = me;
                        }
                    }
                }
                _ => {}
            }
            all.push(Token { tok, at, end: r.at, mate });
        }
        mailcraft_model::work::steps(src.len());
        Tokens { src, all }
    }

    pub(super) fn whole(&self) -> Part<'_> {
        Part { of: self, from: 0, to: self.all.len() }
    }
}

/// Some of the tokens, one after another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Part<'t> {
    of: &'t Tokens<'t>,
    pub(super) from: usize,
    pub(super) to: usize,
}

impl<'t> Part<'t> {
    fn token(&self, i: usize) -> Option<&'t Token> {
        self.of.all.get(i).filter(|_| i >= self.from && i < self.to)
    }

    pub(super) fn get(&self, i: usize) -> Option<&'t Tok> {
        self.token(i).map(|t| &t.tok)
    }

    /// Whether an address in it is one of `data:`, which has in itself what it's of.
    pub(super) fn in_data(&self) -> bool {
        let is = |text: &str| text.trim_start().get(..5).is_some_and(|t| t.eq_ignore_ascii_case("data:"));
        (self.from..self.to).any(|i| match self.get(i) {
            Some(Tok::Str(s)) => is(s),
            // (Its text isn't read, nor its escapes.)
            Some(Tok::Url) => {
                let text = self.part(i, i + 1).text();
                text.contains('\\') || text.split_once('(').is_some_and(|(_, t)| is(t))
            }
            _ => false,
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.from >= self.to
    }

    pub(super) fn part(&self, from: usize, to: usize) -> Part<'t> {
        let to = to.min(self.to);
        Part { of: self.of, from: from.clamp(self.from, to.max(self.from)), to: to.max(self.from) }
    }

    /// Past the token at `i`, and past what it opens.
    pub(super) fn after(&self, i: usize) -> usize {
        match self.token(i) {
            Some(Token { tok: Tok::Function(_) | Tok::Open(_), mate, .. }) => mate.saturating_add(1).min(self.to),
            _ => i + 1,
        }
    }

    /// What's in the brackets opened at `i`.
    pub(super) fn inside(&self, i: usize) -> Part<'t> {
        self.part(i + 1, self.token(i).map_or(i + 1, |t| t.mate))
    }

    /// Whether what's opened at `i` is closed.
    pub(super) fn closed(&self, i: usize) -> bool {
        self.token(i).is_some_and(|t| t.mate < self.to)
    }

    /// Whether the token at `i` closes what was never opened.
    pub(super) fn stray(&self, i: usize) -> bool {
        self.token(i).is_some_and(|t| t.mate == i)
    }

    /// The first token from `i` that `is` one looked for, past those in brackets.
    pub(super) fn find(&self, mut i: usize, is: impl Fn(&Tok) -> bool) -> Option<usize> {
        while let Some(tok) = self.get(i) {
            if is(tok) {
                return Some(i);
            }
            i = self.after(i);
        }
        None
    }

    /// Without the white space around it.
    pub(super) fn trimmed(mut self) -> Part<'t> {
        while self.get(self.from) == Some(&Tok::Space) {
            self.from += 1;
        }
        while self.to.checked_sub(1).and_then(|i| self.get(i)) == Some(&Tok::Space) {
            self.to -= 1;
        }
        self
    }

    /// Its parts between commas.
    pub(super) fn listed(&self) -> Vec<Part<'t>> {
        let mut found = Vec::new();
        let mut from = self.from;
        while let Some(comma) = self.find(from, |t| *t == Tok::Comma) {
            found.push(self.part(from, comma).trimmed());
            from = comma + 1;
        }
        found.push(self.part(from, self.to).trimmed());
        found
    }

    /// Its tokens without white space, those in brackets as what opens them alone.
    pub(super) fn words(&self) -> Vec<usize> {
        let mut found = Vec::new();
        let mut i = self.from;
        while let Some(tok) = self.get(i) {
            if *tok != Tok::Space {
                found.push(i);
            }
            i = self.after(i);
        }
        found
    }

    /// The one token it is.
    pub(super) fn only(&self) -> Option<&'t Tok> {
        let me = self.trimmed();
        me.get(me.from).filter(|_| me.after(me.from) == me.to)
    }

    /// The one word it is, in lower case.
    pub(super) fn word(&self) -> Option<String> {
        match self.only()? {
            Tok::Ident(name) => Some(name.to_ascii_lowercase()),
            _ => None,
        }
    }

    /// As it's written.
    pub(super) fn text(&self) -> &'t str {
        let last = self.to.checked_sub(1).and_then(|i| self.token(i));
        self.token(self.from).zip(last).and_then(|(a, z)| self.of.src.get(a.at..z.end)).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(css: &str) -> Vec<Tok> {
        Tokens::read(css).all.into_iter().map(|t| t.tok).collect()
    }

    fn ident(t: &str) -> Tok {
        Tok::Ident(t.into())
    }

    #[test]
    fn css_is_parted_as_browsers_part_it() {
        assert_eq!(toks("a/**/b"), [ident("a"), ident("b")]);
        assert_eq!(toks(r"d\69 splay\:x"), [ident("display:x")]);
        assert_eq!(toks("url(it's.png);x"), [Tok::Bad, Tok::Semi, ident("x")]);
        assert_eq!(toks("url( a.png )x"), [Tok::Url, ident("x")]);
        assert_eq!(toks("url(a b)x"), [Tok::Bad, ident("x")]);
        assert_eq!(toks("url(https://x/*/a.png)x"), [Tok::Url, ident("x")]);
        assert_eq!(toks("url( 'a')"), [Tok::Function("url".into()), Tok::Space, Tok::Str("a".into()), Tok::Close(')')]);
        assert_eq!(toks("'a\nb"), [Tok::Bad, Tok::Space, ident("b")]);
        assert_eq!(toks("'a\\\nb\\27'"), [Tok::Str("ab'".into())]);
        assert_eq!(
            toks("-.5em+2 1e3% .1"),
            [
                Tok::Num(-0.5, "em".into()),
                Tok::Num(2.0, String::new()),
                Tok::Space,
                Tok::Num(1000.0, "%".into()),
                Tok::Space,
                Tok::Num(0.1, String::new())
            ]
        );
        assert_eq!(toks("#a#1a--x-->"), [Tok::Hash("a".into(), true), Tok::Hash("1a--x--".into(), false), Tok::Delim('>')]);
        assert_eq!(toks("--x"), [ident("--x")]);
        assert_eq!(toks("<!--@MEDIA"), [Tok::Mark, Tok::At("media".into())]);
        for junk in ["\\", "'\\", "url(\\", "#", "@", "-", "+.", "/*", "\\0", "\\\n", "é\\é", "1e", "((]"] {
            let _ = toks(junk);
        }
    }

    #[test]
    fn brackets_hold_what_they_open() {
        let all = Tokens::read("a(b,{c}),d]{e");
        let part = all.whole();
        assert_eq!(part.listed().iter().map(Part::text).collect::<Vec<_>>(), ["a(b,{c})", "d]{e"]);
        let open = part.find(0, |t| *t == Tok::Open('{')).unwrap();
        assert!(!part.closed(open) && part.inside(open).text() == "e" && part.stray(open - 1));
        let of = part.inside(0);
        assert_eq!((of.text(), of.words().len()), ("b,{c}", 3));
    }
}
