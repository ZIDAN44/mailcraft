//! Files saved from the internet where the user wants them.

use std::path::Path;

/// Windows' mark that a file came from the internet (its `Zone.Identifier` stream, zone 3), as
/// browsers and mail programs add: SmartScreen checks a program before it runs, and Office opens
/// the file in Protected View. Not on one that's `harmless` (a picture that is one, plain text):
/// there it guards nothing, and Windows' Photos asks "Is this file from a trusted source?" before
/// every picture that has it (when MailCraft hands it over). Writing a file keeps the streams it
/// had, so on such a file a mark an earlier copy at its name left (an older MailCraft marked
/// pictures too) is removed. Best effort; nothing elsewhere.
pub fn mark_from_internet(path: &Path, harmless: bool) {
    if !cfg!(windows) {
        return;
    }
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    if harmless {
        let _ = std::fs::remove_file(stream);
    } else {
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}
