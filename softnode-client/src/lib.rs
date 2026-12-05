//! Client UI and the packet format shared with the journal server.
#![warn(clippy::all, rust_2018_idioms)]

pub mod app;
pub mod error;
pub use error::{Error, Result};
