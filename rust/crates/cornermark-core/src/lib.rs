//! Cornermark's OS-independent core (spec #64, ticket F5): geometry, the screenshot document and its edits with undo,
//! annotation geometry, crop geometry and the capture overlay's selection state machine. No OS dependency and no
//! unsafe code; the Swift sources named in each module are the reference.
#![forbid(unsafe_code)]

pub mod document;
pub mod geometry;
pub mod selection;
