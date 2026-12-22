//! cronwatch: a dead-man's switch for scheduled jobs.

#![deny(missing_docs)]
#![warn(clippy::pedantic)]

pub mod alert;
pub mod check;
pub mod server;
pub mod store;
