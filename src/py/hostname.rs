//! PyO3 shims for `crate::hostname` (Layer-1) / [`crate::api`] (Layer-2).
//!
//! `_analyze_hostname` is infallible (the analysis runs against the fixed
//! `"latin"` target). [`HostnameAnalysis`] is the `#[pyclass]` result object: it
//! wraps the Layer-2 [`crate::api::HostnameAnalysis`] data and re-exposes its
//! fields as Python getters.

use pyo3::prelude::*;

/// Findings from a hostname homoglyph analysis.
///
/// Reports factual findings; it claims nothing about absolute safety. A
/// `suspicious == false` result is not a safety certificate (see
/// `_analyze_hostname`).
#[pyclass]
#[pyo3(name = "HostnameAnalysis")]
#[derive(Clone)]
pub struct HostnameAnalysis {
    #[pyo3(get)]
    pub suspicious: bool,
    #[pyo3(get)]
    pub scripts: Vec<String>,
    #[pyo3(get)]
    pub mixed_script: bool,
    #[pyo3(get)]
    pub has_confusables: bool,
    #[pyo3(get)]
    pub bidi_conflict: bool,
    #[pyo3(get)]
    pub bidi_control: bool,
    #[pyo3(get)]
    pub has_invisible: bool,
    #[pyo3(get)]
    pub compat_fold: bool,
    #[pyo3(get)]
    pub cross_label_script: bool,
    #[pyo3(get)]
    pub label_scripts: Vec<Vec<String>>,
    #[pyo3(get)]
    pub whole_script_confusable: bool,
    #[pyo3(get)]
    pub label_whole_script_confusable: Vec<bool>,
    #[pyo3(get)]
    pub canonical: String,
}

impl From<crate::api::HostnameAnalysis> for HostnameAnalysis {
    fn from(a: crate::api::HostnameAnalysis) -> Self {
        HostnameAnalysis {
            suspicious: a.suspicious,
            scripts: a.scripts,
            mixed_script: a.mixed_script,
            has_confusables: a.has_confusables,
            bidi_conflict: a.bidi_conflict,
            bidi_control: a.bidi_control,
            has_invisible: a.has_invisible,
            compat_fold: a.compat_fold,
            cross_label_script: a.cross_label_script,
            label_scripts: a.label_scripts,
            whole_script_confusable: a.whole_script_confusable,
            label_whole_script_confusable: a.label_whole_script_confusable,
            canonical: a.canonical,
        }
    }
}

/// `analyze_hostname(hostname, *, contractions=False) -> HostnameAnalysis`. The Python
/// `is_suspicious_hostname` reads its verdict from the `suspicious` field.
#[pyfunction]
#[pyo3(signature = (hostname, *, contractions=false))]
pub fn _analyze_hostname(hostname: &str, contractions: bool) -> HostnameAnalysis {
    crate::api::AnalyzeHostname::new()
        .contractions(contractions)
        .run(hostname)
        .into()
}
