//! PyO3 shims for `crate::normalize` (Layer-1).
//!
//! `_normalize` / `_is_normalized` propagate the native [`crate::ErrorRepr`] via `?`.
//! `_normalize_batch` is a Python-boundary batch optimization: one boundary
//! crossing for N strings, the `MAX_BATCH_SIZE` cap, and a GIL-released loop
//! (#70) since the work touches no Python objects.

use pyo3::prelude::*;
use unicode_normalization::UnicodeNormalization;

use crate::normalize::Form;

/// `normalize(text, *, form="NFC") -> str`
#[pyfunction]
#[pyo3(signature = (text, *, form = "NFC"))]
pub fn _normalize(text: &str, form: &str) -> PyResult<String> {
    Ok(crate::normalize::normalize(text, Form::parse(form)?))
}

/// `is_normalized(text, *, form="NFC") -> bool`
#[pyfunction]
#[pyo3(signature = (text, *, form = "NFC"))]
pub fn _is_normalized(text: &str, form: &str) -> PyResult<bool> {
    Ok(crate::normalize::is_normalized(text, Form::parse(form)?))
}

/// `stream_safe(text) -> str`
#[pyfunction]
pub fn _stream_safe(text: &str) -> String {
    crate::normalize::stream_safe(text)
}

/// `is_normalized_stream_safe(text, *, form="NFC") -> bool`
#[pyfunction]
#[pyo3(signature = (text, *, form = "NFC"))]
pub fn _is_normalized_stream_safe(text: &str, form: &str) -> PyResult<bool> {
    Ok(crate::normalize::is_normalized_stream_safe(
        text,
        Form::parse(form)?,
    ))
}

/// `normalize_batch(texts, *, form="NFC") -> list[str]`
#[pyfunction]
#[pyo3(signature = (texts, *, form = "NFC"))]
pub fn _normalize_batch(py: Python<'_>, texts: Vec<String>, form: &str) -> PyResult<Vec<String>> {
    let form = Form::parse(form)?;
    if texts.len() > crate::MAX_BATCH_SIZE {
        return Err(crate::ErrorRepr::BatchTooLarge {
            len: texts.len(),
            max: crate::MAX_BATCH_SIZE,
        }
        .into());
    }
    // Pick the normalizer once, then run the pure-Rust loop with the GIL released
    // (#70): the closure touches no Python objects, so other Python threads run in
    // parallel during a large batch.
    let normalize_one: fn(&str) -> String = match form {
        Form::Nfc => |t| t.nfc().collect(),
        Form::Nfd => |t| t.nfd().collect(),
        Form::Nfkc => |t| t.nfkc().collect(),
        Form::Nfkd => |t| t.nfkd().collect(),
    };
    Ok(py.detach(move || texts.iter().map(|t| normalize_one(t)).collect()))
}
