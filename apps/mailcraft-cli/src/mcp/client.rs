//! Which agent it is (issue #255): the name a client gives itself in `initialize`
//! (`clientInfo`), and which of its requests the server is at, which `craft-mcp-server` reads and
//! doesn't hand on. Noted here from the lines as the server reads them; nothing it's given changes.

use std::cell::RefCell;
use std::io::{BufRead, Read};
use std::rc::Rc;

use serde_json::Value;

use super::ahead::Client;

/// The client's name, once it gave one.
pub(super) type AgentName = Rc<RefCell<String>>;

/// The longest line looked at: as long as the server takes.
const LINE_MAX: usize = super::INFO.max_line;

/// Lines put together from the pieces they come in.
pub(super) struct Lines {
    /// The line so far; `None` past [`LINE_MAX`], until its end.
    line: Option<Vec<u8>>,
}

impl Default for Lines {
    fn default() -> Lines {
        Lines { line: Some(Vec::new()) }
    }
}

impl Lines {
    /// `bytes` came next: each line they end is handed to `each` (one too long, as nothing).
    pub(super) fn heard(&mut self, bytes: &[u8], mut each: impl FnMut(&[u8])) {
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            if let Some(line) = &mut self.line {
                line.extend_from_slice(part.get(..LINE_MAX.saturating_sub(line.len()).saturating_add(1).min(part.len())).unwrap_or_default());
                if line.len() > LINE_MAX {
                    self.line = None;
                }
            }
            if part.ends_with(b"\n") {
                each(&self.line.replace(Vec::new()).unwrap_or_default());
            }
        }
    }
}

/// What the client sends, its name and its requests' ids noted on the way.
pub(super) struct Hears<R> {
    from: R,
    name: AgentName,
    client: Client,
    lines: Lines,
}

impl<R> Hears<R> {
    pub(super) fn new(from: R, name: AgentName, client: Client) -> Hears<R> {
        Hears { from, name, client, lines: Lines::default() }
    }

    fn heard(&mut self, bytes: &[u8]) {
        self.lines.heard(bytes, |line| {
            let said: Value = serde_json::from_slice(line).unwrap_or_default();
            self.client.at(said.get("id").cloned());
            if let Some(name) = given(&said) {
                *self.name.borrow_mut() = name;
            }
        });
    }
}

/// The name a message gives, when it's `initialize`: its title for people, else its name.
fn given(said: &Value) -> Option<String> {
    if said.get("method").and_then(Value::as_str) != Some("initialize") {
        return None;
    }
    let client = said.get("params")?.get("clientInfo")?;
    let text = |k: &str| client.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    text("title").or_else(|| text("name")).map(|s| s.chars().take(80).collect())
}

impl<R: BufRead> Read for Hears<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(into)?;
        self.heard(into.get(..n).unwrap_or_default());
        Ok(n)
    }
}

impl<R: BufRead> BufRead for Hears<R> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.from.fill_buf()
    }

    fn consume(&mut self, n: usize) {
        // What's buffered already: nothing more is read for it.
        let taken = self.from.fill_buf().ok().and_then(|b| b.get(..n)).map(<[u8]>::to_vec).unwrap_or_default();
        self.heard(&taken);
        self.from.consume(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(sent: &str, buffer: usize) -> String {
        let name = AgentName::default();
        let mut from = Hears::new(std::io::BufReader::with_capacity(buffer, sent.as_bytes()), name.clone(), Client::default());
        let mut line = Vec::new();
        let mut whole = Vec::new();
        while from.read_until(b'\n', &mut line).unwrap() > 0 {
            whole.append(&mut line);
        }
        assert_eq!(whole, sent.as_bytes(), "what the server reads is as it was sent");
        name.take()
    }

    #[test]
    fn the_name_a_client_gives_itself_is_noted() {
        let init = |info: &str| format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{\"clientInfo\":{info}}}}}\n");
        for buffer in [1, 7, 8192] {
            assert_eq!(heard(&init(r#"{"name":"claude-ai","version":"1"}"#), buffer), "claude-ai");
        }
        assert_eq!(heard(&init(r#"{"name":"claude-ai","title":"Claude"}"#), 64), "Claude");
        assert_eq!(heard(&init(r#"{"name":5}"#), 64), "");
        // A line too long isn't kept, nor what follows it lost; another method gives no name.
        let long = format!("{}\n{}", "x".repeat(LINE_MAX * 2), init(r#"{"name":"goose"}"#));
        assert_eq!(heard(&long, 8192), "goose");
        assert_eq!(heard(&init(r#"{"name":"x"}"#).replace("initialize", "tools/call"), 64), "");
        assert_eq!(heard("not json\n\n", 64), "");
    }
}
