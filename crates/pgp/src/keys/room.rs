//! What a key kept takes room with: what its owner signed, never what a copy carried beside it
//! unsigned, and when it's too big to keep, its oldest signatures go before a withdrawal is
//! refused.

use pgp::packet::{Subpacket, SubpacketData};

use super::*;

/// A key that makes signatures, as they name it: its fingerprint and key ID.
pub(super) struct Maker {
    fingerprint: pgp::types::Fingerprint,
    id: pgp::types::KeyId,
}

impl Maker {
    pub(super) fn of(key: &impl KeyDetails) -> Self {
        Maker { fingerprint: key.fingerprint(), id: key.legacy_key_id() }
    }
}

/// `s`, made by `maker`, with nothing in what isn't signed (its unhashed area) but that it names
/// `maker` as its maker and, for a subkey's binding, the subkey's own signature back (`back`
/// makes it, and it's trimmed so too), one of each: what [`same`] tells signatures apart by,
/// kept, and nothing else of a copy's (found in the eleventh review: a copy of the key in mail,
/// its owner's signatures each padded there, was kept at nearly 1 MiB, and the owner's
/// withdrawal, merged in later, made it too big to keep). A maker named there that isn't
/// `maker` goes (found in the twelfth review: an older signature naming its maker only there,
/// another key named first, was kept naming that one, then passed over as another's, and every
/// honest copy taken for it).
pub(super) fn trimmed(s: &Signature, maker: &Maker, back: Option<&Maker>) -> Signature {
    trimmed_at(s, maker, back).unwrap_or_else(|| s.clone())
}

/// [`trimmed`]: none when nothing is cut (rebuilt, it would be written with another header than
/// its own).
fn trimmed_at(s: &Signature, maker: &Maker, back: Option<&Maker>) -> Option<Signature> {
    let (Some(config), Some(hash), Some(made)) = (s.config(), s.signed_hash_value(), s.signature()) else { return None };
    let mut cut = false;
    // One of each kind, however many a copy repeats.
    let mut seen = [false; 3];
    let kept: Vec<Subpacket> = config
        .unhashed_subpackets
        .iter()
        .filter_map(|p| {
            let kind = match &p.data {
                SubpacketData::IssuerKeyId(id) if *id == maker.id => 0,
                SubpacketData::IssuerFingerprint(fp) if *fp == maker.fingerprint => 1,
                SubpacketData::EmbeddedSignature(_) if back.is_some() => 2,
                _ => 3,
            };
            if seen.get(kind).copied().unwrap_or(true) {
                cut = true;
                return None;
            }
            if let Some(s) = seen.get_mut(kind) {
                *s = true;
            }
            let data = match (&p.data, back) {
                (SubpacketData::EmbeddedSignature(inner), Some(back)) => match trimmed_at(inner, back, None) {
                    None => return Some(p.clone()),
                    Some(inner) => SubpacketData::EmbeddedSignature(Box::new(inner)),
                },
                _ => return Some(p.clone()),
            };
            cut = true;
            if p.is_critical { Subpacket::critical(data) } else { Subpacket::regular(data) }.ok()
        })
        .collect();
    if !cut {
        return None;
    }
    let mut config = config.clone();
    config.unhashed_subpackets = kept;
    Signature::from_config(config, hash, made.clone()).ok()
}

/// `data` (a binary public key) in at most `max` bytes: as it is when it fits, else without its
/// oldest signatures that withdraw nothing, each part keeping its newest, until it does (found in
/// the eleventh review: a withdrawal merged into a key kept near the cap made it too big, was
/// refused, and the key withdrawn stayed in use). [`Error::TooBig`] when even that isn't enough.
pub fn fit(data: &[u8], max: usize) -> Result<Vec<u8>, Error> {
    if data.len() <= max {
        return Ok(data.to_vec());
    }
    let mut key = parse_public(data)?;
    guard(Error::Malformed("a key can't be read"), || {
        loop {
            let bytes = key.to_bytes().map_err(|_| Error::Malformed("a key can't be written"))?;
            let Some(over) = bytes.len().checked_sub(max).filter(|o| *o > 0) else { return Ok(bytes) };
            if !drop_oldest(&mut key, over) {
                return Err(Error::TooBig);
            }
        }
    })
}

/// About `over` bytes of `key`'s oldest signatures dropped, none a withdrawal or a part's newest
/// that withdraws nothing; whether any was.
fn drop_oldest(key: &mut SignedPublicKey, over: usize) -> bool {
    let mut parts: Vec<&mut Vec<Signature>> = vec![&mut key.details.direct_signatures];
    parts.extend(key.details.users.iter_mut().map(|u| &mut u.signatures));
    parts.extend(key.details.user_attributes.iter_mut().map(|u| &mut u.signatures));
    parts.extend(key.public_subkeys.iter_mut().map(|s| &mut s.signatures));
    // (when it was made, its part, its place there, its size)
    let mut oldest: Vec<(i64, usize, usize, usize)> = Vec::new();
    for (p, list) in parts.iter().enumerate() {
        let newest = list.iter().enumerate().filter(|(_, s)| !withdraws(s)).max_by_key(|(_, s)| created(s)).map(|(i, _)| i);
        for (i, s) in list.iter().enumerate() {
            if !withdraws(s) && Some(i) != newest {
                oldest.push((created(s), p, i, s.write_len()));
            }
        }
    }
    oldest.sort_unstable();
    let mut gone = std::collections::HashSet::new();
    let mut freed = 0usize;
    for (_, p, i, size) in oldest {
        if freed >= over {
            break;
        }
        freed = freed.saturating_add(size);
        gone.insert((p, i));
    }
    for (p, list) in parts.into_iter().enumerate() {
        let mut i = 0;
        list.retain(|_| {
            i += 1;
            !gone.contains(&(p, i - 1))
        });
    }
    !gone.is_empty()
}
