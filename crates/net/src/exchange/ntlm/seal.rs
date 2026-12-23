//! NTLM's session security (MS-NLMP 3.4), for an LDAP directory on a connection without TLS
//! (issue #536): once signed in, each message is encrypted and signed with keys the sign-in
//! made. RC4 and MD5 are what the protocol has; TLS is better, and used wherever there is any.
//!
//! What arrives is hostile until its signature says otherwise.

use super::*;

/// RC4 (as RFC 6229 tests it), kept going from one message to the next.
#[derive(Clone)]
struct Rc4 {
    state: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    fn new(key: &[u8]) -> Rc4 {
        let mut state = [0u8; 256];
        for (at, s) in (0..=255u8).zip(state.iter_mut()) {
            *s = at;
        }
        let mut j = 0u8;
        for (i, k) in (0..=255u8).zip(key.iter().cycle()) {
            j = j.wrapping_add(state[usize::from(i)]).wrapping_add(*k);
            state.swap(usize::from(i), usize::from(j));
        }
        Rc4 { state, i: 0, j: 0 }
    }

    fn apply(&mut self, data: &mut [u8]) {
        for b in data {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.state[usize::from(self.i)]);
            self.state.swap(usize::from(self.i), usize::from(self.j));
            let at = self.state[usize::from(self.i)].wrapping_add(self.state[usize::from(self.j)]);
            *b ^= self.state[usize::from(at)];
        }
    }
}

/// `data` encrypted with `key` alone (`RC4K`).
pub(super) fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    Rc4::new(key).apply(&mut out);
    out
}

/// One direction's keys and count.
struct Way {
    signing: [u8; 16],
    cipher: Rc4,
    next: u32,
}

impl Way {
    /// The keys `session` gives the direction named `way` (MS-NLMP 3.4.5.2 and 3.4.5.3), with 128
    /// bits.
    fn new(session: &[u8; 16], way: &str) -> Way {
        let key = |what: &str| -> [u8; 16] {
            let mut md5 = Md5::new();
            md5.update(session);
            md5.update(format!("session key to {way} {what} key magic constant\0"));
            md5.finalize().into()
        };
        Way { signing: key("signing"), cipher: Rc4::new(&key("sealing")), next: 0 }
    }

    /// The signature of the next message, whose text is `plain`: made after its text was
    /// encrypted, or decrypted.
    fn signature(&mut self, plain: &[u8]) -> Option<[u8; 16]> {
        let number = self.next.to_le_bytes();
        // Never the same number twice under one key.
        self.next = self.next.checked_add(1)?;
        let mac = hmac_md5(&self.signing, &[&number, plain]);
        let mut check: [u8; 8] = mac.first_chunk().copied()?;
        self.cipher.apply(&mut check);
        let mut out = [0u8; 16];
        out.first_chunk_mut::<4>()?.copy_from_slice(&1u32.to_le_bytes());
        out.get_mut(4..12)?.copy_from_slice(&check);
        out.last_chunk_mut::<4>()?.copy_from_slice(&number);
        Some(out)
    }

    /// The signature SPNEGO has of the kinds of sign-in it offered. The first message after it is
    /// numbered next, but encrypted as if this hadn't been (MS-SPNG 3.3.5.1).
    fn of_kinds(&mut self, kinds: &[u8]) -> Option<[u8; 16]> {
        let before = self.cipher.clone();
        let signature = self.signature(kinds);
        self.cipher = before;
        signature
    }
}

/// A signed-in connection's protection.
pub struct Sealed {
    out: Way,
    back: Way,
}

impl Sealed {
    pub(super) fn new(session: &[u8; 16]) -> Sealed {
        Sealed { out: Way::new(session, "client-to-server"), back: Way::new(session, "server-to-client") }
    }

    /// The server's side of the same sign-in (for the test server).
    #[cfg(test)]
    pub fn turned(self) -> Sealed {
        Sealed { out: self.back, back: self.out }
    }

    /// The signature of `kinds`, the kinds of sign-in SPNEGO offered: before anything is sealed.
    pub fn sign_kinds(&mut self, kinds: &[u8]) -> Result<[u8; 16]> {
        self.out.of_kinds(kinds).ok_or_else(|| NetError::Closed("too much was sent on one sign-in".into()))
    }

    /// Whether `signature` is the server's of the same `kinds`: it has the sign-in's keys, and
    /// was offered what was sent.
    pub fn signed_kinds(&mut self, kinds: &[u8], signature: &[u8]) -> bool {
        self.back.of_kinds(kinds).is_some_and(|right| right == signature)
    }

    /// `plain` as it's sent: its signature, then its text encrypted.
    pub fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        let mut text = plain.to_vec();
        self.out.cipher.apply(&mut text);
        let signature = self.out.signature(plain).ok_or_else(|| NetError::Closed("too much was sent on one sign-in".into()))?;
        Ok([signature.as_slice(), &text].concat())
    }

    /// What was sent, when its signature says it's the next thing the server sent.
    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>> {
        let odd = || NetError::Protocol("a message was changed on its way".into());
        let (signature, text) = sealed.split_first_chunk::<16>().ok_or_else(odd)?;
        let mut text = text.to_vec();
        self.back.cipher.apply(&mut text);
        let right = self.back.signature(&text).ok_or_else(odd)?;
        // One wrong ends the connection: there's no second guess to time.
        if right != *signature {
            return Err(odd());
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        crate::hex(b)
    }

    #[test]
    fn rc4_is_the_one_everyone_has() {
        // RFC 6229: 128-bit key 0x0102…10, the stream's first 16 bytes.
        let key: Vec<u8> = (1..=16).collect();
        assert_eq!(hex(&rc4(&key, &[0; 16])), "9ac7cc9a609d1ef7b2932899cde41b97");
    }

    /// MS-NLMP 4.2.4.4: "Plaintext" sealed as the first message, with the session key of 0x55s.
    #[test]
    fn messages_are_sealed_as_the_specification_has_it() {
        let mut s = Sealed::new(&[0x55; 16]);
        assert_eq!(hex(&s.out.signing), "4788dc861b4782f35d43fd98fe1a2d39");
        let sealed = s.seal(&utf16("Plaintext")).unwrap();
        assert_eq!(hex(&sealed), "010000007fb38ec5c55d49760000000054e50165bf1936dc996020c1811b0f06fb5f");
        let mut server = Sealed::new(&[0x55; 16]).turned();
        assert_eq!(server.open(&sealed).unwrap(), utf16("Plaintext"));
    }

    /// What follows the kinds' signature is numbered after it, and encrypted from the start.
    #[test]
    fn the_kinds_signature_leaves_the_cipher_as_it_was() {
        let (mut me, mut server) = (Sealed::new(&[7; 16]), Sealed::new(&[7; 16]).turned());
        let signature = me.sign_kinds(b"kinds").unwrap();
        assert!(!Sealed::new(&[7; 16]).turned().signed_kinds(b"other kinds", &signature));
        assert!(!Sealed::new(&[7; 16]).signed_kinds(b"kinds", &signature), "its own sent back");
        assert!(server.signed_kinds(b"kinds", &signature));
        let first = me.seal(b"one").unwrap();
        assert_eq!(first[12..16], [1, 0, 0, 0]);
        assert_eq!(first[16..], Sealed::new(&[7; 16]).seal(b"one").unwrap()[16..]);
        assert_eq!(server.open(&first).unwrap(), b"one");
    }

    #[test]
    fn a_message_changed_repeated_or_turned_round_is_refused() {
        let pair = || (Sealed::new(&[7; 16]), Sealed::new(&[7; 16]).turned());
        let (mut me, mut server) = pair();
        let (first, second) = (server.seal(b"one").unwrap(), server.seal(b"two").unwrap());
        assert_eq!(me.open(&first).unwrap(), b"one");
        assert!(me.open(&first).is_err(), "said twice");
        let (mut me, _) = pair();
        assert!(me.open(&second).is_err(), "one left out");
        for at in 0..first.len() {
            let mut changed = first.clone();
            changed[at] ^= 1;
            assert!(pair().0.open(&changed).is_err(), "byte {at}");
        }
        let own = pair().0.seal(b"one").unwrap();
        assert!(pair().0.open(&own).is_err(), "its own message sent back");
        assert!(pair().0.open(&own[..15]).is_err());
        assert!(pair().0.open(b"").is_err());
    }
}
