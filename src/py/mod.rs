//! Layer 3b: the PyO3 binding for `disarm._core`.
//!
//! This module holds everything Python: the `#[pymodule]` that registers the
//! extension, the shims it registers, the exception types, and the Python warning
//! path. Each shim is a thin wrapper over a Layer-1 algorithm fn (or a Layer-2
//! [`crate::api`] fn), exposing the underscore-prefixed names the extension module
//! registers. The crate root declares this module only under the extension feature,
//! so the pure core compiles without pyo3.

// The PyO3 shim layer is an FFI boundary that must never panic on caller
// input. Lock that in structurally with the no-panic restriction lints, scoped to
// this module (the core uses `unwrap`/indexing freely under its own invariants).
// Enforced by `cargo clippy --features extension-module` (pre-push step 6).
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented
    )
)]
// A `#[pyfunction]` takes the Python call's keyword arguments one parameter each, so its
// signature is as long as the Python one and its flags arrive as `bool`s. The core is
// held to these lints; this layer mirrors an interface it does not choose.
#![allow(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    clippy::struct_excessive_bools
)]

use pyo3::prelude::*;

pub mod anomalies;
pub mod boundary;
pub mod case_fold;
pub mod collisions;
pub mod confusables;
pub mod emoji;
pub mod encoders;
pub mod encoding;
pub mod filename;
pub mod grapheme;
pub mod hostname;
pub mod log_injection;
pub mod normalize;
pub mod pipeline;
pub mod presets;
pub mod reverse;
pub mod scripts;
pub mod transliterate;
pub mod whitespace;
pub mod width;
pub mod zalgo;

/// The private compiled extension module, imported as `disarm._core` (the public
/// Python API in `python/disarm/__init__.py` wraps it). Not a public interface.
#[pymodule]
#[pyo3(name = "_core")]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<boundary::SurrogateSafe>()?;
    #[cfg(disarm_panic_probe)]
    m.add_function(wrap_pyfunction!(_panic_probe, m)?)?;
    // Core transforms
    m.add_function(wrap_pyfunction!(transliterate::_transliterate, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_transliterate_entry, m)?)?;
    m.add_function(wrap_pyfunction!(
        transliterate::_set_transliterate_fallback,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(
        transliterate::_validate_transliterate_args,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(transliterate::_find_untranslatable, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_transliterate_context, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_strip_accents, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_is_ascii, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_list_langs, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_register_lang, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_register_replacements, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_remove_replacement, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_clear_replacements, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_seal_registrations, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_registrations_sealed, m)?)?;
    m.add_function(wrap_pyfunction!(log_injection::_strip_log_injection, m)?)?;
    m.add_function(wrap_pyfunction!(normalize::_normalize, m)?)?;
    m.add_function(wrap_pyfunction!(normalize::_is_normalized, m)?)?;
    m.add_function(wrap_pyfunction!(normalize::_stream_safe, m)?)?;
    m.add_function(wrap_pyfunction!(normalize::_is_normalized_stream_safe, m)?)?;
    m.add_function(wrap_pyfunction!(confusables::_normalize_confusables, m)?)?;
    m.add_function(wrap_pyfunction!(confusables::_is_confusable, m)?)?;
    m.add_function(wrap_pyfunction!(confusables::_unmapped_confusables, m)?)?;
    m.add_function(wrap_pyfunction!(confusables::_confusable_coverage, m)?)?;
    m.add_function(wrap_pyfunction!(confusables::_find_confusables, m)?)?;
    m.add_function(wrap_pyfunction!(confusables::_decode_smuggled, m)?)?;
    m.add_class::<confusables::SmuggledPayload>()?;
    m.add_function(wrap_pyfunction!(
        confusables::_find_unmapped_confusables,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(encoders::_escape_html, m)?)?;
    m.add_function(wrap_pyfunction!(encoders::_percent_encode, m)?)?;
    m.add_function(wrap_pyfunction!(filename::_sanitize_filename, m)?)?;
    m.add_function(wrap_pyfunction!(case_fold::_fold_case, m)?)?;
    m.add_function(wrap_pyfunction!(case_fold::_is_case_fold_stable, m)?)?;
    m.add_function(wrap_pyfunction!(collisions::_find_key_collisions, m)?)?;
    m.add_function(wrap_pyfunction!(collisions::_edit_distance, m)?)?;
    m.add_function(wrap_pyfunction!(collisions::_nearest_match, m)?)?;
    m.add_class::<collisions::NearestMatch>()?;
    m.add_function(wrap_pyfunction!(whitespace::_collapse_whitespace, m)?)?;
    m.add_function(wrap_pyfunction!(whitespace::_strip_control_chars, m)?)?;
    m.add_function(wrap_pyfunction!(whitespace::_strip_zero_width_chars, m)?)?;
    m.add_function(wrap_pyfunction!(scripts::_detect_scripts, m)?)?;
    m.add_function(wrap_pyfunction!(scripts::_is_mixed_script, m)?)?;
    m.add_function(wrap_pyfunction!(scripts::_has_bidi_conflict, m)?)?;
    m.add_function(wrap_pyfunction!(scripts::_has_bidi_control, m)?)?;
    m.add_function(wrap_pyfunction!(scripts::_inspect_auto_lang, m)?)?;

    // Batch APIs (single PyO3 boundary crossing for N strings)
    m.add_function(wrap_pyfunction!(transliterate::_transliterate_batch, m)?)?;
    m.add_function(wrap_pyfunction!(transliterate::_strip_accents_batch, m)?)?;
    m.add_function(wrap_pyfunction!(normalize::_normalize_batch, m)?)?;

    // Stateful classes
    m.add_class::<pipeline::_TextPipeline>()?;
    m.add_function(wrap_pyfunction!(pipeline::_get_pipeline, m)?)?;
    m.add_function(wrap_pyfunction!(pipeline::_list_profiles, m)?)?;

    // Precompiled pipelines
    m.add_function(wrap_pyfunction!(presets::_canonicalize, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_is_canonical, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_skeleton_key, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_ml_normalize, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_catalog_key, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_strip_format, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_search_key, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_sort_key, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_strip_bidi, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_strip_tags, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_fold_punctuation, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_strip_variation_selectors, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_strip_noncharacters, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_strip_pua, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_canonicalize_strict, m)?)?;
    m.add_function(wrap_pyfunction!(presets::_strip_obfuscation, m)?)?;

    // Zalgo detection and stripping
    m.add_function(wrap_pyfunction!(zalgo::_is_zalgo, m)?)?;
    m.add_function(wrap_pyfunction!(zalgo::_strip_zalgo, m)?)?;

    // Grapheme cluster functions
    m.add_function(wrap_pyfunction!(grapheme::_grapheme_len, m)?)?;
    m.add_function(wrap_pyfunction!(grapheme::_grapheme_split, m)?)?;
    m.add_function(wrap_pyfunction!(grapheme::_grapheme_truncate, m)?)?;
    m.add_function(wrap_pyfunction!(width::_terminal_width, m)?)?;
    m.add_function(wrap_pyfunction!(width::_grapheme_width, m)?)?;

    // Hostname safety
    m.add_function(wrap_pyfunction!(hostname::_analyze_hostname, m)?)?;
    m.add_class::<hostname::HostnameAnalysis>()?;
    m.add_function(wrap_pyfunction!(anomalies::_has_anomalies, m)?)?;
    m.add_function(wrap_pyfunction!(anomalies::_anomaly_severity, m)?)?;
    m.add_function(wrap_pyfunction!(anomalies::_inspect_anomalies, m)?)?;
    m.add_function(wrap_pyfunction!(anomalies::_has_anomalies_lex, m)?)?;
    m.add_function(wrap_pyfunction!(anomalies::_inspect_anomalies_lex, m)?)?;
    m.add_class::<anomalies::AnomalyReport>()?;
    m.add_class::<anomalies::Finding>()?;
    m.add_class::<anomalies::Lexicon>()?;
    m.add_class::<collisions::KeyCollision>()?;

    // Encoding detection
    m.add_function(wrap_pyfunction!(encoding::_detect_encoding, m)?)?;
    m.add_function(wrap_pyfunction!(encoding::_decode_to_utf8, m)?)?;

    // Reverse transliteration
    m.add_function(wrap_pyfunction!(reverse::_reverse_transliterate, m)?)?;
    m.add_function(wrap_pyfunction!(reverse::_reverse_langs, m)?)?;

    // Emoji
    m.add_function(wrap_pyfunction!(emoji::_demojize, m)?)?;
    m.add_function(wrap_pyfunction!(emoji::_replace_emoji, m)?)?;
    m.add_function(wrap_pyfunction!(emoji::_set_emoji_provider, m)?)?;

    // Custom exception hierarchy (#183): DisarmError base + categorised
    // subclasses. The Error -> PyErr conversion maps each variant to one of these.
    m.add("DisarmError", m.py().get_type::<DisarmError>())?;
    m.add(
        "InvalidArgumentError",
        m.py().get_type::<InvalidArgumentError>(),
    )?;
    m.add(
        "ResourceLimitError",
        m.py().get_type::<ResourceLimitError>(),
    )?;
    m.add("UnsupportedError", m.py().get_type::<UnsupportedError>())?;

    // Resource limits exposed so the Python wrapper reads them from this single
    // source instead of re-declaring the literal and risking silent drift (#200).
    m.add("_MAX_BATCH_SIZE", crate::MAX_BATCH_SIZE)?;

    // The bundled confusables.txt release (#560), read from the same const the Rust
    // surface exposes so the Python wrapper never restates the number.
    m.add("_CONFUSABLES_VERSION", crate::api::CONFUSABLES_VERSION)?;
    m.add("_UNICODE_VERSION", crate::api::UNICODE_VERSION)?;
    m.add("_KEY_SCHEMA_VERSION", crate::api::KEY_SCHEMA_VERSION)?;

    // The zalgo defaults, read by the Python wrapper so no binding restates them: Node
    // and Ruby each kept a literal 2 after #788 raised the core's cap to 3
    // (`formal/bindings`, B1).
    m.add(
        "_DEFAULT_ZALGO_THRESHOLD",
        crate::api::DEFAULT_ZALGO_THRESHOLD,
    )?;
    m.add(
        "_DEFAULT_ZALGO_MAX_MARKS",
        crate::api::DEFAULT_ZALGO_MAX_MARKS,
    )?;

    Ok(())
}

/// Panics. A test-only entry point: `scripts/measure_binding_panics.py` calls it to
/// measure what this binding turns a Rust panic into. It exists only in a build made
/// with `RUSTFLAGS="--cfg disarm_panic_probe"`, which no release build sets.
#[cfg(disarm_panic_probe)]
#[pyfunction]
#[allow(clippy::panic)]
fn _panic_probe() -> String {
    panic!("disarm panic probe")
}

/// Emit a Python `UserWarning` via `warnings.warn`, falling back to stderr if
/// the `warnings.warn` call itself fails. (#106) Requires a `Python<'_>` token.
///
/// Prefer this over bare `eprintln!` whenever a `Python<'_>` token is at hand
/// so that Python applications can capture and redirect diagnostics.
/// Callsites that lack a `Python<'_>` token use [`emit_warning_stderr`].
pub(crate) fn emit_py_warning(py: pyo3::Python<'_>, msg: &str) {
    if py
        .import("warnings")
        .and_then(|w| w.call_method1("warn", (msg,)))
        .is_err()
    {
        emit_warning_stderr(msg);
    }
}

/// Emit a warning to stderr: the Python extension's fallback, for a call site with no
/// `Python<'_>` token (the context-dictionary loaders) or a failed `warnings.warn`. The
/// pure core writes nothing to stderr; this exists only in the extension build.
pub(crate) fn emit_warning_stderr(msg: &str) {
    // Callers already prefix their messages with "disarm: ..."; emit as-is to
    // avoid a double "disarm warning: disarm: ..." prefix (review on #106).
    eprintln!("{msg}");
}

pyo3::create_exception!(
    disarm,
    DisarmError,
    pyo3::exceptions::PyValueError,
    "Base exception for every error disarm raises.\n\n\
     Subclass of ``ValueError`` (so existing ``except ValueError`` code keeps\n\
     working); catch ``DisarmError`` to handle any disarm failure. Its\n\
     subclasses categorise the failure."
);

pyo3::create_exception!(
    disarm,
    InvalidArgumentError,
    DisarmError,
    "An argument had an invalid value or a combination of arguments was\n\
     contradictory (e.g. an unknown ``errors``/``form``/``lang`` value, or two\n\
     mutually-exclusive flags).\n\n\
     Subclass of ``disarm.DisarmError``."
);

pyo3::create_exception!(
    disarm,
    ResourceLimitError,
    DisarmError,
    "A configured resource limit was exceeded (batch size, ``grapheme_split``\n\
     input length, output size, registration cap).\n\n\
     Subclass of ``disarm.DisarmError``."
);

pyo3::create_exception!(
    disarm,
    UnsupportedError,
    DisarmError,
    "A requested operation is not supported (e.g. reverse transliteration for a\n\
     language, or auto-detecting an encoding).\n\n\
     Subclass of ``disarm.DisarmError``."
);
