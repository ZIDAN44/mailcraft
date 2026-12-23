//! NTLMv2 sign-in (MS-NLMP), as on-premises Exchange asks for it over HTTPS, and IMAP, POP3 and
//! SMTP servers as Secure Password Authentication (issue #123): a negotiate message, the
//! server's challenge, and the answer proving the password without sending it.
//! Only NTLMv2 responses are made (never the older LM or NTLMv1 ones), with no signing or
//! sealing where the connection is TLS; an LDAP directory's without it is sealed ([`seal`]).
//!
//! The challenge is hostile input: every offset and length in it is checked.

use hmac::{Hmac, KeyInit, Mac};
use md4::{Digest, Md4};
use md5::Md5;

use crate::{NetError, Result};

mod seal;

pub use seal::Sealed;

const SIGNATURE: &[u8; 8] = b"NTLMSSP\0";
const NEGOTIATE_UNICODE: u32 = 0x0000_0001;
const REQUEST_TARGET: u32 = 0x0000_0004;
const NEGOTIATE_SIGN: u32 = 0x0000_0010;
const NEGOTIATE_SEAL: u32 = 0x0000_0020;
const NEGOTIATE_NTLM: u32 = 0x0000_0200;
const ALWAYS_SIGN: u32 = 0x0000_8000;
const EXTENDED_SESSION_SECURITY: u32 = 0x0008_0000;
const NEGOTIATE_TARGET_INFO: u32 = 0x0080_0000;
const NEGOTIATE_128: u32 = 0x2000_0000;
const NEGOTIATE_KEY_EXCHANGE: u32 = 0x4000_0000;
const NEGOTIATE_56: u32 = 0x8000_0000;
const FLAGS: u32 = NEGOTIATE_UNICODE
    | REQUEST_TARGET
    | NEGOTIATE_NTLM
    | ALWAYS_SIGN
    | EXTENDED_SESSION_SECURITY
    | NEGOTIATE_TARGET_INFO
    | NEGOTIATE_128
    | NEGOTIATE_56;
/// What sealing takes besides, all of which the server has to grant.
const SEALING: u32 = NEGOTIATE_SIGN | NEGOTIATE_SEAL | NEGOTIATE_KEY_EXCHANGE | EXTENDED_SESSION_SECURITY | NEGOTIATE_128;
/// The target information kept at most.
const MAX_TARGET_INFO: usize = 4096;
/// `MsvAvFlags` (MS-NLMP 2.2.2.1), and its bit saying the answer has a [`Whole`]'s check.
const AV_FLAGS: u16 = 0x0006;
const CHECKED: u32 = 0x0000_0002;
/// `MsvAvTargetName`: what's signed in to.
const AV_TARGET_NAME: u16 = 0x0009;
/// `MsvAvChannelBindings`: the hash of the TLS channel's bindings.
const AV_CHANNEL_BINDINGS: u16 = 0x000a;
/// Where an authenticate message has its check (MS-NLMP 2.2.1.3), and what follows it: after the
/// version, which is empty when it isn't said to be there.
const CHECK_AT: usize = 72;
const CHECKED_HEADER: usize = 88;

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn hmac_md5(key: &[u8], parts: &[&[u8]]) -> [u8; 16] {
    let Ok(mut mac) = <Hmac<Md5> as KeyInit>::new_from_slice(key) else { return [0; 16] };
    for p in parts {
        mac.update(p);
    }
    mac.finalize().into_bytes().into()
}

/// The NT hash of a password: MD4 of its UTF-16.
fn nt_hash(password: &str) -> [u8; 16] {
    Md4::digest(utf16(password)).into()
}

/// NTOWFv2: the key the responses are made with.
fn response_key(user: &str, domain: &str, password: &str) -> [u8; 16] {
    let who = utf16(&format!("{}{domain}", user.to_uppercase()));
    hmac_md5(&nt_hash(password), &[&who])
}

/// The negotiate message (type 1).
pub fn negotiate() -> Vec<u8> {
    negotiate_with(FLAGS)
}

/// [`negotiate`], for a connection sealed once it's signed in.
pub fn negotiate_sealed() -> Vec<u8> {
    negotiate_with(FLAGS | SEALING)
}

fn negotiate_with(flags: u32) -> Vec<u8> {
    let mut m = Vec::with_capacity(32);
    m.extend_from_slice(SIGNATURE);
    m.extend_from_slice(&1u32.to_le_bytes());
    m.extend_from_slice(&flags.to_le_bytes());
    // Empty domain and workstation fields.
    m.extend_from_slice(&[0; 16]);
    m
}

/// What a challenge message (type 2) says.
#[derive(Debug, PartialEq, Eq)]
pub struct Challenge {
    pub flags: u32,
    pub server_challenge: [u8; 8],
    pub target_info: Vec<u8>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*b.get(at)?, *b.get(at + 1)?, *b.get(at + 2)?, *b.get(at + 3)?]))
}

/// Read a challenge message.
pub fn challenge(m: &[u8]) -> Result<Challenge> {
    let bad = || NetError::Protocol("not an NTLM challenge".into());
    if m.get(..8) != Some(SIGNATURE.as_slice()) || u32_at(m, 8) != Some(2) {
        return Err(bad());
    }
    let flags = u32_at(m, 20).ok_or_else(bad)?;
    let server_challenge: [u8; 8] = m.get(24..32).and_then(|c| c.try_into().ok()).ok_or_else(bad)?;
    let mut target_info = Vec::new();
    if let (Some(len), Some(off)) = (u16_at(m, 40), u32_at(m, 44)) {
        let (len, off) = (usize::from(len), usize::try_from(off).unwrap_or(usize::MAX));
        if len > 0 {
            target_info = m.get(off..off.saturating_add(len)).filter(|t| t.len() <= MAX_TARGET_INFO).ok_or_else(bad)?.to_vec();
        }
    }
    Ok(Challenge { flags, server_challenge, target_info })
}

/// The server's time in the target information (`MsvAvTimestamp`), when it gives one.
fn timestamp(info: &[u8]) -> Option<[u8; 8]> {
    named(info, 7)
}

/// The target information's value of this `id`, when it's `N` bytes.
fn named<const N: usize>(info: &[u8], id: u16) -> Option<[u8; N]> {
    let mut at = 0;
    while let (Some(is), Some(len)) = (u16_at(info, at), u16_at(info, at + 2)) {
        let len = usize::from(len);
        match is {
            0 => return None,
            _ if is == id && len == N => return info.get(at + 4..at + 4 + N).and_then(|t| t.try_into().ok()),
            _ => at += 4 + len,
        }
    }
    None
}

/// The target information answered with, with the TLS channel's `binding` (see
/// [`crate::stream::binding`]).
fn with_binding(info: &[u8], binding: &[u8; 16]) -> Vec<u8> {
    with_pairs(info, &[(AV_CHANNEL_BINDINGS, binding)])
}

/// The target information answered with: the server's, its pairs up to its end, with `ours` in
/// place of any of those it named, then the end.
fn with_pairs(info: &[u8], ours: &[(u16, &[u8])]) -> Vec<u8> {
    let mut out = Vec::with_capacity(info.len() + 24);
    let mut at = 0;
    while let (Some(id), Some(len)) = (u16_at(info, at), u16_at(info, at + 2)) {
        let end = at + 4 + usize::from(len);
        let Some(pair) = info.get(at..end) else { break };
        if id == 0 {
            break;
        }
        if ours.iter().all(|(our, _)| *our != id) {
            out.extend_from_slice(pair);
        }
        at = end;
    }
    for (id, value) in ours {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&u16::try_from(value.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(value);
    }
    // MsvAvEOL.
    out.extend_from_slice(&[0; 4]);
    out
}

/// The NTLMv2 response: (LM response, NT response).
fn responses(key: &[u8; 16], c: &Challenge, client_challenge: [u8; 8], time: [u8; 8]) -> (Vec<u8>, Vec<u8>) {
    let mut blob = vec![1, 1, 0, 0, 0, 0, 0, 0];
    blob.extend_from_slice(&time);
    blob.extend_from_slice(&client_challenge);
    blob.extend_from_slice(&[0; 4]);
    blob.extend_from_slice(&c.target_info);
    blob.extend_from_slice(&[0; 4]);
    let proof = hmac_md5(key, &[&c.server_challenge, &blob]);
    let mut nt = proof.to_vec();
    nt.extend_from_slice(&blob);
    let mut lm = hmac_md5(key, &[&c.server_challenge, &client_challenge]).to_vec();
    lm.extend_from_slice(&client_challenge);
    (lm, nt)
}

/// The authenticate message answering the challenge message `m` (as the server sent it,
/// decoded) as `user` with `password`: a client challenge of its own and the time now, as each
/// sign-in makes them (EWS over HTTPS; IMAP, POP and SMTP with Secure Password Authentication).
/// `binding`: the TLS channel's, which EWS over HTTPS sends (issue #249: Exchange's Extended
/// Protection refuses a sign-in without it).
pub fn answer(m: &[u8], user: &str, password: &str, binding: Option<&[u8; 16]>) -> Result<Vec<u8>> {
    Ok(authenticate(&challenge(m)?, user, password, now_filetime(), random()?, binding))
}

/// [`answer`], and what seals the connection once the server takes it; refused when the server
/// won't have it sealed. `hello` is the negotiate message as it was sent, `target` what's signed
/// in to (`ldap/dc1.corp.example`).
///
/// Nothing but this protects the sign-in, so the answer carries a check over all three messages
/// (MS-NLMP's MIC): whoever passes them on to the server can't take the sealing out of them and
/// be signed in as the user. The specification asks for it when the challenge has a time; it's
/// always sent, as a time missing may be that someone's doing. That the check is there is itself
/// under the password's proof, so it can't be taken out either.
pub fn answer_sealed(hello: &[u8], m: &[u8], user: &str, password: &str, target: &str) -> Result<(Vec<u8>, Sealed)> {
    let c = challenge(m)?;
    if c.flags & SEALING != SEALING {
        return Err(NetError::Tls("the server doesn't encrypt what follows a Windows sign-in: use SSL/TLS or STARTTLS".into()));
    }
    let session: [u8; 16] = random()?;
    let whole = Whole { session: &session, hello, challenge: m, target };
    Ok((authenticate_with(&c, user, password, now_filetime(), random()?, None, Some(&whole)), Sealed::new(&session)))
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0u8; N];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut out).map_err(|_| NetError::Protocol("no randomness".into()))?;
    Ok(out)
}

/// The time now, as Windows counts it.
fn now_filetime() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    u64::try_from(crate::data_files::outlook::filetime(now)).unwrap_or(0)
}

/// The authenticate message (type 3) answering a challenge as `user` (`DOMAIN\user`,
/// `user@domain` or a bare name) with `password`, and the TLS channel's `binding` when there
/// is one.
pub fn authenticate(c: &Challenge, user: &str, password: &str, now_filetime: u64, client_challenge: [u8; 8], binding: Option<&[u8; 16]>) -> Vec<u8> {
    authenticate_with(c, user, password, now_filetime, client_challenge, binding, None)
}

/// What a sign-in whose connection is sealed has besides.
struct Whole<'a> {
    /// The key what follows is sealed with, given to the server encrypted with one only the two
    /// can make (MS-NLMP 3.1.5.1.2).
    session: &'a [u8; 16],
    /// The two messages before, as they were sent and received.
    hello: &'a [u8],
    challenge: &'a [u8],
    target: &'a str,
}

/// [`authenticate`], for a connection sealed from there on when `whole` is given.
fn authenticate_with(
    c: &Challenge,
    user: &str,
    password: &str,
    now_filetime: u64,
    client_challenge: [u8; 8],
    binding: Option<&[u8; 16]>,
    whole: Option<&Whole<'_>>,
) -> Vec<u8> {
    let (domain, name) = match user.split_once('\\') {
        Some((d, u)) => (d.to_string(), u.to_string()),
        None => (String::new(), user.to_string()),
    };
    let key = response_key(&name, &domain, password);
    // With the server's time the LM response is left empty (MS-NLMP 3.1.5.1.2); so it is where
    // the answer has a check, which an LM response passed on alone would go without.
    let (time, lm_empty) = match timestamp(&c.target_info) {
        Some(t) => (t, true),
        None => (now_filetime.to_le_bytes(), whole.is_some()),
    };
    let info = match (whole, binding) {
        (Some(w), _) => {
            let flags = named(&c.target_info, AV_FLAGS).map_or(0, u32::from_le_bytes) | CHECKED;
            // No channel: said, so that one put in on the way is seen.
            let channel = binding.copied().unwrap_or_default();
            let ours: [(u16, &[u8]); 3] = [(AV_FLAGS, &flags.to_le_bytes()), (AV_CHANNEL_BINDINGS, &channel), (AV_TARGET_NAME, &utf16(w.target))];
            Some(with_pairs(&c.target_info, &ours))
        }
        (None, Some(b)) => Some(with_binding(&c.target_info, b)),
        (None, None) => None,
    };
    let bound;
    let c = match info {
        Some(target_info) => {
            bound = Challenge { flags: c.flags, server_challenge: c.server_challenge, target_info };
            &bound
        }
        None => c,
    };
    let (lm, nt) = responses(&key, c, client_challenge, time);
    let lm = if lm_empty { vec![0; 24] } else { lm };
    let exchanged = whole.map(|w| {
        let base = hmac_md5(&key, &[nt.get(..16).unwrap_or_default()]);
        seal::rc4(&base, w.session)
    });
    // LM, NT, domain, user, workstation; then the session key, empty for none.
    let fields: [Vec<u8>; 6] = [lm, nt, utf16(&domain), utf16(&name), Vec::new(), exchanged.unwrap_or_default()];
    let wanted = if whole.is_some() { FLAGS | SEALING } else { FLAGS };
    let flags = wanted & (c.flags | NEGOTIATE_UNICODE | NEGOTIATE_NTLM);
    let header = if whole.is_some() { CHECKED_HEADER } else { 64 };
    let mut m = Vec::with_capacity(header + fields.iter().map(Vec::len).sum::<usize>());
    m.extend_from_slice(SIGNATURE);
    m.extend_from_slice(&3u32.to_le_bytes());
    let mut offset = header;
    let mut payload = Vec::new();
    for f in &fields {
        let len = u16::try_from(f.len()).unwrap_or(0);
        m.extend_from_slice(&len.to_le_bytes());
        m.extend_from_slice(&len.to_le_bytes());
        m.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
        payload.extend_from_slice(f);
        offset += f.len();
    }
    m.extend_from_slice(&flags.to_le_bytes());
    m.resize(header, 0);
    m.extend_from_slice(&payload);
    if let Some(w) = whole {
        // Made with its own place empty.
        let check = hmac_md5(w.session, &[w.hello, w.challenge, &m]);
        if let Some(place) = m.get_mut(CHECK_AT..CHECKED_HEADER) {
            place.copy_from_slice(&check);
        }
    }
    m
}

/// Check an authenticate message against the password (for the test server).
#[cfg(test)]
pub fn verify(c: &Challenge, m: &[u8], user: &str, domain: &str, password: &str) -> bool {
    let field = |at: usize| -> Option<&[u8]> {
        let len = usize::from(u16_at(m, at)?);
        let off = usize::try_from(u32_at(m, at + 4)?).ok()?;
        m.get(off..off + len)
    };
    let (Some(nt), Some(u)) = (field(20), field(36)) else { return false };
    if u != utf16(user).as_slice() || nt.len() < 16 {
        return false;
    }
    let key = response_key(user, domain, password);
    let (proof, blob) = nt.split_at(16);
    hmac_md5(&key, &[&c.server_challenge, blob]) == proof
}

/// What seals the connection signed in to with the authenticate message `m`, on the server's side
/// (for the test server), which had `hello` and sent `asked`; `None` where, as a domain
/// controller finds it, any of the three was changed on its way.
#[cfg(test)]
pub fn sealed_by(hello: &[u8], asked: &[u8], m: &[u8], user: &str, domain: &str, password: &str) -> Option<Sealed> {
    let field = |at: usize| -> Option<&[u8]> {
        let off = usize::try_from(u32_at(m, at + 4)?).ok()?;
        m.get(off..off + usize::from(u16_at(m, at)?))
    };
    if u32_at(m, 60)? & SEALING != SEALING {
        return None;
    }
    let base = hmac_md5(&response_key(user, domain, password), &[field(20)?.get(..16)?]);
    let session: [u8; 16] = seal::rc4(&base, field(52)?).try_into().ok()?;
    // The proof, then the blob's own header before the target information.
    let flags = named(field(20)?.get(16 + 28..)?, AV_FLAGS).map_or(0, u32::from_le_bytes);
    let mut unchecked = m.to_vec();
    unchecked.get_mut(CHECK_AT..CHECKED_HEADER)?.fill(0);
    let right = hmac_md5(&session, &[hello, asked, &unchecked]);
    (flags & CHECKED != 0 && m.get(CHECK_AT..CHECKED_HEADER)? == right).then(|| Sealed::new(&session).turned())
}

/// A challenge message (for the test server), which offers sealing, with the time as every
/// domain controller's.
#[cfg(test)]
pub fn make_sealing_challenge(server_challenge: [u8; 8]) -> Vec<u8> {
    with_sealing(&make_challenge(server_challenge, &[7, 0, 8, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0]), true)
}

/// A negotiate or challenge message with sealing put in or taken out, as someone on the way could.
#[cfg(test)]
pub fn with_sealing(m: &[u8], on: bool) -> Vec<u8> {
    let at = if u32_at(m, 8) == Some(2) { 20 } else { 12 };
    let flags = u32_at(m, at).unwrap();
    let mut m = m.to_vec();
    m[at..at + 4].copy_from_slice(&if on { flags | SEALING } else { flags & !(NEGOTIATE_SIGN | NEGOTIATE_SEAL) }.to_le_bytes());
    m
}

/// A challenge message (for the test server).
#[cfg(test)]
pub fn make_challenge(server_challenge: [u8; 8], target_info: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    m.extend_from_slice(SIGNATURE);
    m.extend_from_slice(&2u32.to_le_bytes());
    m.extend_from_slice(&[0, 0, 0, 0, 48, 0, 0, 0]);
    m.extend_from_slice(&FLAGS.to_le_bytes());
    m.extend_from_slice(&server_challenge);
    m.extend_from_slice(&[0; 8]);
    let len = u16::try_from(target_info.len()).unwrap_or(0).to_le_bytes();
    m.extend_from_slice(&len);
    m.extend_from_slice(&len);
    m.extend_from_slice(&48u32.to_le_bytes());
    m.extend_from_slice(target_info);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    // MS-NLMP 4.2.4: NTLMv2 authentication, user "User", domain "Domain", password "Password".
    const TARGET: &[u8] = &[
        0x02, 0x00, 0x0c, 0x00, 0x44, 0x00, 0x6f, 0x00, 0x6d, 0x00, 0x61, 0x00, 0x69, 0x00, 0x6e, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x53, 0x00, 0x65,
        0x00, 0x72, 0x00, 0x76, 0x00, 0x65, 0x00, 0x72, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn the_specification_vectors() {
        assert_eq!(hex(&nt_hash("Password")), "a4f49c406510bdcab6824ee7c30fd852");
        let key = response_key("User", "Domain", "Password");
        assert_eq!(hex(&key), "0c868a403bfd7a93a3001ef22ef02e3f");
        let c = Challenge { flags: FLAGS, server_challenge: [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef], target_info: TARGET.to_vec() };
        let (lm, nt) = responses(&key, &c, [0xaa; 8], [0; 8]);
        assert_eq!(hex(&lm), "86c35097ac9cec102554764a57cccc19aaaaaaaaaaaaaaaa");
        assert_eq!(hex(nt.get(..16).unwrap()), "68cd0ab851e51c96aabc927bebef6a1c");
    }

    /// MS-NLMP 4.2.4.2.3: the session key, as the server is given it.
    #[test]
    fn the_session_key_is_given_encrypted() {
        let c = Challenge { flags: u32::MAX, server_challenge: [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef], target_info: TARGET.to_vec() };
        // Encrypted with the key the specification's own answer makes.
        let key = response_key("User", "Domain", "Password");
        let (_, nt) = responses(&key, &c, [0xaa; 8], [0; 8]);
        let base = hmac_md5(&key, &[&nt[..16]]);
        assert_eq!(hex(&base), "8de40ccadbc14a82f15cb0ad0de95ca3");
        assert_eq!(hex(&seal::rc4(&base, &[0x55; 16])), "c5dad2544fc9799094ce1ce90bc9d03e");
        // A server that won't seal isn't answered.
        let hello = negotiate_sealed();
        assert!(matches!(answer_sealed(&hello, &make_challenge([7; 8], &[]), "riley", "pw", "ldap/dc1"), Err(NetError::Tls(_))));
        let asked = make_sealing_challenge([7; 8]);
        let (m, mut me) = answer_sealed(&hello, &asked, "CORP\\riley", "pw", "ldap/dc1").unwrap();
        let mut server = sealed_by(&hello, &asked, &m, "riley", "CORP", "pw").unwrap();
        assert_eq!(server.open(&me.seal(b"hello").unwrap()).unwrap(), b"hello");
        assert_eq!(me.open(&server.seal(b"and you").unwrap()).unwrap(), b"and you");
    }

    /// Without TLS the answer says what it's for, that there's no channel, and that it's checked;
    /// and nothing of the three messages can be changed on its way, whether or not the challenge
    /// says the time.
    #[test]
    fn a_sealed_sign_in_is_checked_whole() {
        let hello = negotiate_sealed();
        let flagged = [&[6u8, 0, 4, 0, 1, 0, 0, 0][..], TARGET].concat();
        for asked in
            [make_sealing_challenge([7; 8]), with_sealing(&make_challenge([7; 8], &flagged), true), with_sealing(&make_challenge([7; 8], &[]), true)]
        {
            let (m, _) = answer_sealed(&hello, &asked, "CORP\\riley", "pw", "ldap/dc1.corp.example").unwrap();
            assert!(verify(&challenge(&asked).unwrap(), &m, "riley", "CORP", "pw"));
            let (nt_len, nt_off) = (usize::from(u16_at(&m, 20).unwrap()), usize::try_from(u32_at(&m, 24).unwrap()).unwrap());
            let info = &m[nt_off + 16 + 28..nt_off + nt_len - 4];
            let said = |id: u16| pairs(info).into_iter().filter(|(is, _)| *is == id).map(|(_, v)| v).collect::<Vec<_>>();
            let from_it = pairs(&challenge(&asked).unwrap().target_info).iter().any(|(id, _)| *id == AV_FLAGS);
            assert_eq!(said(AV_FLAGS), [vec![if from_it { 3 } else { 2 }, 0, 0, 0]], "what the server said of itself is kept");
            assert_eq!((said(AV_CHANNEL_BINDINGS), said(AV_TARGET_NAME)), (vec![vec![0; 16]], vec![utf16("ldap/dc1.corp.example")]));
            // No LM response, which would sign in by itself with none of this.
            assert_eq!(m[64..72], [0; 8]);
            let lm = usize::try_from(u32_at(&m, 16).unwrap()).unwrap();
            assert_eq!((u16_at(&m, 12), &m[lm..lm + 24]), (Some(24), &[0u8; 24][..]));
            let taken = |hello: &[u8], asked: &[u8], m: &[u8]| sealed_by(hello, asked, m, "riley", "CORP", "pw").is_some();
            assert!(taken(&hello, &asked, &m));
            assert!(!taken(&with_sealing(&hello, false), &asked, &m) && !taken(&hello, &with_sealing(&asked, false), &m));
            for at in 0..m.len() {
                let mut changed = m.clone();
                changed[at] ^= 1;
                assert!(!taken(&hello, &asked, &changed), "byte {at}");
            }
        }
    }

    /// What mail servers and Exchange are sent, whose connections aren't sealed by it, stays as it
    /// was before LDAP's sign-in had its check.
    #[test]
    fn the_other_protocols_messages_are_as_they_were() {
        let timed = [TARGET.get(..TARGET.len() - 4).unwrap(), &[7, 0, 8, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0]].concat();
        let made = |info: &[u8], binding| {
            let c = challenge(&make_challenge([7; 8], info)).unwrap();
            hex(&hmac_md5(b"", &[&authenticate(&c, "CORP\\riley", "pw", 9, [5; 8], binding)]))
        };
        assert_eq!(hex(&negotiate()), "4e544c4d5353500001000000058288a000000000000000000000000000000000");
        assert_eq!(
            [made(TARGET, None), made(TARGET, Some(&[3; 16])), made(&timed, None), made(&timed, Some(&[3; 16]))],
            [
                "8df427a1f2ef5cf617fe12b846534004",
                "05b6207b486b346d6caa5839976d4b14",
                "8a588bf62040e4a3de50f89f34c3a9a8",
                "473e76549e8355b0ffe0d6aa8cdfd87b"
            ]
        );
    }

    #[test]
    fn a_challenge_is_answered_and_checks_out() {
        let ch = make_challenge([7; 8], TARGET);
        let c = challenge(&ch).unwrap();
        assert_eq!(c.server_challenge, [7; 8]);
        assert_eq!(c.target_info, TARGET);
        let m = authenticate(&c, "CORP\\riley", "pw", 0, [3; 8], None);
        assert!(verify(&c, &m, "riley", "CORP", "pw"));
        assert!(!verify(&c, &m, "riley", "CORP", "wrong"));
        assert!(negotiate().starts_with(SIGNATURE));
        // Junk is refused, never a crash.
        assert!(challenge(b"NTLMSSP\0").is_err());
        assert!(challenge(&[0; 3]).is_err());
        let mut lying = ch.clone();
        lying[44] = 0xff;
        assert!(challenge(&lying).is_err());
        assert_eq!(timestamp(&[7, 0, 8, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0]), Some([1, 2, 3, 4, 5, 6, 7, 8]));
        assert_eq!(timestamp(&[9, 0, 0xff, 0xff]), None);
    }

    /// The pairs of a target information list, as (id, value), up to its end.
    fn pairs(info: &[u8]) -> Vec<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        let mut at = 0;
        while let (Some(id), Some(len)) = (u16_at(info, at), u16_at(info, at + 2)) {
            let end = at + 4 + usize::from(len);
            out.push((id, info.get(at + 4..end).unwrap_or_default().to_vec()));
            if id == 0 {
                break;
            }
            at = end;
        }
        out
    }

    /// Over HTTPS the answer carries the channel's bindings (issue #249: Exchange's Extended
    /// Protection refused a sign-in without them, which read as a wrong password): the server's
    /// pairs kept in their order, the bindings' hash after them (once, replacing any the server
    /// named), then the end; and the answer still proves the password.
    #[test]
    fn the_channel_binding_goes_in_the_answer() {
        let c = challenge(&make_challenge([7; 8], TARGET)).unwrap();
        let binding = [0x5a; 16];
        let m = authenticate(&c, "CORP\\riley", "pw", 0, [3; 8], Some(&binding));
        assert!(verify(&c, &m, "riley", "CORP", "pw"));
        let nt_len = usize::from(u16_at(&m, 20).unwrap());
        let nt_off = usize::try_from(u32_at(&m, 24).unwrap()).unwrap();
        // The NT response: its proof (16), the blob's header (28), the target information, 4 zeros.
        let info = m.get(nt_off + 16 + 28..nt_off + nt_len - 4).unwrap();
        let got = pairs(info);
        let ids: Vec<u16> = got.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [2, 1, AV_CHANNEL_BINDINGS, 0]);
        assert_eq!(got[2].1, binding);
        // A server that named bindings already (all zeros, as some do): replaced, not doubled.
        let named = with_binding(&with_binding(TARGET, &[0; 16]), &binding);
        assert_eq!(pairs(&named).iter().filter(|(id, _)| *id == AV_CHANNEL_BINDINGS).count(), 1);
        assert_eq!(pairs(&named)[2].1, binding);
        // Without one (IMAP, POP and SMTP): the server's list as it sent it.
        let plain = authenticate(&c, "CORP\\riley", "pw", 0, [3; 8], None);
        assert!(!plain.windows(4).any(|w| w == [0x0a, 0, 16, 0]));
        // Target information cut short or lying about its lengths: answered, never a panic.
        for cut in 0..TARGET.len() {
            let _ = with_binding(&TARGET[..cut], &binding);
        }
        let _ = with_binding(&[1, 0, 0xff, 0xff, 1], &binding);
    }
}
