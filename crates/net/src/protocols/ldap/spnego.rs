//! A Windows sign-in's wrapping (SPNEGO, RFC 4178), of the little it takes to offer one kind of
//! sign-in at a time: MailCraft picks Kerberos or NTLM itself, so there's nothing to agree on.

use super::ber;

/// SPNEGO's own name (1.3.6.1.5.5.2), Kerberos' (1.2.840.113554.1.2.2) and NTLM's
/// (1.3.6.1.4.1.311.2.2.10), as their DER object identifiers.
const SPNEGO: &[u8] = &[0x2b, 0x06, 0x01, 0x05, 0x05, 0x02];
pub const KERBEROS: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x12, 0x01, 0x02, 0x02];
pub const NTLM: &[u8] = &[0x2b, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x02, 0x0a];

const OID: u8 = 0x06;

/// The kinds of sign-in offered: this one. What [`last`] has the signature of.
pub fn kinds(kind: &[u8]) -> Vec<u8> {
    ber::group(ber::SEQUENCE, &[ber::element(OID, kind)])
}

/// The first message: a sign-in of this `kind` alone, with its first `token`.
pub fn first(kind: &[u8], token: &[u8]) -> Vec<u8> {
    let kinds = ber::group(0xa0, &[kinds(kind)]);
    let token = ber::group(0xa2, &[ber::element(ber::OCTETS, token)]);
    ber::group(0x60, &[ber::element(OID, SPNEGO), ber::group(0xa0, &[ber::group(ber::SEQUENCE, &[kinds, token])])])
}

/// A later message, with its `token`.
pub fn next(token: &[u8]) -> Vec<u8> {
    ber::group(0xa1, &[ber::group(ber::SEQUENCE, &[ber::group(0xa2, &[ber::element(ber::OCTETS, token)])])])
}

/// The last message, with its `token` and the signature of the [`kinds`] offered (`mechListMIC`):
/// Windows wants it once NTLM's own messages are checked (MS-SPNG's note 8).
pub fn last(token: &[u8], signature: &[u8]) -> Vec<u8> {
    let parts = [(0xa2, token), (0xa3, signature)].map(|(tag, b)| ber::group(tag, &[ber::element(ber::OCTETS, b)]));
    ber::group(0xa1, &[ber::group(ber::SEQUENCE, &parts)])
}

/// The token in a server's answer, empty when it has none; `None` for what isn't an answer.
pub fn token(answer: &[u8]) -> Option<&[u8]> {
    part(answer, 0xa2)
}

/// The server's signature of the [`kinds`] offered, as [`token`].
pub fn signature(answer: &[u8]) -> Option<&[u8]> {
    part(answer, 0xa3)
}

fn part(answer: &[u8], wanted: u8) -> Option<&[u8]> {
    let mut parts = ber::Reader::new(ber::Reader::new(ber::Reader::new(answer).take(0xa1)?).take(ber::SEQUENCE)?);
    while let Some((tag, contents)) = parts.next() {
        if tag == wanted {
            return ber::Reader::new(contents).take(ber::OCTETS);
        }
    }
    Some(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_wrapped_and_read_back() {
        let m = first(NTLM, b"NTLMSSP");
        assert_eq!(crate::hex(&m), concat!("6027", "06062b0601050502", "a01d301b", "a00e300c060a2b06010401823702020a", "a2090407", "4e544c4d535350"));
        assert_eq!(token(&next(b"abc")), Some(&b"abc"[..]));
        assert_eq!(crate::hex(&kinds(NTLM)), "300c060a2b06010401823702020a");
        let m = last(b"abc", b"signed");
        assert_eq!((token(&m), signature(&m), signature(&next(b"abc"))), (Some(&b"abc"[..]), Some(&b"signed"[..]), Some(&b""[..])));
        // A state and a kind before it, a checksum after.
        let parts = [ber::group(0xa0, &[ber::number(ber::ENUMERATED, 1)]), ber::group(0xa1, &[ber::element(OID, NTLM)])];
        let answer = |more: &[Vec<u8>]| ber::group(0xa1, &[ber::group(ber::SEQUENCE, &[parts.concat(), more.concat()])]);
        assert_eq!(token(&answer(&[ber::group(0xa2, &[ber::element(ber::OCTETS, b"xyz")])])), Some(&b"xyz"[..]));
        assert_eq!(token(&answer(&[])), Some(&b""[..]));
        for junk in [&b""[..], b"abc", &first(KERBEROS, b"x"), &[0xa1, 0x82, 0xff, 0xff]] {
            assert_eq!(token(junk), None);
        }
    }
}
