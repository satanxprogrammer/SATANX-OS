//! Bounded statically-backed early kernel bump heap.
use core::alloc::{GlobalAlloc, Layout};
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicUsize, Ordering};

pub const HEAP_SIZE: usize = 256 * 1024;

#[repr(align(4096))]
struct HeapStorage([u8; HEAP_SIZE]);

static mut HEAP_STORAGE: HeapStorage = HeapStorage([0; HEAP_SIZE]);

pub struct BumpAllocator {
    next: AtomicUsize,
}

impl BumpAllocator {
    pub const fn new() -> Self {
        Self { next: AtomicUsize::new(0) }
    }

    pub fn used(&self) -> usize {
        self.next.load(Ordering::Relaxed).min(HEAP_SIZE)
    }
}

unsafe impl GlobalAlloc for BumpAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let base = unsafe { addr_of_mut!(HEAP_STORAGE.0).cast::<u8>() as usize };
        let mut current = self.next.load(Ordering::Relaxed);
        loop {
            let Some(address) = base.checked_add(current) else { return core::ptr::null_mut(); };
            let Some(aligned) = address.checked_add(layout.align() - 1) else { return core::ptr::null_mut(); };
            let aligned = aligned & !(layout.align() - 1);
            let Some(end_address) = aligned.checked_add(layout.size().max(1)) else { return core::ptr::null_mut(); };
            let Some(end) = end_address.checked_sub(base) else { return core::ptr::null_mut(); };
            if end > HEAP_SIZE { return core::ptr::null_mut(); }
            match self.next.compare_exchange_weak(current, end, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => return aligned as *mut u8,
                Err(observed) => current = observed,
            }
        }
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {
        // Early bump allocations are reclaimed only when the heap is reset.
    }
}

#[global_allocator]
pub static ALLOCATOR: BumpAllocator = BumpAllocator::new();
