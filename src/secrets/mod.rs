//! Secret hygiene for text that lands in a log (`docs/protocol.md`, "Secrets").
//!
//! Hand-written and regex-free:
//!
//! * [`check_refusal`] decides whether text names a credential at all (the
//!   event is then dropped);
//! * [`redact_line`] and [`redact_block`] keep the receipt and lose the value.
//!
//! Every matcher takes the byte position where a match may start and returns
//! the end of the longest match there, so scanning left to right reproduces the
//! leftmost-longest semantics of the awk `match()` calls.

mod redact;
mod refuse;
mod scan;

pub use redact::{redact_block, redact_line};
pub use refuse::check_refusal;

#[cfg(test)]
mod tests;
