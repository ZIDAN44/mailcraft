//! APPEND (RFC 3501 §6.3.11): a message put in a folder, waited for as long as its size asks.

use super::*;

/// The longest a server may take over a message it was given whole, as long as an SMTP server
/// may (RFC 5321 §4.5.3.2.6).
const WAIT_MAX: Duration = Duration::from_secs(600);
/// What a message adds to the usual wait: a second for each this many bytes.
const WAIT_BYTES: u64 = 64 << 10;

/// How long the server may take to answer once it has the whole of a message of `size` bytes:
/// it may check it for viruses, or write it to a slow disk, before it does (issue #617: a big
/// message's copy for Sent Items was given up after a minute).
pub(super) fn wait_for(size: usize) -> Duration {
    let more = u64::try_from(size).unwrap_or(u64::MAX) / WAIT_BYTES;
    IO_TIMEOUT.saturating_add(Duration::from_secs(more)).min(WAIT_MAX)
}

impl<S: Read + Write + Timeouts> Conn<S> {
    /// Run a command that ends in the literal `raw`: the time it may take starts over once the
    /// server has the whole of it, however long a slow line took to send it, and the answer is
    /// waited for as [`wait_for`] says.
    fn run_ending_in(&mut self, head: &str, raw: &[u8]) -> Result<Vec<Response<'static>>> {
        let tag = self.next_tag();
        self.begin();
        let mut collected = Vec::new();
        self.send(format!("{tag} {head}{{{}}}\r\n", raw.len()).as_bytes())?;
        self.wait_continue(&tag, &mut collected)?;
        self.send(raw)?;
        self.send(b"\r\n")?;
        self.begin();
        self.get_mut().set_read_timeout(Some(wait_for(raw.len())))?;
        let answer = self.finish(&tag, collected);
        self.get_mut().set_read_timeout(Some(IO_TIMEOUT))?;
        answer
    }
}

impl<S: Read + Write + Timeouts> Client<S> {
    /// Store a message in a folder; returns its UID when the server says (UIDPLUS `APPENDUID`).
    pub fn append(&mut self, folder: &str, flags: &str, raw: &[u8]) -> Result<Option<u32>> {
        self.append_dated(folder, flags, None, raw)
    }

    /// [`Client::append`], the message received at `date` (Unix seconds) as far as the server
    /// is to know: mail moved in from elsewhere keeps the day it came, where it was all new
    /// today to every program that sorts by that.
    pub fn append_dated(&mut self, folder: &str, flags: &str, date: Option<i64>, raw: &[u8]) -> Result<Option<u32>> {
        let date = date.and_then(internal_date).map(|d| format!("\"{d}\" ")).unwrap_or_default();
        let head = format!("APPEND {} ({flags}) {date}", mailbox_arg(folder));
        self.appended = None;
        let rs = self.conn.run_ending_in(&head, raw)?;
        self.note(&rs);
        for r in rs {
            if let Response::Done { outcome, .. } = r
                && let Some(ResponseCode::AppendUid(_, uids)) = outcome.code
            {
                self.appended = uids.first().map(|m| match m {
                    imap_proto::rfc4315::UidSetMember::Uid(u) => *u,
                    imap_proto::rfc4315::UidSetMember::UidRange(r) => *r.start(),
                });
                break;
            }
        }
        Ok(self.appended)
    }
}
