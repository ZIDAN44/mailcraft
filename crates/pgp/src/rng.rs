//! The caller's random number generator as rPGP takes it. MailCraft's generators are rand_core
//! 0.10's (as the S/MIME crate's); rPGP 0.21 is still on rand_core 0.6, so the one given here is
//! handed on through [`Compat`]. It goes when rPGP moves (rpgp/rpgp#916).

/// A rand_core 0.10 generator, as a rand_core 0.6 one.
pub(crate) struct Compat<R>(pub(crate) R);

impl<R: rand_core::CryptoRng> rand_core06::RngCore for Compat<R> {
    fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }

    fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        self.0.fill_bytes(dest);
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core06::Error> {
        self.0.fill_bytes(dest);
        Ok(())
    }
}

impl<R: rand_core::CryptoRng> rand_core06::CryptoRng for Compat<R> {}
