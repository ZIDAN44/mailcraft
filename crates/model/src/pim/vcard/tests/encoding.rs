//! Issue #421: no line goes out in an encoding its card's version doesn't have.

use super::round_trip::{FULL_3, lines};
use super::*;

fn written(extra: &[&str], version: &str) -> Vec<String> {
    let c = Card {
        uid: "x".into(),
        name: "Zoe".into(),
        version: version.into(),
        extra: extra.iter().map(|l| l.to_string()).collect(),
        ..Default::default()
    };
    lines(&write(&c)).into_iter().filter(|l| !["UID:", "FN:", "N:", "VERSION:"].iter().any(|p| l.starts_with(p))).collect()
}

/// A 3.0 card kept since before its version was (0.43 and older) goes out as 4.0: its photo is
/// 4.0's `data:` URI, where Nextcloud refused the card for its `ENCODING=b`.
#[test]
fn a_card_kept_without_its_version_is_a_whole_4_0_card() {
    let mut c = parse(FULL_3).remove(0);
    c.version.clear();
    let out = lines(&write(&c));
    assert!(out.iter().any(|l| l == "VERSION:4.0") && out.iter().any(|l| l == "PHOTO:data:image/jpeg;base64\\,AAAABBBB"), "{out:#?}");
    assert!(!out.iter().any(|l| l.to_ascii_uppercase().contains("ENCODING")), "{out:#?}");
}

/// Each way an older card encodes a value, in 4.0 and in 3.0.
#[test]
fn older_encodings_are_written_as_the_version_has_them() {
    for (line, v4, v3) in [
        ("PHOTO;ENCODING=b;TYPE=JPEG:AAAA", "PHOTO:data:image/jpeg;base64\\,AAAA", "PHOTO;ENCODING=b;TYPE=JPEG:AAAA"),
        ("PHOTO;TYPE=jpg;ENCODING=BASE64:AA AA", "PHOTO:data:image/jpeg;base64\\,AAAA", "PHOTO;ENCODING=b;TYPE=jpg:AAAA"),
        ("PHOTO;JPEG;BASE64:AAAA", "PHOTO:data:image/jpeg;base64\\,AAAA", "PHOTO;ENCODING=b;JPEG:AAAA"),
        (
            "item1.PHOTO;X-CROP=1&2;ENCODING=\"b\";VALUE=binary:iVBORw==",
            "item1.PHOTO;X-CROP=1&2:data:image/png;base64\\,iVBORw==",
            "item1.PHOTO;X-CROP=1&2;ENCODING=\"b\";VALUE=binary:iVBORw==",
        ),
        ("LOGO;ENCODING=b;TYPE=image/gif:AAAA", "LOGO:data:image/gif;base64\\,AAAA", "LOGO;ENCODING=b;TYPE=image/gif:AAAA"),
        ("KEY;ENCODING=b;TYPE=PGP:AAAA", "KEY:data:application/pgp-keys;base64\\,AAAA", "KEY;ENCODING=b;TYPE=PGP:AAAA"),
        ("SOUND;ENCODING=b:AAAA", "SOUND:data:application/octet-stream;base64\\,AAAA", "SOUND;ENCODING=b:AAAA"),
        ("X-A;LANGUAGE=de;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:caf=C3=A9=0D=0Atwo", "X-A;LANGUAGE=de:café\\ntwo", "X-A;LANGUAGE=de:café\\ntwo"),
        ("X-A;ENCODING=8BIT:as it is", "X-A:as it is", "X-A:as it is"),
        ("PHOTO;ENCODING=b:data:image/png;base64,AAAA", "PHOTO:data:image/png;base64,AAAA", "PHOTO;ENCODING=b:data:image/png;base64,AAAA"),
        // Nothing to change.
        ("PHOTO:data:image/png;base64,AAAA", "PHOTO:data:image/png;base64,AAAA", "PHOTO:data:image/png;base64,AAAA"),
        ("PHOTO;VALUE=uri:https://x.example/p.png", "PHOTO;VALUE=uri:https://x.example/p.png", "PHOTO;VALUE=uri:https://x.example/p.png"),
    ] {
        assert_eq!(written(&[line], ""), [v4], "4.0");
        assert_eq!(written(&[line], "3.0"), [v3], "3.0");
    }
}

proptest::proptest! {
    /// Whatever its parameters, a line goes out with no encoding 4.0 hasn't, and the same when
    /// written again.
    #[test]
    fn no_encoding_is_left_in_4_0(
        name in "(item1\\.)?(PHOTO|LOGO|KEY|X-A)",
        params in proptest::collection::vec("(ENCODING=(b|B|BASE64|\"b\"|QUOTED-PRINTABLE|8BIT|7BIT|x|)|BASE64|QUOTED-PRINTABLE|CHARSET=(UTF-8|ISO-8859-1)|TYPE=(JPEG|\"a,b\"|)|JPEG|encoding = b)", 0..4),
        value in "[A-Za-z0-9=+/ ;,:é\\\\]{0,30}",
    ) {
        let line = std::iter::once(name).chain(params).collect::<Vec<_>>().join(";") + ":" + &value;
        let once = written(&[&line], "");
        proptest::prop_assert_eq!(once.len(), 1);
        let head = once[0].split(':').next().unwrap_or("").to_ascii_uppercase();
        let left = head.split(';').skip(1).any(|p| ["ENCODING", "CHARSET", "BASE64", "QUOTED-PRINTABLE"].contains(&p.split('=').next().unwrap_or("").trim()));
        proptest::prop_assert!(!left, "{} -> {}", line, once[0]);
        proptest::prop_assert_eq!(&written(&[&once[0]], ""), &once);
    }
}
