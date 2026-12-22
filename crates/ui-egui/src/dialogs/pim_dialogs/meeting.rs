//! What's done with a meeting besides editing it: cancelled with a message to its guests, passed
//! on to someone (forwarded, delegated), a new time proposed, and the invitations waiting in the
//! Inbox; and an event copied to a new one.

use super::*;
// (Named as `super::pattern` in `propose`.)
use super::pattern;

mod cancelling;
pub(super) mod copying;
mod passing;
mod propose;
mod waiting;

pub use cancelling::{CancelForm, cancel};
pub use copying::dragged as copy_dragged;
pub use passing::{PassForm, Passing, pass};
pub use propose::{ProposeForm, propose};
pub use waiting::{WaitingForm, waiting};
