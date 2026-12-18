//! What reading a key may cost: how many of its signatures are checked, each check counted, so a
//! key or the keys of one message take a bounded time however many they carry (found in the
//! thirteenth review: a key of tens of thousands of withdrawals made in vain, each taking a
//! whole RSA check to fail, held a message up for a minute and more every time it opened).

use std::cell::Cell;
use std::collections::HashMap;

use super::*;

/// The most checks one read of a key makes, withdrawals first: more than a key's own
/// self-signatures take (a few for each user ID and subkey), few enough that a key of RSA-8192
/// signatures made in vain is read in a fraction of a second.
pub(crate) const KEY_CHECKS_MAX: usize = 256;

/// The most checks reading the keys one message brings makes, between them: one key's, as its
/// own keys take a handful (the same key in its Autocrypt header and attached, say), so a
/// message of keys made in vain takes no longer than one.
pub const MESSAGE_CHECKS_MAX: usize = KEY_CHECKS_MAX;

/// Checks left to make, shared by several reads of keys ([`super::own_only_within`],
/// [`super::info_within`]): the keys of one message.
#[derive(Debug)]
pub struct Checks {
    left: Cell<usize>,
    /// Every withdrawal checked, however many: a key the user imports ([`Checks::in_full`]).
    in_full: bool,
    /// A withdrawal was left unchecked, no checks left for it.
    passed_over: Cell<bool>,
}

impl Checks {
    /// `most` checks at most.
    pub fn new(most: usize) -> Self {
        Checks { left: Cell::new(most), in_full: false, passed_over: Cell::new(false) }
    }

    /// A read's checks for what withdraws nothing, and every withdrawal checked, however many
    /// false ones come first: a key the user imports, read away from the window (bounded by its
    /// size, a megabyte, as a key is kept), so its owner's withdrawal of it is never missed (the
    /// tenth review's), while one that comes in mail is read within [`MESSAGE_CHECKS_MAX`].
    pub fn in_full() -> Self {
        Checks { in_full: true, ..Checks::new(KEY_CHECKS_MAX) }
    }

    /// How many are left.
    pub fn left(&self) -> usize {
        self.left.get()
    }

    /// Whether every withdrawal read was checked: false when one wasn't, no checks left for it,
    /// and a read [`Checks::in_full`] could find more.
    pub fn every_withdrawal_checked(&self) -> bool {
        !self.passed_over.get()
    }
}

/// One read of a key: its checks, at most [`KEY_CHECKS_MAX`] and what's left of those it shares
/// ([`Checks`]), and what each signature checked was found to be.
pub(super) struct Read<'c> {
    shared: &'c Checks,
    left: usize,
    /// Each signature checked, by where it is in the key read: checked once however often it's
    /// asked about (withdrawals first, then again with the rest of their part).
    found: HashMap<usize, bool>,
}

impl<'c> Read<'c> {
    pub(super) fn new(shared: &'c Checks) -> Self {
        Read { shared, left: KEY_CHECKS_MAX, found: HashMap::new() }
    }

    /// Whether `s` holds, as `verify` finds: checked once, if there are checks left for it (a
    /// subkey's binding that carries the subkey's own signature back takes two); none left, it
    /// isn't taken. A withdrawal (`withdrawal`) read [`Checks::in_full`] is checked whatever's
    /// left, and spends nothing.
    pub(super) fn holds(&mut self, s: &Signature, withdrawal: bool, verify: impl Fn(&Signature) -> bool) -> bool {
        let at = std::ptr::from_ref(s) as usize;
        if let Some(held) = self.found.get(&at) {
            return *held;
        }
        let cost = if s.embedded_signature().is_some() { 2 } else { 1 };
        if !(withdrawal && self.shared.in_full) {
            if self.left < cost || self.shared.left() < cost {
                if withdrawal {
                    self.shared.passed_over.set(true);
                }
                return false;
            }
            self.left -= cost;
            self.shared.left.set(self.shared.left().saturating_sub(cost));
        }
        #[cfg(test)]
        CHECKS.with(|c| c.set(c.get() + cost));
        let held = verify(s);
        self.found.insert(at, held);
        held
    }
}

/// Whether `s`, made with `alg`, can be a signature by a key of `key`'s algorithm: one made
/// with another can't hold, and isn't checked.
pub(super) fn made_with(s: &Signature, key: PublicKeyAlgorithm) -> bool {
    let rsa = |a: PublicKeyAlgorithm| matches!(a, PublicKeyAlgorithm::RSA | PublicKeyAlgorithm::RSASign | PublicKeyAlgorithm::RSAEncrypt);
    s.config().is_some_and(|c| c.pub_alg == key || (rsa(c.pub_alg) && rsa(key)))
}

/// Whether the subkey's signature back over the primary key that `s` (a subkey's binding)
/// carries, if any, was made with the subkey's algorithm (`sub`): else it can't hold.
pub(super) fn backed_with(s: &Signature, sub: PublicKeyAlgorithm) -> bool {
    s.embedded_signature().is_none_or(|back| made_with(back, sub))
}

#[cfg(test)]
thread_local! {
    /// How many checks reads of keys made on this thread.
    pub(crate) static CHECKS: Cell<usize> = const { Cell::new(0) };
}
