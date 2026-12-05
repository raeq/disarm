//! Poisoned-lock recovery for the registry locks, and the stderr sink its warning
//! falls back to (the context-dictionary loaders share that sink).

/// Recover from a poisoned `RwLock` or `Mutex` guard (read **or** write).
///
/// A poisoned lock means a thread panicked while holding it.  For **read**
/// guards, the data is structurally valid (no partial write occurred).  For
/// **write** guards, the data may have been partially modified before the panic;
/// correctness of the recovered state is the **caller's responsibility** — the
/// caller must decide whether to continue, reset, or propagate an error.
/// We log a diagnostic and return the guard rather than propagating the panic
/// to every subsequent caller. (#126)
pub(crate) fn recover_lock<T>(result: std::sync::LockResult<T>, table_name: &str) -> T {
    result.unwrap_or_else(|e| {
        // #117: identify WHICH lock was recovered and route the diagnostic
        // through Python's warnings module (a UserWarning via warnings.warn) so
        // that Python applications can capture it via the `warnings`/`logging`
        // APIs, falling back to stderr.
        // #208: binding-neutral record — `table_name` only, no content. Dual-emit
        // alongside the existing warnings/stderr path so a Python consumer watching
        // only `warnings` is unaffected (open question 4); a binding's `log` sink
        // gets the structured record.
        tl_error!("lock poisoned, recovered: table={table_name:?}");
        // H3: `{table_name:?}` (not plain `{}`) so a dynamic name could never inject
        // CR/LF into this warning; all current callers pass static literals, and the
        // debug quoting reads cleanly (`lock for "LANG_TABLES"`).
        let msg = format!(
            "disarm: lock for {table_name:?} poisoned (a thread panicked while holding the \
             lock). Recovering from poisoned state — data may be inconsistent. This is a bug; \
             please report it."
        );
        // The Python `warnings.warn` route only exists in the extension build, where
        // `crate::py` attaches to the interpreter and falls back to stderr; the pure
        // crates.io core (no pyo3) goes straight to stderr.
        #[cfg(feature = "extension-module")]
        crate::py::emit_warning_attached(&msg);
        #[cfg(not(feature = "extension-module"))]
        emit_warning_stderr(&msg);
        e.into_inner()
    })
}

/// Emit a warning to stderr.
///
/// Used by `recover_lock` and other non-PyO3 paths where a `Python<'_>` token
/// is not available. Python-context callers should prefer `emit_py_warning`
/// (which routes through `warnings.warn`) when a GIL token is at hand.
pub(crate) fn emit_warning_stderr(msg: &str) {
    // Callers already prefix their messages with "disarm: ..."; emit as-is to
    // avoid a double "disarm warning: disarm: ..." prefix (review on #106).
    eprintln!("{msg}");
}

// NOTE: a previous `recover_lock_or_clear` reset the protected table to its
// default on poison. That silently wiped one caller's registrations when an
// unrelated thread panicked (#64) — a multi-tenant blast-radius hazard. The
// registration tables now use `recover_lock` (recover the data as-is; a panic
// leaves a std collection in a valid-but-unspecified state, never UB).
