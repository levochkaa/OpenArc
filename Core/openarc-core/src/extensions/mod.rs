//! Web extensions: where they come from, how they update, what their manifests ask for and how their
//! packages are checked.

pub mod chromium;
#[cfg(test)]
mod fixture_tests;
pub mod manifest;
pub mod package;
pub mod store;
pub mod webkit_pages;
pub(crate) mod xml;
