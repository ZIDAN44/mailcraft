use super::*;

/// A handshake message of `kind` with `body`.
fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![kind];
    put24(&mut m, body);
    m
}

/// `bytes` in handshake records of at most `size` bytes each.
fn records(bytes: &[u8], size: usize) -> Vec<u8> {
    bytes.chunks(size).flat_map(|c| [&[0x16, 3, 3][..], &u16::try_from(c.len()).unwrap().to_be_bytes(), c].concat()).collect()
}

/// A ServerHello choosing `version` and `suite`, with a session id.
fn server_hello(version: u16, suite: u16) -> Vec<u8> {
    let mut body = version.to_be_bytes().to_vec();
    body.extend([7u8; 32]);
    body.push(32);
    body.extend([9u8; 32]);
    body.extend(suite.to_be_bytes());
    body.push(0);
    message(2, &body)
}

/// A DHE ServerKeyExchange with a prime of `bytes` bytes, its first byte `first`.
fn key_exchange(bytes: usize, first: u8) -> Vec<u8> {
    let mut prime = vec![0xffu8; bytes];
    prime[0] = first;
    let mut body = Vec::new();
    put16(&mut body, &prime);
    put16(&mut body, &[2]);
    put16(&mut body, &[5u8; 64]);
    message(12, &body)
}

fn read(bytes: &[u8]) -> Option<Choice> {
    answer(&mut &bytes[..])
}

/// The hello is one handshake record with every suite and the server's name, and none for an
/// address.
#[test]
fn the_hello_offers_the_older_kinds_and_names_the_server() {
    let h = hello("pop.example.com");
    assert_eq!(&h[..3], &[0x16, 3, 1]);
    assert_eq!(usize::from(u16::from_be_bytes([h[3], h[4]])), h.len() - 5);
    assert_eq!(h[5], 1, "a ClientHello");
    let has = |needle: &[u8]| h.windows(needle.len()).any(|w| w == needle);
    assert!(has(b"pop.example.com"));
    for suite in [0x0035u16, 0x0039, 0x009f, 0xc014, 0xc02f, 0x000a] {
        assert!(has(&suite.to_be_bytes()), "{suite:04x}");
    }
    assert!(!hello("192.0.2.7").windows(9).any(|w| w == b"192.0.2.7"));
}

/// RSA key exchange, as some hosts' POP servers still choose: named, with why it's refused.
#[test]
fn rsa_key_exchange_is_named() {
    let c = read(&records(&server_hello(0x0303, 0x0035), 4096)).unwrap();
    assert_eq!(c, Choice { version: 0x0303, suite: 0x0035, dh_bits: None });
    let s = said(&c).unwrap();
    assert!(s.contains("TLS 1.2 with RSA key exchange") && s.contains("TLS_RSA_WITH_AES_256_CBC_SHA"), "{s}");
}

/// DHE: the key's length is read past the certificates, across records.
#[test]
fn a_dhe_key_says_how_long_it_is() {
    let certificate = message(11, &vec![0x30u8; 5000]);
    let all = [server_hello(0x0303, 0x009f), certificate, key_exchange(128, 0xff), message(14, &[])].concat();
    for size in [1, 100, 16384] {
        let c = read(&records(&all, size)).unwrap();
        assert_eq!(c.dh_bits, Some(1024), "records of {size}");
    }
    let s = said(&read(&records(&all, 3000)).unwrap()).unwrap();
    assert!(s.contains("DHE key exchange and a 1024-bit key") && s.contains("TLS_DHE_RSA_WITH_AES_256_GCM_SHA384"), "{s}");
    // A prime whose first byte has leading zeros is counted in bits.
    let odd = [server_hello(0x0303, 0x0039), key_exchange(128, 0x01)].concat();
    assert_eq!(read(&records(&odd, 4096)).unwrap().dh_bits, Some(1017));
    // No key message before the end: the choice still stands.
    let cut = [server_hello(0x0303, 0x0039), message(14, &[])].concat();
    assert_eq!(read(&records(&cut, 4096)).unwrap().dh_bits, None);
    assert!(said(&read(&records(&cut, 4096)).unwrap()).unwrap().contains("with DHE key exchange ("));
}

/// An old version, an older cipher, and what MailCraft uses (said as nothing: the refusal was
/// about something else).
#[test]
fn versions_and_ciphers_are_said_as_what_they_are() {
    let old = Choice { version: 0x0301, suite: 0x0035, dh_bits: None };
    assert_eq!(said(&old).unwrap(), "TLS 1.0 (TLS_RSA_WITH_AES_256_CBC_SHA)");
    let cbc = Choice { version: 0x0303, suite: 0xc014, dh_bits: None };
    assert!(said(&cbc).unwrap().contains("with an older cipher"));
    assert_eq!(said(&Choice { version: 0x0303, suite: 0xc02f, dh_bits: None }), None);
    assert_eq!(said(&Choice { version: 0x0303, suite: 0xcca8, dh_bits: None }), None);
}

/// An alert, a suite or version not offered, another message first, or junk: nothing.
#[test]
fn anything_but_a_hello_is_nothing() {
    assert_eq!(read(&[0x15, 3, 3, 0, 2, 2, 40]), None);
    assert_eq!(read(&records(&server_hello(0x0303, 0x1301), 4096)), None);
    assert_eq!(read(&records(&server_hello(0x0304, 0x0035), 4096)), None);
    assert_eq!(read(&records(&message(11, &[0; 10]), 4096)), None);
    assert_eq!(read(b"+OK POP3 ready\r\n"), None);
    assert_eq!(read(&[]), None);
    // A record longer than any may be, or an answer past what's read at most.
    assert_eq!(read(&[0x16, 3, 3, 0xff, 0xff]), None);
    let endless = [server_hello(0x0303, 0x0039), message(11, &vec![0; 0x50_0000])].concat();
    assert_eq!(read(&records(&endless, 16384)).unwrap().dh_bits, None);
}

/// Every cut of a good answer, and every byte of it changed, reads without a panic.
#[test]
fn a_damaged_answer_never_panics() {
    let all = records(&[server_hello(0x0303, 0x009f), message(11, &[1; 300]), key_exchange(256, 0xff)].concat(), 200);
    for cut in 0..all.len() {
        let _ = read(&all[..cut]);
    }
    for at in 0..all.len() {
        for b in [0u8, 1, 0x7f, 0xff] {
            let mut bent = all.clone();
            bent[at] = b;
            let _ = read(&bent);
        }
    }
}
