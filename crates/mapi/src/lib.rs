//! Sending from Word, Excel and other Windows programs with MailCraft (issue #409).
//!
//! Their "send as attachment" goes through Simple MAPI: Windows' `mapi32.dll` loads the DLL the
//! chosen mail app registered (`HKLM\Software\Clients\Mail\MailCraft`, the installer's) into the
//! program itself, and calls its `MAPISendMail`. This is that DLL. It reads the message
//! ([`message`]), copies its files (the program deletes its own once the call returns) and starts
//! MailCraft with them ([`hand_over`]), which opens a new message for the user to send. It never
//! sends anything itself, whatever the program asks for.
//!
//! **It runs inside someone else's program, so it must never bring it down.** The program's memory
//! is never read through a pointer: Windows is asked to copy it ([`memory`]), and answers with an
//! error where there's nothing to read. A panic is caught and said to be a failure. Nothing stays
//! behind: no threads, no state.
//!
//! Built for 32- and 64-bit programs (`packaging/windows/package.ps1`); on other systems the
//! crate is empty.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![cfg(windows)]

mod hand_over;
mod memory;
mod message;

/// What `MAPISendMail` answers (`MAPI.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum Answer {
    Success = 0,
    Failure = 2,
    TooManyFiles = 9,
    TooManyRecipients = 10,
    FileNotFound = 11,
    FileOpenFailure = 12,
    TextTooLarge = 18,
}

/// Simple MAPI's `MAPISendMail`: `message` is where the program's `MapiMessage` is, its text in
/// the system's code page.
#[allow(unsafe_code, reason = "only the exported name, which Windows looks the function up by")]
#[unsafe(no_mangle)]
pub extern "system" fn MAPISendMail(_session: usize, _window: usize, message: usize, _flags: u32, _reserved: u32) -> u32 {
    answer(message, memory::Text::CodePage)
}

/// [`MAPISendMail`] with its text in UTF-16 (`MapiMessageW`).
#[allow(unsafe_code, reason = "only the exported name, which Windows looks the function up by")]
#[unsafe(no_mangle)]
pub extern "system" fn MAPISendMailW(_session: usize, _window: usize, message: usize, _flags: u32, _reserved: u32) -> u32 {
    answer(message, memory::Text::Utf16)
}

/// The message at `at` handed over to MailCraft. A panic ends here: out of an `extern` function it
/// would end the program that called.
fn answer(at: usize, text: memory::Text) -> u32 {
    let sent = std::panic::catch_unwind(|| message::read(at, text).and_then(|m| hand_over::send(&m)));
    match sent {
        Ok(Ok(())) => Answer::Success as u32,
        Ok(Err(e)) => e as u32,
        Err(_) => Answer::Failure as u32,
    }
}
