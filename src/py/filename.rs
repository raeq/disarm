//! PyO3 shim for `crate::filename` (Layer-1).
//!
//! Validates the non-negative `max_length` contract at the boundary (#231);
//! Layer 1 / Layer 2 take an already-checked `usize`. The native
//! [`crate::ErrorRepr`] (unknown `lang`, bad `platform` or `separator`) converts to a Python
//! exception via `?` (`From<ErrorRepr> for PyErr`).

use pyo3::prelude::*;

/// `sanitize_filename(text, *, separator="_", max_length=255, platform="universal",
/// lang=None, preserve_extension=True) -> str`
///
/// Runs [`crate::api::SanitizeFilename`]. An option left out keeps the builder's
/// default, which is the Python default; the public wrapper passes every option.
#[pyfunction]
#[pyo3(signature = (text, *, separator = None, max_length = None, platform = None, lang = None, preserve_extension = None))]
pub fn _sanitize_filename(
    text: &str,
    separator: Option<&str>,
    max_length: Option<i64>,
    platform: Option<&str>,
    lang: Option<&str>,
    preserve_extension: Option<bool>,
) -> PyResult<String> {
    let mut builder = crate::api::SanitizeFilename::new();
    if let Some(max_length) = max_length {
        builder = builder.max_length(crate::error::checked_max_length(max_length)?);
    }
    // Layer 1 reads `lang` before `platform`, so an input with both wrong reports the
    // language, as it did when the platform string reached Layer 1 directly.
    crate::transliterate::validate_lang(lang)?;
    if let Some(platform) = platform {
        builder = builder.platform(platform.parse::<crate::api::Platform>()?);
    }
    if let Some(separator) = separator {
        builder = builder.separator(separator);
    }
    if let Some(lang) = lang {
        builder = builder.lang(lang);
    }
    if let Some(preserve_extension) = preserve_extension {
        builder = builder.preserve_extension(preserve_extension);
    }
    Ok(builder.try_run(text)?)
}
