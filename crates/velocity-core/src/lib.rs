//! Core domain types shared by every VELOCITY crate.
//!
//! This crate has no I/O and no async runtime dependency so it can be used by
//! the engine, storage layer, desktop shell and tests alike.

pub mod error;
pub mod model;
pub mod range;
pub mod retry;
pub mod sanitize;
pub mod state;

pub use error::{ErrorClass, VelocityError};
pub use model::*;
pub use range::{partition, ByteRange, RangeSet};
pub use retry::RetryPolicy;
pub use state::DownloadState;
