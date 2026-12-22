//! Small no_std synchronization primitives for kernel-owned shared state.
use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

/// A non-reentrant spin mutex.
///
/// Do not acquire this lock from an interrupt handler if interrupted code can
/// hold it. Use an IRQ-save lock variant before sharing locks with IRQ context.
pub struct SpinLock<T: ?Sized> {
    held: AtomicBool,
    value: UnsafeCell<T>,
}

unsafe impl<T: ?Sized + Send> Send for SpinLock<T> {}
unsafe impl<T: ?Sized + Send> Sync for SpinLock<T> {}

impl<T> SpinLock<T> {
    pub const fn new(value: T) -> Self {
        Self { held: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    pub fn into_inner(self) -> T {
        self.value.into_inner()
    }
}

impl<T: ?Sized> SpinLock<T> {
    pub fn lock(&self) -> SpinLockGuard<'_, T> {
        while self.held.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            while self.held.load(Ordering::Relaxed) {
                spin_loop();
            }
        }
        SpinLockGuard { lock: self }
    }

    pub fn try_lock(&self) -> Option<SpinLockGuard<'_, T>> {
        self.held.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| SpinLockGuard { lock: self })
    }

    pub fn is_locked(&self) -> bool {
        self.held.load(Ordering::Relaxed)
    }

    pub fn get_mut(&mut self) -> &mut T {
        self.value.get_mut()
    }
}

pub struct SpinLockGuard<'a, T: ?Sized> {
    lock: &'a SpinLock<T>,
}

impl<T: ?Sized> Deref for SpinLockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.lock.value.get() }
    }
}

impl<T: ?Sized> DerefMut for SpinLockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T: ?Sized> Drop for SpinLockGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.held.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_protects_mutation() {
        let lock = SpinLock::new(7u64);
        *lock.lock() += 5;
        assert_eq!(*lock.lock(), 12);
    }

    #[test]
    fn try_lock_reports_contention() {
        let lock = SpinLock::new(());
        let guard = lock.lock();
        assert!(lock.is_locked());
        assert!(lock.try_lock().is_none());
        drop(guard);
        assert!(lock.try_lock().is_some());
    }

    #[test]
    fn mutable_access_requires_exclusive_lock_owner() {
        let mut lock = SpinLock::new(3u8);
        *lock.get_mut() = 9;
        assert_eq!(*lock.lock(), 9);
    }
}

/// Spin lock that masks local interrupts while held.
///
/// This prevents an interrupt handler on the same CPU from deadlocking when
/// it attempts to acquire a lock held by the interrupted context. It does not
/// replace the need for an SMP-safe lock; the underlying atomic lock provides
/// cross-core exclusion.
pub struct IrqSpinLock<T: ?Sized> {
    inner: SpinLock<T>,
}

unsafe impl<T: ?Sized + Send> Send for IrqSpinLock<T> {}
unsafe impl<T: ?Sized + Send> Sync for IrqSpinLock<T> {}

impl<T> IrqSpinLock<T> {
    pub const fn new(value: T) -> Self { Self { inner: SpinLock::new(value) } }
}
impl<T: ?Sized> IrqSpinLock<T> {
    pub fn lock(&self) -> IrqSpinLockGuard<'_, T> {
        let flags: u64;
        unsafe {
            core::arch::asm!("pushfq", "pop {}", "cli", out(reg) flags, options(nomem));
        }
        let guard = self.inner.lock();
        IrqSpinLockGuard { guard: Some(guard), restore_interrupts: flags & (1 << 9) != 0 }
    }
    pub fn try_lock(&self) -> Option<IrqSpinLockGuard<'_, T>> {
        let flags: u64;
        unsafe {
            core::arch::asm!("pushfq", "pop {}", "cli", out(reg) flags, options(nomem));
        }
        match self.inner.try_lock() {
            Some(guard) => Some(IrqSpinLockGuard { guard: Some(guard), restore_interrupts: flags & (1 << 9) != 0 }),
            None => {
                if flags & (1 << 9) != 0 { unsafe { core::arch::asm!("sti", options(nomem, nostack)); } }
                None
            }
        }
    }
}
pub struct IrqSpinLockGuard<'a, T: ?Sized> {
    guard: Option<SpinLockGuard<'a, T>>,
    restore_interrupts: bool,
}
impl<T: ?Sized> Deref for IrqSpinLockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T { self.guard.as_ref().expect("lock guard present") }
}
impl<T: ?Sized> DerefMut for IrqSpinLockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T { self.guard.as_mut().expect("lock guard present") }
}
impl<T: ?Sized> Drop for IrqSpinLockGuard<'_, T> {
    fn drop(&mut self) {
        drop(self.guard.take());
        if self.restore_interrupts {
            unsafe { core::arch::asm!("sti", options(nomem, nostack)); }
        }
    }
}
