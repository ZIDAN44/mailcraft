//! Whether what someone wrote says a file goes with it ("see attached"), for the reminder before
//! a message that says so goes with nothing attached (issue #406), as Outlook's: the words for it
//! in each language MailCraft is in, looked for in the writer's own text, not in a signature or in
//! the original a reply quotes under it.

/// The most characters of a message read.
const TEXT_MAX: usize = 100_000;

/// The words that say something is attached, in lower case, each found as a whole word
/// (`attached`, not in `unattached`): English first, then each language MailCraft is in. A word
/// that also means something else ("enclosed" garden, a "profesor adjunto", an "приложение"
/// that's an app) is listed only in the phrases where it means a file.
const WORDS: &[&str] = &[
    "attached",
    "attachment",
    "attachments",
    "attaching",
    "find enclosed",
    "enclosed please",
    "enclosed is",
    "enclosed are",
    "enclosed you",
    "have enclosed",
    "i've enclosed",
    // Danish
    "vedhæftet",
    "vedhæftede",
    "vedhæfter",
    "vedhæftning",
    "vedlagt",
    "vedlagte",
    "vedlægger",
    "se bilag",
    "se bilaget",
    // Swedish
    "bifogad",
    "bifogat",
    "bifogade",
    "bifogar",
    "bifogas",
    "bifogats",
    "bifogades",
    "bifogning",
    "bilaga",
    "bilagan",
    "bilagor",
    "bilagorna",
    // German
    "anhang",
    "anhänge",
    "angehängt",
    "dateianhang",
    "anbei",
    "beigefügt",
    // ("Anlage" alone is also a plant or an investment.)
    "in der anlage",
    "in anlage",
    "in den anlagen",
    "siehe anlage",
    "siehe anlagen",
    "s. anlage",
    "s. anlagen",
    "als anlage",
    "als anlagen",
    // French
    "pièce jointe",
    "pièces jointes",
    "ci-joint",
    "ci-jointe",
    "ci-joints",
    "ci-jointes",
    // Spanish ("adjunto" alone is also a deputy)
    "te adjunto",
    "le adjunto",
    "os adjunto",
    "les adjunto",
    "adjunto el",
    "adjunto la",
    "adjunto los",
    "adjunto las",
    "adjunto un",
    "adjunto una",
    "envío adjunto",
    "envío adjunta",
    "envío adjuntos",
    "envío adjuntas",
    "va adjunto",
    "va adjunta",
    "van adjuntos",
    "van adjuntas",
    "archivo adjunto",
    "archivos adjuntos",
    "documento adjunto",
    "documentos adjuntos",
    "fichero adjunto",
    "ficheros adjuntos",
    "encontrarás adjunto",
    "encontrarás adjunta",
    "encontrará adjunto",
    "encontrará adjunta",
    "adjuntado",
    "adjuntamos",
    // Italian
    "allegato",
    "allegata",
    "allegati",
    "allegate",
    // Dutch
    "bijlage",
    "bijlagen",
    "bijgevoegd",
    // Portuguese
    "anexo",
    "anexos",
    "anexado",
    "anexada",
    // Polish
    "załącznik",
    "załączniki",
    "załączniku",
    "załączam",
    "w załączeniu",
    // Romanian (with the comma below and the older cedilla)
    "atașat",
    "atașată",
    "atașez",
    "ataşat",
    "ataşată",
    "ataşez",
    "anexat",
    // Hungarian
    "csatolva",
    "csatolt",
    "csatolom",
    "mellékelve",
    "mellékelt",
    "melléklet",
    "mellékletben",
    // Slovak
    "príloha",
    "prílohe",
    "prílohu",
    "prikladám",
    // Czech ("přiložit" is also to put something on or to)
    "příloha",
    "přílohy",
    "příloze",
    "přílohu",
    "přílohou",
    "přílohách",
    "přílohami",
    "přikládám",
    "přikládáme",
    "přiložený soubor",
    "přiložené soubory",
    "přiložený dokument",
    "přiloženém souboru",
    "přiloženém dokumentu",
    // Croatian
    "privitak",
    "privitka",
    "privitku",
    "privitkom",
    "privitke",
    "privici",
    "privitci",
    "privicima",
    "privitcima",
    "prilažem",
    "prilažemo",
    "u prilogu",
    "priložena datoteka",
    "priloženi dokument",
    // Turkish
    "ekte",
    "ekteki",
    "ekli",
    "ek dosya",
    // Russian
    "вложение",
    "вложении",
    "вложения",
    "прилагаю",
    "прилагаем",
    "прилагается",
    "прикрепил",
    "прикрепила",
    "прикрепляю",
];

/// The words found anywhere in a word, in languages that join words to what's before them
/// (Arabic's and Hebrew's prefixes) or don't space them (Chinese, Japanese, Korean).
const PARTS: &[&str] = &["مرفق", "מצורפ", "מצורף", "添付", "첨부", "附件", "附上", "随附", "隨附"];

/// The first word in `text` (what the writer wrote) that says something is attached, in lower
/// case; `None` when there's none. Its signature (from its `-- ` line) and a quoted original
/// (from a `>` line, `-----Original Message-----`, the original's `From:` line or a "… wrote:"
/// line with quoted lines under it) aren't read: "see attached" there was said of another
/// message. A "… wrote:" line of the writer's own, with no quote under it, is read on past.
/// Words said together may have a line's end between them ("siehe" over "Anlage").
pub fn says_attached(text: &str) -> Option<&str> {
    use super::quoted::{quote_starts, says_wrote};
    let text = match text.char_indices().nth(TEXT_MAX) {
        Some((i, _)) => text.get(..i).unwrap_or(text),
        None => text,
    };
    let mut lines = text.lines();
    let mut above = "";
    while let Some(line) = lines.next() {
        let quote_under = || lines.clone().find(|l| !l.trim().is_empty()).is_some_and(|l| l.trim_start().starts_with('>'));
        if line.trim_end() == "--" || (quote_starts(line) && (!says_wrote(line) || quote_under())) {
            break;
        }
        if let Some(w) = over_lines_end(above, line) {
            return Some(w);
        }
        above = line;
        let lower = line.to_lowercase();
        if let Some((w, at)) = WORDS.iter().find_map(|w| whole_word(&lower, w).map(|at| (*w, at))) {
            return Some(as_written(line, &lower, at, w));
        }
        if let Some((w, at)) = PARTS.iter().find_map(|w| lower.find(w).map(|at| (*w, at))) {
            return Some(as_written(line, &lower, at, w));
        }
    }
    None
}

/// The words, as listed, begun at the end of the line `above` and ended in `line`.
fn over_lines_end(above: &str, line: &str) -> Option<&'static str> {
    let above = above.trim_end().to_lowercase();
    let both = format!("{above} {}", line.trim_start().to_lowercase());
    WORDS.iter().copied().filter(|w| w.contains(' ')).find(|w| whole_word(&both, w).is_some_and(|at| at < above.len()))
}

/// Where `word` stands in `line` (a byte offset) with no letter or digit just before or after
/// it.
fn whole_word(line: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = line.get(from..).and_then(|rest| rest.find(word)).map(|i| i + from) {
        let end = at + word.len();
        let before = line.get(..at).and_then(|s| s.chars().next_back());
        let after = line.get(end..).and_then(|s| s.chars().next());
        if !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric) {
            return Some(at);
        }
        // On past this one's first character.
        from = at + line.get(at..).and_then(|s| s.chars().next()).map_or(1, char::len_utf8);
    }
    None
}

/// `word`, found at byte `at` of `lower` (`line` in lower case), as `line` writes it ("Anhang",
/// not "anhang"); as listed where lower case changed how many characters the line has.
fn as_written<'a>(line: &'a str, lower: &str, at: usize, word: &'static str) -> &'a str {
    if line.chars().count() != lower.chars().count() {
        return word;
    }
    let first = lower.get(..at).map_or(0, |s| s.chars().count());
    let n = word.chars().count();
    let mut bytes = line.char_indices().map(|(i, _)| i).chain([line.len()]).skip(first);
    match (bytes.next(), bytes.nth(n.saturating_sub(1))) {
        (Some(start), Some(end)) if n > 0 => line.get(start..end).unwrap_or(word),
        _ => word,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #406: the words that say a file goes with it, in the writer's own text, whole.
    #[test]
    fn a_message_saying_something_is_attached() {
        assert_eq!(says_attached("Hi,\n\nPlease see the attached report.\n\nRiley"), Some("attached"));
        assert_eq!(says_attached("Die Rechnung finden Sie im Anhang."), Some("Anhang"), "as written");
        assert_eq!(says_attached("In der Anlage erhalten Sie das Angebot."), Some("In der Anlage"));
        assert_eq!(says_attached("Details siehe Anlage"), Some("siehe Anlage"));
        assert_eq!(says_attached("Das Protokoll sende ich Ihnen als Anlage."), Some("als Anlage"));
        assert_eq!(says_attached("In Anlage übersende ich Ihnen den Vertrag."), Some("In Anlage"));
        assert_eq!(says_attached("Preise: s. Anlage 2."), Some("s. Anlage"));
        for s in ["in den Anlagen", "siehe Anlagen", "s. Anlagen", "als Anlagen"] {
            assert_eq!(says_attached(&format!("Mehr dazu {s}.")), Some(s));
        }
        assert_eq!(says_attached("Je vous envoie la Pièce Jointe demain"), Some("Pièce Jointe"));
        assert_eq!(says_attached("Se den vedhæftede faktura."), Some("vedhæftede"));
        assert_eq!(says_attached("Se den bifogade fakturan."), Some("bifogade"));
        assert_eq!(says_attached("Fakturan bifogas."), Some("bifogas"));
        assert_eq!(says_attached("Filen har bifogats."), Some("bifogats"));
        assert_eq!(says_attached("Fakturan bifogades."), Some("bifogades"));
        assert_eq!(says_attached("Račun je u privitku."), Some("privitku"));
        assert_eq!(says_attached("U prilogu šaljem račun."), Some("U prilogu"));
        assert_eq!(says_attached("Vidi privitke."), Some("privitke"));
        assert_eq!(says_attached("Fakturu najdete v příloze."), Some("příloze"));
        assert_eq!(says_attached("Přikládám podepsanou smlouvu."), Some("Přikládám"));
        assert_eq!(says_attached("请查收附件"), Some("附件"));
        assert_eq!(says_attached("ملف مرفق"), Some("مرفق"));
        assert_eq!(says_attached("Te adjunto el informe."), Some("Te adjunto"));
        assert_eq!(says_attached("Please find enclosed the contract."), Some("find enclosed"));
        assert_eq!(says_attached("Договор во вложении."), Some("вложении"));
        // Inside another word, it isn't said.
        assert_eq!(says_attached("I'm unattached to the plan. Anhangsweise nichts."), None);
        assert_eq!(says_attached("Nothing to see here"), None);
        // Words that mean something else there.
        assert_eq!(says_attached("The garden is enclosed by a wall."), None);
        assert_eq!(says_attached("Es profesor adjunto en la universidad."), None);
        assert_eq!(says_attached("La directora adjunta llega mañana."), None);
        assert_eq!(says_attached("Die Anlage im Keller wird morgen gewartet."), None);
        assert_eq!(says_attached("Eine sichere Anlage für das Geld."), None);
        assert_eq!(says_attached("Wir investieren in Anlagen und in Anlagentechnik."), None);
        assert_eq!(says_attached("Установите приложение на телефон."), None);
        assert_eq!(says_attached("Это есть в приложении банка."), None);
        assert_eq!(says_attached(""), None);
    }

    /// Issue #406: "attached" in a signature or the original a reply quotes was said of another
    /// message.
    #[test]
    fn a_signature_and_a_quote_are_left_out() {
        assert_eq!(says_attached("Thanks!\n\n-- \nRiley\nThis email and any attachments are confidential"), None);
        assert_eq!(says_attached("Sure.\n\nOn Mon, Zoe wrote:\n> See the attached plan"), None);
        assert_eq!(says_attached("Fine.\n> attached"), None);
        // The writer's own "… wrote:", with no quote under it, is read on past.
        assert_eq!(says_attached("My colleague wrote:\nthe attached plan is fine"), Some("attached"));
        assert_eq!(says_attached("Sure.\n\nOn Mon, Zoe wrote:\n\n> See the attached plan"), None);
        assert_eq!(says_attached("Fine.\n\n-----Original Message-----\nFrom: Zoe <zoe@example.com>\nattached"), None);
        assert_eq!(says_attached("Toppen!\n\n-----Ursprungligt meddelande-----\nFilen har bifogats."), None);
    }

    /// Words said together are found with a line's end between them too, as in text pasted with
    /// its lines broken; not over an empty line, nor into a signature or a quoted original.
    #[test]
    fn words_over_a_lines_end() {
        assert_eq!(says_attached("Details siehe\nAnlage 2."), Some("siehe anlage"), "as listed");
        assert_eq!(says_attached("Please find \r\n  enclosed the contract."), Some("find enclosed"));
        assert_eq!(says_attached("Was ich nicht\nsehe: siehe Anlage"), Some("siehe Anlage"), "within a line, as written");
        assert_eq!(says_attached("Details siehe\n\nAnlage im Keller"), None);
        assert_eq!(says_attached("Details siehe\n> Anlage"), None);
        assert_eq!(says_attached("Details siehe\n-- \nAnlage"), None);
        assert_eq!(says_attached("Details siehe\nAnlagentechnik"), None);
    }

    /// A long text, or one in many scripts, is read safely.
    #[test]
    fn any_text_is_read_safely() {
        let long = "ä".repeat(TEXT_MAX * 2) + " attached";
        assert_eq!(says_attached(&long), None);
        assert_eq!(says_attached("ﬀ attachedé ⁂ attachedxattached"), None);
        assert_eq!(says_attached("İstanbul ekte"), Some("ekte"), "as listed where lower case adds a character");
        assert_eq!(says_attached("ÖNEMLİ: EKTE"), Some("ekte"));
        assert_eq!(says_attached("SEE ATTACHED"), Some("ATTACHED"));
    }
}
