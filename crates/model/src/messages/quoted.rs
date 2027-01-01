//! The lines over the original in a reply or forward (`From:`, `Sent:`, `To:`, `Cc:`,
//! `Subject:`), read back in any language: MailCraft writes them in the window's language, as
//! Outlook does, and mail from others has them in the language it was written in. What finds a
//! quote by them (the line drawn over it in a draft opened again, the labels set in bold, where
//! someone's signature ends) finds it whichever language wrote it.
//!
//! A label is a field's name, a space or none, then a colon: `From:`, `De :` (French),
//! `件名：` (a full-width colon). The names are each language's plain words for the fields.

/// Which line of the original's header a label starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    From,
    Sent,
    /// When it was sent, as other mail programs name it (`Date:`).
    Date,
    To,
    Cc,
    Subject,
}

/// Each field's names: English first, then each language MailCraft writes in, and the other
/// words mail programs use for the same field there.
const NAMES: &[(Field, &[&str])] = &[
    (
        Field::From,
        &[
            "From",
            "Von",
            "Fra",
            "Från",
            "De",
            "De la",
            "Da",
            "Van",
            "Od",
            "От",
            "Feladó",
            "Kimden",
            "Gönderen",
            "Expéditeur",
            "Remitente",
            "差出人",
            "送信者",
            "보낸 사람",
            "发件人",
            "寄件者",
            "寄件人",
            "من",
            "المرسل",
            "מאת",
        ],
    ),
    (
        Field::Sent,
        &[
            "Sent",
            "Gesendet",
            "Sendt",
            "Skickat",
            "Envoyé",
            "Enviado",
            "Enviado el",
            "Enviado em",
            "Enviada em",
            "Inviato",
            "Verzonden",
            "Wysłano",
            "Wysłane",
            "Отправлено",
            "Elküldve",
            "Gönderildi",
            "Odoslané",
            "Odesláno",
            "Poslano",
            "Trimis",
            "送信日時",
            "보낸 날짜",
            "发送时间",
            "寄件日期",
            "تاريخ الإرسال",
            "تم الإرسال",
            "נשלח",
        ],
    ),
    (Field::Date, &["Date", "Datum", "Dato", "Fecha", "Data", "Tarih", "Дата", "Dátum", "日付", "날짜", "日期", "التاريخ", "תאריך"]),
    (
        Field::To,
        &[
            "To",
            "An",
            "Til",
            "Till",
            "À",
            "A",
            "Para",
            "Aan",
            "Do",
            "Кому",
            "Címzett",
            "Kime",
            "Komu",
            "Za",
            "Către",
            "宛先",
            "받는 사람",
            "收件人",
            "收件者",
            "إلى",
            "אל",
        ],
    ),
    (
        Field::Cc,
        &[
            "Cc",
            "Kopie",
            "Copie",
            "Copia",
            "Kopia",
            "DW",
            "Копия",
            "Másolat",
            "Másolatot kap",
            "Bilgi",
            "Kópia",
            "Kopija",
            "참조",
            "抄送",
            "副本",
            "نسخة",
            "עותק",
        ],
    ),
    (
        Field::Subject,
        &[
            "Subject",
            "Betreff",
            "Emne",
            "Ämne",
            "Objet",
            "Asunto",
            "Oggetto",
            "Onderwerp",
            "Temat",
            "Тема",
            "Tárgy",
            "Konu",
            "Predmet",
            "Předmět",
            "Subiect",
            "Assunto",
            "件名",
            "제목",
            "主题",
            "主旨",
            "الموضوع",
            "נושא",
        ],
    ),
];

/// The one line over the original in each language MailCraft writes it in, but English's (which
/// other programs write too, told by its end).
const WROTE: &[&str] = &[
    "في {date}، كتب {name}:",
    "Den {date} skrev {name}:",
    "Am {date} schrieb {name}:",
    "El {date}, {name} escribió:",
    "Le {date}, {name} a écrit :",
    "בתאריך {date}, מאת {name}:",
    "Dana {date} {name} piše:",
    "{name} ezt írta ({date}):",
    "Il {date}, {name} ha scritto:",
    "{date}、{name}さんが書きました：",
    "{date}에 {name}님이 작성:",
    "Op {date} schreef {name}:",
    "Dnia {date} {name} pisze:",
    "Em {date}, {name} escreveu:",
    "Pe {date}, {name} a scris:",
    "{date}, {name} пишет:",
    "Dňa {date} {name} píše:",
    "Dne {date} {name} napsal(a):",
    "{date} tarihinde {name} şunu yazdı:",
    "{name} 于 {date} 写道：",
    "{name} 於 {date} 寫道：",
];

/// The marks of direction a right-to-left line may start with before its label.
const DIRECTION_MARKS: [char; 3] = ['\u{200e}', '\u{200f}', '\u{61c}'];

/// Strips `prefix` from `text` matching Unicode characters case-insensitively while preserving
/// the exact byte slice offset into `text`.
fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let mut text_chars = text.char_indices();
    let mut matched_end = 0;
    for pc in prefix.chars() {
        let (idx, tc) = text_chars.next()?;
        if !tc.to_lowercase().eq(pc.to_lowercase()) {
            return None;
        }
        matched_end = idx + tc.len_utf8();
    }
    text.get(matched_end..)
}

/// The field whose label `line` starts with, and where the label ends (in bytes, its colon
/// included). Letters are compared case-insensitively (`CC:`, `Cc:`, `FRÅN:`, `ämne:`).
pub fn label(line: &str) -> Option<(Field, usize)> {
    let text = line.trim_start_matches(DIRECTION_MARKS);
    for (field, names) in NAMES {
        for name in *names {
            let Some(rest) = strip_prefix_ignore_case(text, name) else {
                continue;
            };
            let spaced = rest.strip_prefix([' ', '\u{a0}', '\u{202f}']).unwrap_or(rest);
            if let Some(after) = spaced.strip_prefix([':', '：']) {
                return Some((*field, line.len() - after.len()));
            }
        }
    }
    None
}

/// Whether `line` starts with `field`'s label in any language.
pub fn is(line: &str, field: Field) -> bool {
    label(line).is_some_and(|(f, _)| f == field)
}

/// Where a reply's quoted message begins: a quoted line, Outlook's "Original Message" or its
/// From header (in any language: `Von:`, `De :`…), or a "… wrote:" line.
pub(crate) fn quote_starts(line: &str) -> bool {
    let l = line.trim();
    let lower = l.to_ascii_lowercase();
    l.starts_with('>')
        || lower.starts_with("-----original message")
        || lower.starts_with("-----ursprungligt meddelande")
        || (is(l, Field::From) && l.contains('@'))
        || says_wrote(l)
}

/// A "… wrote:" line, which may head a quote, or be the writer's own ("Ana wrote: …").
pub fn says_wrote(line: &str) -> bool {
    let line = line.trim();
    if line.chars().count() >= 200 {
        return false;
    }
    line.to_ascii_lowercase().ends_with("wrote:") || WROTE.iter().any(|t| filled(line, t))
}

/// Whether `line` is `template` with something in place of each `{…}`.
fn filled(line: &str, template: &str) -> bool {
    let mut words = template.split('{').map(|p| p.split_once('}').map_or(p, |(_, after)| after));
    let Some(mut rest) = words.next().and_then(|first| line.strip_prefix(first)) else { return false };
    let words: Vec<&str> = words.collect();
    for (i, word) in words.iter().enumerate() {
        let at = if i + 1 == words.len() { rest.strip_suffix(word).map(str::len) } else { rest.find(word) };
        // Something stands there, and a date has a figure in it.
        let Some(at) = at.filter(|at| *at > 0) else { return false };
        rest = rest.get(at + word.len()..).unwrap_or("");
    }
    line.chars().any(char::is_numeric)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_in_every_language_and_spacing() {
        assert_eq!(label("From: Zoe <zoe@x.example>"), Some((Field::From, 5)));
        assert_eq!(label("Von: Zoe"), Some((Field::From, 4)));
        assert_eq!(label("Gesendet: Mi 14.10.2026 12:00"), Some((Field::Sent, 9)));
        assert_eq!(label("De : Zoe"), Some((Field::From, 4)), "French, a space before the colon");
        assert_eq!(label("Envoyé\u{a0}: mercredi"), Some((Field::Sent, "Envoyé\u{a0}:".len())));
        assert_eq!(label("De la: Zoe"), Some((Field::From, 6)), "Romanian, not French's De");
        assert_eq!(label("Fra: Zoe"), Some((Field::From, 4)), "Danish");
        assert_eq!(["Sendt: x", "Til: x", "Emne: x"].map(|l| label(l).map(|(f, _)| f)), [Some(Field::Sent), Some(Field::To), Some(Field::Subject)]);
        assert_eq!(label("Från: Zoe"), Some((Field::From, "Från:".len())), "Swedish");
        assert_eq!(label("FRÅN: Zoe"), Some((Field::From, "FRÅN:".len())), "Swedish uppercase non-ASCII");
        assert_eq!(
            ["Skickat: x", "Till: x", "Kopia: x", "Ämne: x", "ämne: x"].map(|l| label(l).map(|(f, _)| f)),
            [Some(Field::Sent), Some(Field::To), Some(Field::Cc), Some(Field::Subject), Some(Field::Subject)]
        );
        assert_eq!(
            ["Od: x", "Poslano: x", "Za: x", "Kopija: x", "Predmet: x"].map(|l| label(l).map(|(f, _)| f)),
            [Some(Field::From), Some(Field::Sent), Some(Field::To), Some(Field::Cc), Some(Field::Subject)],
            "Croatian"
        );
        assert_eq!(
            ["Od: x", "Odesláno: x", "Komu: x", "Kopie: x", "Předmět: x"].map(|l| label(l).map(|(f, _)| f)),
            [Some(Field::From), Some(Field::Sent), Some(Field::To), Some(Field::Cc), Some(Field::Subject)],
            "Czech"
        );
        assert_eq!(label("件名：Mix"), Some((Field::Subject, "件名：".len())), "a full-width colon");
        assert_eq!(label("CC: a@x"), Some((Field::Cc, 3)));
        assert_eq!(label("\u{200f}מאת: זואי"), Some((Field::From, "\u{200f}מאת:".len())), "after a direction mark");
        assert_eq!(label("Data: x"), Some((Field::Date, 5)), "Italian's Da is a word of its own");
        assert_eq!(label("An: x").map(|(f, _)| f), Some(Field::To));
        assert_eq!(label("Asunto: x").map(|(f, _)| f), Some(Field::Subject), "not Italian's A");
    }

    #[test]
    fn the_one_line_over_a_quote() {
        for line in
            ["On Monday, Zoe wrote:", "Am Mi 14.10.2026 12:00 schrieb Zoe Park:", "Zoe 于 2026-10-14 12:00 写道：", "Le 14/10/2026, Zoe a écrit :"]
        {
            assert!(says_wrote(line), "{line}");
        }
        assert!(says_wrote("Dne st 14.10.2026 12:00 Zoe Park napsal(a):"), "Czech");
        for line in ["", "Am Montag schrieb ich Zoe.", "Am schrieb :", "Den er god:", "Am 14. schrieb :"] {
            assert!(!says_wrote(line), "{line}");
        }
    }

    #[test]
    fn what_isnt_a_label() {
        for line in ["", "From", "Fromage: x", "Dear Zoe:", "A note", "Sent", ":", "To", "von Zoe:", "\u{200f}", "日"] {
            assert_eq!(label(line), None, "{line:?}");
        }
        assert!(is("Betreff: x", Field::Subject) && !is("Betreff: x", Field::From));
        assert!(quote_starts("-----Original Message-----"));
        assert!(quote_starts("-----Ursprungligt meddelande-----"));
    }

    /// Mail is anyone's: every piece of every label, cut anywhere (in a letter too), is read
    /// without a fault, and a label found ends where a line can be cut.
    #[test]
    fn any_piece_of_a_label_is_harmless() {
        for (_, names) in NAMES {
            for name in *names {
                let line = format!("\u{200f}{name} : x");
                for cut in 0..=line.len() {
                    for piece in [line.get(..cut), line.get(cut..)].into_iter().flatten() {
                        if let Some((_, end)) = label(piece) {
                            assert!(piece.is_char_boundary(end) && end <= piece.len(), "{piece:?}");
                        }
                    }
                }
                assert!(label(&line).is_some(), "{line:?}");
            }
        }
    }
}
