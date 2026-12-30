//! The terminal front-end: the classic and the FrankenTUI stack.
//!
//! A crate of its own, so an edit here does not compile the core again. The
//! files stay in `src/`: upstream changes keep applying to the same paths.
//! `crate::model` and the like are the modules of the core crate `pi`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]
#![allow(dead_code, clippy::unused_async, clippy::unused_async_trait_impl)]
#![cfg_attr(
    test,
    allow(
        unused_variables,
        clippy::assertions_on_constants,
        clippy::match_same_arms,
        clippy::uninlined_format_args,
        clippy::missing_const_for_fn,
        clippy::collapsible_if
    )
)]
#![allow(
    clippy::must_use_candidate,
    clippy::doc_markdown,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::module_name_repetitions,
    clippy::similar_names,
    clippy::wildcard_imports
)]

pub use pi::*;

#[cfg(test)]
mod test_cwd_lock;
#[cfg(test)]
pub(crate) use test_cwd_lock::test_current_dir_lock;

#[cfg(feature = "tui")]
pub mod interactive;
#[cfg(feature = "ftui")]
pub mod interactive_ftui;
