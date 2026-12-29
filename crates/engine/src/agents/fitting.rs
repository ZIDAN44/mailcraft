//! What one answer to an AI agent holds: at most [`TEXT_MAX`] characters or little over, whatever
//! others put in what it reads (a message to ten thousand people, a meeting with as many guests),
//! and where the rest starts.

use serde_json::Value;

use super::TEXT_MAX;

/// How many items of an answer to give, and from which on.
pub type Page = (usize, usize);

/// A page of `all` (of `total` items), each as `made` makes it: as many as `page` asks for and an
/// answer has room for, the first whatever it holds; and the `offset` the next page starts at,
/// when there's one. Those before the page aren't made: the last of a big folder's pages would
/// take as long as all of them together.
pub fn fitting<T>(all: impl Iterator<Item = T>, total: usize, (limit, offset): Page, made: impl FnMut(T) -> Value) -> (Vec<Value>, Option<usize>) {
    let mut room = TEXT_MAX;
    let mut items = in_room(all.skip(offset).take(limit).map(made), &mut room, true);
    items.shrink_to_fit();
    let next = offset.saturating_add(items.len());
    let more = !items.is_empty() && next < total;
    (items, more.then_some(next))
}

/// `all` as far as there's `room` for it (characters of the answer), which it takes; the first
/// whatever it holds, when `first` says so.
pub(super) fn in_room(all: impl Iterator<Item = Value>, room: &mut usize, first: bool) -> Vec<Value> {
    let mut items = Vec::new();
    for item in all {
        let holds = item.to_string().chars().count().saturating_add(1);
        if holds > *room && !(first && items.is_empty()) {
            break;
        }
        *room = room.saturating_sub(holds);
        items.push(item);
    }
    items
}

/// `text`, cut to `most` characters: said by its end, `[…]`.
pub fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}[…]", text.get(..at).unwrap_or_default()),
        None => text.to_string(),
    }
}

/// The answer `v` with `nextOffset`, when there's a next page.
pub fn with_next(mut v: Value, next: Option<usize>) -> Value {
    if let Some(next) = next {
        v["nextOffset"] = next.into();
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Every item is come to, page after page, and no page holds more than an answer may, but for
    /// one item that does by itself.
    #[test]
    fn pages_hold_what_fits_and_go_on_to_the_end() {
        let sizes = [10, TEXT_MAX * 2, 40_000, 40_000, 40_000, 5, 5, 5];
        let made = std::cell::RefCell::new(Vec::new());
        let item = |(n, size): (usize, &usize)| {
            made.borrow_mut().push(n);
            json!({"n": n, "text": "é".repeat(*size)})
        };
        let all = || sizes.iter().enumerate();
        let (mut at, mut seen, mut pages) = (Some(0), Vec::new(), 0);
        while let Some(offset) = at {
            let (items, next) = fitting(all(), sizes.len(), (4, offset), item);
            let held: usize = items.iter().map(|i| i.to_string().chars().count()).sum();
            assert!(made.take().iter().all(|n| *n >= offset), "one before the page made for nothing");
            assert!(held <= TEXT_MAX || items.len() == 1, "{held}");
            seen.extend(items.iter().map(|i| i["n"].as_u64().unwrap() as usize));
            (at, pages) = (next, pages + 1);
        }
        assert_eq!((seen, pages), ((0..sizes.len()).collect(), 4));
        assert_eq!(fitting(all(), sizes.len(), (0, 2), item), (Vec::new(), None), "none asked for: no page after it, for ever");
        assert_eq!(fitting(all(), sizes.len(), (5, 99), item), (Vec::new(), None));
    }

    #[test]
    fn a_long_text_is_cut_and_says_so() {
        assert_eq!((cut("éàü", 3).as_str(), cut("éàüx", 3).as_str(), cut("", 0).as_str()), ("éàü", "éàü[…]", ""));
    }
}
