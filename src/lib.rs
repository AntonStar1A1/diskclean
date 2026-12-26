//! DiskClean — rule-based Windows disk cache cleaner.
//!
//! Shared library used by both the GUI (`diskclean.exe`) and the CLI
//! (`diskclean-cli.exe`, the AI-facing interface).

pub mod clean;
pub mod fsutil;
pub mod model;
pub mod rules;
pub mod scan;
pub mod suggest;
pub mod winutil;
