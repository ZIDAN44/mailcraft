//! What's done with a meeting besides editing it: cancelled with a message to its guests, passed
//! on to someone (forwarded, delegated), a new time proposed, and the invitations waiting in the
//! Inbox.

use super::*;
// (Named as `super::pattern` in `propose`.)
use super::pattern;

mod cancelling;
mod passing;
mod propose;
mod waiting;

pub use cancelling::{CancelForm, cancel};
pub use passing::{PassForm, Passing, pass};
pub use propose::{ProposeForm, propose};
pub use waiting::{WaitingForm, waiting};
