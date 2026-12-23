//! News feeds in JSON (JSON Feed) from a web server, their items as messages.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "items.rs"]
mod items;

fuzz_target!(|bytes: &[u8]| items::read(bytes, "application/feed+json"));
