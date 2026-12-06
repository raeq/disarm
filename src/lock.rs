//! Fail-closed access to the process-wide registry locks.
//!
//! A registry is written by building its new value outside the lock and exchanging it
//! for the old one under the write lock ([`swap`]), so the write lock is held for one
//! `mem::swap` and a reader sees the old value or the new one, never a mix of the two.
//!
//! A lock is poisoned when a thread panics while holding its write guard. Nothing the
//! library does under a write guard can panic, but a poisoned lock is still not read
//! through: [`read`], [`write`], [`swap`] and [`check`] return
//! [`ErrorRepr::RegistryPoisoned`](crate::ErrorRepr::RegistryPoisoned), which every
//! fallible entry point passes on. An infallible entry point reads with
//! [`read_last_swap`] instead. Because the only write is the swap, a panic cannot
//! interrupt one, so the value a poisoned lock holds is the one the last complete swap
//! left.
//!
//! Nothing here writes to stderr. A poisoned lock leaves a structured `tl_error!`
//! record (with the `log` feature) and the error itself.

#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented
    )
)]

use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::ErrorRepr;

/// The error a poisoned `registry` lock produces, recorded once per occurrence.
fn poisoned(registry: &'static str) -> ErrorRepr {
    tl_error!("registry lock poisoned: registry={registry:?}");
    ErrorRepr::RegistryPoisoned { registry }
}

/// Fail if `lock` is poisoned. For a reader that then reads through
/// [`read_last_swap`], or that skips the lock on a fast path.
pub(crate) fn check<T>(lock: &RwLock<T>, registry: &'static str) -> Result<(), ErrorRepr> {
    if lock.is_poisoned() {
        return Err(poisoned(registry));
    }
    Ok(())
}

/// A read guard, or the error if `lock` is poisoned.
pub(crate) fn read<'a, T>(
    lock: &'a RwLock<T>,
    registry: &'static str,
) -> Result<RwLockReadGuard<'a, T>, ErrorRepr> {
    lock.read().map_err(|_| poisoned(registry))
}

/// A write guard, or the error if `lock` is poisoned.
pub(crate) fn write<'a, T>(
    lock: &'a RwLock<T>,
    registry: &'static str,
) -> Result<RwLockWriteGuard<'a, T>, ErrorRepr> {
    lock.write().map_err(|_| poisoned(registry))
}

/// The guard of a registry `Mutex`, or the error if it is poisoned.
pub(crate) fn lock_mutex<'a, T>(
    mutex: &'a Mutex<T>,
    registry: &'static str,
) -> Result<MutexGuard<'a, T>, ErrorRepr> {
    mutex.lock().map_err(|_| poisoned(registry))
}

/// A read guard even when `lock` is poisoned, for an entry point that cannot return an
/// error. It holds the value the last complete [`swap`] left (see the module docs).
pub(crate) fn read_last_swap<'a, T>(
    lock: &'a RwLock<T>,
    registry: &'static str,
) -> RwLockReadGuard<'a, T> {
    lock.read().unwrap_or_else(|e| {
        let _ = poisoned(registry);
        e.into_inner()
    })
}

/// Exchange the registry's value with `*value`: on return `*value` holds the old one,
/// for the caller to drop after the lock is released. On error nothing is exchanged.
pub(crate) fn swap<T>(
    lock: &RwLock<T>,
    value: &mut T,
    registry: &'static str,
) -> Result<(), ErrorRepr> {
    let mut guard = write(lock, registry)?;
    fault_point("swap");
    std::mem::swap(&mut *guard, value);
    Ok(())
}

#[cfg(test)]
thread_local! {
    static FAULT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Test-only fault injection: the next time this thread reaches `point`, panic there.
#[cfg(test)]
pub(crate) fn arm_fault(point: &'static str) {
    FAULT.with(|f| f.set(Some(point)));
}

/// Panic here if a test armed this `point` on this thread ([`arm_fault`]). A no-op
/// outside the unit tests.
#[cfg(test)]
pub(crate) fn fault_point(point: &'static str) {
    if FAULT.with(|f| f.get() == Some(point)) {
        FAULT.with(|f| f.set(None));
        panic!("fault injected at {point}");
    }
}

#[cfg(not(test))]
#[inline(always)]
pub(crate) fn fault_point(_point: &'static str) {}

/// True, once, if a test armed this `point` on this thread ([`arm_fault`]): the caller
/// fails there with an error instead of panicking. Always false outside the unit tests.
#[cfg(test)]
pub(crate) fn fault_fails(point: &'static str) -> bool {
    FAULT.with(|f| {
        let armed = f.get() == Some(point);
        if armed {
            f.set(None);
        }
        armed
    })
}

#[cfg(not(test))]
#[inline]
pub(crate) fn fault_fails(_point: &'static str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poisoned_lock() -> RwLock<Vec<u8>> {
        let lock = RwLock::new(vec![1]);
        std::thread::scope(|s| {
            let _ = s
                .spawn(|| {
                    let _guard = lock.write().unwrap();
                    panic!("poison the lock");
                })
                .join();
        });
        assert!(lock.is_poisoned());
        lock
    }

    #[test]
    fn a_poisoned_lock_is_an_error_to_every_fallible_accessor() {
        let lock = poisoned_lock();
        for err in [
            check(&lock, "test registry").unwrap_err(),
            read(&lock, "test registry").map(|_| ()).unwrap_err(),
            write(&lock, "test registry").map(|_| ()).unwrap_err(),
            swap(&lock, &mut vec![2], "test registry").unwrap_err(),
        ] {
            let err = crate::Error::from(err);
            assert_eq!(err.code(), "registry_poisoned");
            assert_eq!(err.kind(), crate::ErrorKind::Other);
            assert!(err.to_string().starts_with("test registry: "), "{err}");
        }
        // The infallible reader sees what the lock held before the panic, and a failed
        // swap exchanged nothing.
        assert_eq!(*read_last_swap(&lock, "test registry"), [1]);
    }

    #[test]
    fn swap_hands_back_the_old_value() {
        let lock = RwLock::new(vec![1]);
        let mut value = vec![2];
        swap(&lock, &mut value, "test registry").unwrap();
        assert_eq!(value, [1]);
        assert_eq!(*read(&lock, "test registry").unwrap(), [2]);
    }

    #[test]
    fn a_fault_in_the_swap_leaves_the_old_value_whole() {
        let lock = RwLock::new(vec![1, 2, 3]);
        std::thread::scope(|s| {
            let _ = s
                .spawn(|| {
                    arm_fault("swap");
                    swap(&lock, &mut vec![4], "test registry")
                })
                .join();
        });
        assert!(lock.is_poisoned());
        assert_eq!(*read_last_swap(&lock, "test registry"), [1, 2, 3]);
    }
}
