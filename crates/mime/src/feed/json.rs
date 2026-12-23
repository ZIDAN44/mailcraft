//! JSON Feed (versions 1 and 1.1): the same items as RSS's and Atom's, in JSON.
//!
//! Read straight into what's kept, never as a tree: what isn't known is passed over, a value of
//! another kind than the format's (a number for an id, `null`) is taken as text or left out, and
//! items, authors and files are counted.

use std::fmt;
use std::marker::PhantomData;

use mailcraft_model::feed::{MAX_FILES, MAX_TEXT};
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use super::read::{Item, MAX_AUTHORS, MAX_LINE, MAX_READ, Read};
use super::text::{Kind, author, html, title};
use super::{NotAFeed, dates, links};
use crate::capped;

/// A text; a number as it's written; nothing for anything else.
#[derive(Default)]
struct Words(String);

/// An object read as `T`; `T`'s default for anything else.
#[derive(Default)]
struct Loose<T>(T);

/// The first `MOST` of a list; none of anything else.
struct Many<T, const MOST: usize>(Vec<T>);

impl<T, const MOST: usize> Default for Many<T, MOST> {
    fn default() -> Self {
        Many(Vec::new())
    }
}

/// What of a value of the wrong kind is passed over.
macro_rules! passed_over {
    ($($visit:ident: $kind:ty),*) => {
        $(fn $visit<E>(self, _: $kind) -> Result<Self::Value, E> { Ok(Self::Value::default()) })*
        fn visit_unit<E>(self) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
    };
}

fn past_list<'de, A: SeqAccess<'de>>(mut a: A) -> Result<(), A::Error> {
    while a.next_element::<IgnoredAny>()?.is_some() {}
    Ok(())
}

fn past_object<'de, A: MapAccess<'de>>(mut a: A) -> Result<(), A::Error> {
    while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}

impl<'de> Deserialize<'de> for Words {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Words;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a text")
            }
            fn visit_str<E>(self, s: &str) -> Result<Words, E> {
                Ok(Words(s.to_string()))
            }
            fn visit_string<E>(self, s: String) -> Result<Words, E> {
                Ok(Words(s))
            }
            fn visit_i64<E>(self, n: i64) -> Result<Words, E> {
                Ok(Words(n.to_string()))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Words, E> {
                Ok(Words(n.to_string()))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Words, E> {
                Ok(Words(n.to_string()))
            }
            passed_over!(visit_bool: bool);
            fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<Words, A::Error> {
                past_list(a).map(|()| Words::default())
            }
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<Words, A::Error> {
                past_object(a).map(|()| Words::default())
            }
        }
        d.deserialize_any(V)
    }
}

impl<'de, T: Deserialize<'de> + Default> Deserialize<'de> for Loose<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de> + Default> Visitor<'de> for V<T> {
            type Value = Loose<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object")
            }
            passed_over!(visit_bool: bool, visit_i64: i64, visit_u64: u64, visit_f64: f64, visit_str: &str);
            fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<Loose<T>, A::Error> {
                past_list(a).map(|()| Loose::default())
            }
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<Loose<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(a)).map(Loose)
            }
        }
        d.deserialize_any(V(PhantomData))
    }
}

impl<'de, T: Deserialize<'de>, const MOST: usize> Deserialize<'de> for Many<T, MOST> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T, const MOST: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const MOST: usize> Visitor<'de> for V<T, MOST> {
            type Value = Many<T, MOST>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list")
            }
            passed_over!(visit_bool: bool, visit_i64: i64, visit_u64: u64, visit_f64: f64, visit_str: &str);
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
                past_object(a).map(|()| Many::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while out.len() < MOST {
                    let Some(next) = a.next_element()? else { return Ok(Many(out)) };
                    out.push(next);
                }
                past_list(a).map(|()| Many(out))
            }
        }
        d.deserialize_any(V(PhantomData))
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Whole {
    version: Words,
    title: Words,
    home_page_url: Words,
    authors: Many<Loose<Author>, MAX_AUTHORS>,
    author: Loose<Author>,
    items: Many<Loose<Entry>, MAX_READ>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Author {
    name: Words,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Entry {
    id: Words,
    url: Words,
    external_url: Words,
    title: Words,
    content_html: Words,
    content_text: Words,
    summary: Words,
    date_published: Words,
    date_modified: Words,
    authors: Many<Loose<Author>, MAX_AUTHORS>,
    author: Loose<Author>,
    attachments: Many<Loose<Attached>, MAX_FILES>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Attached {
    url: Words,
    mime_type: Words,
    size_in_bytes: Words,
}

/// Whether `text` is JSON, as far as its start says.
pub(super) fn is_json(text: &str) -> bool {
    text.trim_start().starts_with('{')
}

/// The authors `many` gives (version 1.1's), else `one` (version 1's).
fn names(many: Many<Loose<Author>, MAX_AUTHORS>, one: Loose<Author>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in many.0.into_iter().chain([one]) {
        let name = author(capped(&a.0.name.0, MAX_LINE));
        if !name.is_empty() && !out.contains(&name) && out.len() < MAX_AUTHORS {
            out.push(name);
        }
    }
    out
}

/// The feed `text` holds, into `read`.
pub(super) fn read(text: &str, read: &mut Read) -> Result<(), NotAFeed> {
    let whole: Whole = serde_json::from_str(text).map_err(|_| {
        // One that breaks off says what it is at its start.
        if capped(text, 1000).contains("jsonfeed.org/version") { NotAFeed::Damaged } else { NotAFeed::Unknown }
    })?;
    if !whole.version.0.contains("jsonfeed.org/version") {
        return Err(NotAFeed::Unknown);
    }
    let base = read.url.clone();
    read.feed.title = title(capped(&whole.title.0, MAX_LINE), Kind::Plain);
    read.feed.site = links::web(&base, &whole.home_page_url.0).unwrap_or_default();
    let everyones = names(whole.authors, whole.author);
    for Loose(e) in whole.items.0 {
        let line = |w: Words| capped(&w.0, MAX_LINE).trim().to_string();
        let own = names(e.authors, e.author);
        // Its page, else the one it's about.
        let written = [line(e.url), line(e.external_url)].into_iter().find(|u| !u.is_empty()).unwrap_or_default();
        let text = |w: &Words, kind: Kind| html(capped(w.0.trim(), MAX_TEXT), kind, None, &mut 0);
        let mut item = Item {
            title: title(capped(&e.title.0, MAX_LINE), Kind::Plain),
            link: links::web(&base, &written).unwrap_or_default(),
            written,
            id: line(e.id),
            content: if e.content_html.0.trim().is_empty() { text(&e.content_text, Kind::Plain) } else { text(&e.content_html, Kind::Html) },
            summary: text(&e.summary, Kind::Plain),
            authors: if own.is_empty() { everyones.clone() } else { own },
            published: dates::parse(e.date_published.0.trim()).unwrap_or(0),
            updated: dates::parse(e.date_modified.0.trim()).unwrap_or(0),
            ..Default::default()
        };
        for Loose(a) in e.attachments.0 {
            item.file(&base, &a.url.0, Some(&a.mime_type.0), Some(&a.size_in_bytes.0));
        }
        let item = read.finish(item);
        read.feed.items.push(item);
    }
    Ok(())
}
