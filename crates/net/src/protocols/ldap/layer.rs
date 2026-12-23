//! What a Windows sign-in puts between a connection without TLS and what's said on it (RFC 4422
//! §3.7): once signed in, each piece goes encrypted and signed, after its length.

use std::io::{self, Read, Write};

use super::Session;
use crate::exchange::{kerberos, ntlm};
use crate::stream::Stream;
use crate::{NetError, Result};

/// The longest piece taken from a server.
pub(super) const PIECE_MAX: usize = 1 << 20;

/// How a connection is sealed, by which sign-in made its keys.
pub enum Seal {
    Kerberos(Box<kerberos::Sealed>),
    Ntlm(Box<ntlm::Sealed>),
}

impl Seal {
    pub fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        match self {
            Seal::Kerberos(k) => k.seal(plain),
            Seal::Ntlm(n) => n.seal(plain),
        }
    }

    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>> {
        match self {
            Seal::Kerberos(k) => k.open(sealed),
            Seal::Ntlm(n) => n.open(sealed),
        }
    }
}

/// A stream, sealed or as it is.
pub struct Layered<S> {
    pub inner: S,
    seal: Option<Seal>,
    /// The most that's sealed at a time: what the server takes.
    piece: usize,
    /// The last piece opened, and how much of it was read.
    open: Vec<u8>,
    read: usize,
}

impl<S> Layered<S> {
    pub fn over(inner: S) -> Layered<S> {
        Layered { inner, seal: None, piece: usize::MAX, open: Vec::new(), read: 0 }
    }

    /// From here on, both ways. Only NTLM's, whose messages are numbered from nought: Kerberos's
    /// go through [`Session::seal_from_any_number`], or [`Layered::seal_pieces`].
    pub fn seal(&mut self, sealed: ntlm::Sealed) {
        self.seal = Some(Seal::Ntlm(Box::new(sealed)));
    }

    /// From here on, both ways, `piece` bytes at most in a message. Only where one of the
    /// server's messages was opened already: the next has the next number.
    pub(super) fn seal_pieces(&mut self, seal: Seal, piece: usize) {
        self.seal = Some(seal);
        self.piece = piece.max(1);
    }
}

impl<S: Read + Write> Session<Layered<S>> {
    /// Seal what follows, where the server's messages are numbered from where it likes (RFC 4121
    /// §4.2.4) and nothing says where: any dropped before the first to come wouldn't be missed,
    /// and people found would be. So one thing with a single answer is asked first, and nothing
    /// else until that has come; every message after it has the next number.
    pub(super) fn seal_from_any_number(&mut self, seal: Seal) -> Result<()> {
        self.stream.seal = Some(seal);
        self.signed_in_as().map(|_| ())
    }
}

impl Layered<Stream> {
    /// [`Stream::quiet`], with nothing left to read of what came.
    pub fn quiet(&mut self) -> bool {
        self.read >= self.open.len() && self.inner.quiet()
    }
}

fn failed(e: NetError) -> io::Error {
    match e {
        NetError::Io(e) => e,
        e => io::Error::new(io::ErrorKind::InvalidData, e.to_string()),
    }
}

impl<S: Read> Read for Layered<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(seal) = &mut self.seal else { return self.inner.read(buf) };
        // A piece may be empty: the next one, then. Not for ever.
        for _ in 0..64 {
            if self.read < self.open.len() || buf.is_empty() {
                break;
            }
            let mut length = [0u8; 4];
            self.inner.read_exact(&mut length)?;
            let n = usize::try_from(u32::from_be_bytes(length)).unwrap_or(usize::MAX);
            if n > PIECE_MAX {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "a sealed message too long to take"));
            }
            let mut sealed = vec![0u8; n];
            self.inner.read_exact(&mut sealed)?;
            self.open = seal.open(&sealed).map_err(failed)?;
            self.read = 0;
        }
        let left = self.open.get(self.read..).unwrap_or_default();
        let n = left.len().min(buf.len());
        if let (Some(to), Some(from)) = (buf.get_mut(..n), left.get(..n)) {
            to.copy_from_slice(from);
        }
        self.read = self.read.saturating_add(n);
        Ok(n)
    }
}

impl<S: Write> Write for Layered<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Some(seal) = &mut self.seal else { return self.inner.write(buf) };
        // The rest is a message of its own, asked for by whoever writes it.
        let buf = buf.get(..self.piece).unwrap_or(buf);
        let sealed = seal.seal(buf).map_err(failed)?;
        let n = u32::try_from(sealed.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        self.inner.write_all(&[n.to_be_bytes().as_slice(), &sealed].concat())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
