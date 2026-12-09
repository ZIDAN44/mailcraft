//! A title cut to a narrow box at whole words, as the calendar shows an event's (issue #206):
//! the window's Schedule view and the printed day and week share the rule.

/// `text` in whole words on at most `lines` lines, each as long as `fits` says one may be, with
/// "…" after the last word shown when more is left. Never cut inside a word: a word too long
/// for a line of its own ends the text before it, and where not even the first word fits
/// there's nothing (a plain box, its title on hover), or with `cut_first_word` as much of that
/// word as fits and "…" on a line (on paper, where nothing shows it otherwise), "…" alone where
/// none of it does.
pub fn whole_words(text: &str, lines: usize, cut_first_word: bool, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    if lines == 0 {
        return out;
    }
    let mut line = String::new();
    let mut shown = 0;
    while let Some(word) = words.get(shown) {
        let more = if line.is_empty() { (*word).to_string() } else { format!("{line} {word}") };
        if fits(&more) {
            line = more;
            shown += 1;
            continue;
        }
        // A word wider than a line of its own, or the last line full.
        if line.is_empty() || out.len() + 1 >= lines {
            break;
        }
        out.push(std::mem::take(&mut line));
    }
    if !line.is_empty() {
        out.push(line);
    }
    if shown >= words.len() {
        return out;
    }
    // More is left: "…" after the last word shown, as many of the last line's words before it as
    // leave it room (the line before when none do).
    while let Some(last) = out.pop() {
        let mut kept: Vec<&str> = last.split(' ').collect();
        while !kept.is_empty() {
            let cut = format!("{}…", kept.join(" "));
            if fits(&cut) {
                out.push(cut);
                return out;
            }
            kept.pop();
        }
    }
    match words.first() {
        Some(first) if cut_first_word => cut(first, &fits).into_iter().collect(),
        _ => out,
    }
}

/// As much of `word` as fits with "…" after it, "…" alone where none of it does; none where not
/// even that fits.
fn cut(word: &str, fits: &impl Fn(&str) -> bool) -> Option<String> {
    let mut kept = String::new();
    for c in word.chars() {
        kept.push(c);
        if !fits(&format!("{kept}…")) {
            kept.pop();
            break;
        }
    }
    let cut = format!("{kept}…");
    fits(&cut).then_some(cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fits when no longer than `n` characters.
    fn up_to(n: usize) -> impl Fn(&str) -> bool {
        move |s: &str| s.chars().count() <= n
    }

    #[test]
    fn cut_at_whole_words_with_an_ellipsis() {
        // All of it on a line, or over the lines it needs.
        assert_eq!(whole_words("Render farm", 1, false, up_to(20)), ["Render farm"]);
        assert_eq!(whole_words("Render farm", 3, false, up_to(7)), ["Render", "farm"]);
        // One line: the words that fit with "…" after them.
        assert_eq!(whole_words("Render farm", 1, false, up_to(7)), ["Render…"]);
        assert_eq!(whole_words("Render farm check", 2, false, up_to(7)), ["Render", "farm…"]);
        // Never a piece of a word: none where the first doesn't fit, the words before one too long.
        assert!(whole_words("Render farm", 3, false, up_to(5)).is_empty());
        assert!(whole_words("Render farm", 1, false, up_to(6)).is_empty(), "Render fits, Render… doesn't");
        assert_eq!(whole_words("Big Rendering day", 3, false, up_to(6)), ["Big…"]);
        // The line before takes the "…" when the last has no room for it.
        assert_eq!(whole_words("Mix Render farm", 2, false, up_to(6)), ["Mix…"]);
        // From the right: the "…" after the last word, where it's read last (the left on paper).
        assert_eq!(whole_words("חוות רינדור", 1, false, up_to(6)), ["חוות…"]);
        assert!(whole_words("", 2, false, up_to(6)).is_empty() && whole_words("Render", 0, true, up_to(6)).is_empty());
    }

    /// On paper, where nothing shows the title otherwise: as much of the first word as fits, "…"
    /// after it, where not even that word does; whole words wherever any fit.
    #[test]
    fn on_paper_the_first_word_is_cut_rather_than_left_out() {
        assert_eq!(whole_words("Render farm", 3, true, up_to(4)), ["Ren…"]);
        assert_eq!(whole_words("Render farm", 1, true, up_to(6)), ["Rende…"], "Render fits, Render… doesn't");
        assert_eq!(whole_words("Render farm", 1, true, up_to(1)), ["…"]);
        assert!(whole_words("Render farm", 1, true, up_to(0)).is_empty(), "no room even for …");
        assert_eq!(whole_words("Big Rendering day", 3, true, up_to(6)), ["Big…"]);
        assert_eq!(whole_words("Render farm", 3, true, up_to(7)), ["Render", "farm"]);
        assert_eq!(whole_words("חוות רינדור", 1, true, up_to(3)), ["חו…"]);
        assert!(whole_words("  ", 1, true, up_to(3)).is_empty(), "nothing to cut");
    }
}
