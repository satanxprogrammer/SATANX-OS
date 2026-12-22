//! Physical frame allocator with a bounded reusable free list.
//!
//! The allocator manages complete 4 KiB frames from Limine usable regions.
//! Released frames are reused before the monotonic region cursors advance.

pub const FRAME_SIZE: u64 = 4096;
pub const MAX_REGIONS: usize = 256;
pub const FREE_LIST_CAPACITY: usize = 4096;

#[inline]
pub fn direct_map_address(hhdm_offset: u64, physical_address: u64) -> Option<u64> {
    hhdm_offset.checked_add(physical_address)
}

#[derive(Clone, Copy)]
struct Region {
    start: u64,
    next: u64,
    end: u64,
}

impl Region {
    const EMPTY: Self = Self { start: 0, next: 0, end: 0 };
}

pub struct FrameAllocator {
    regions: [Region; MAX_REGIONS],
    region_count: usize,
    cursor: usize,
    free_frames: [u64; FREE_LIST_CAPACITY],
    free_count: usize,
}

/// Clear one frame through the Limine higher-half direct map.
///
/// # Safety
/// The caller must ensure the HHDM maps this physical frame and that no other
/// owner is accessing it.
pub unsafe fn zero_frame(hhdm_offset: u64, physical_address: u64) -> Result<(), &'static str> {
    if physical_address & (FRAME_SIZE - 1) != 0 {
        return Err("unaligned physical frame");
    }
    let virtual_address = direct_map_address(hhdm_offset, physical_address)
        .ok_or("direct-map address overflow")?;
    if virtual_address == 0 {
        return Err("null direct-map address");
    }
    unsafe {
        core::ptr::write_bytes(virtual_address as *mut u8, 0, FRAME_SIZE as usize);
    }
    Ok(())
}

impl FrameAllocator {
    pub const fn new() -> Self {
        Self {
            regions: [Region::EMPTY; MAX_REGIONS],
            region_count: 0,
            cursor: 0,
            free_frames: [0; FREE_LIST_CAPACITY],
            free_count: 0,
        }
    }

    pub fn add_region(&mut self, base: u64, length: u64) -> Result<(), &'static str> {
        if length == 0 {
            return Err("empty region");
        }
        let end = base.checked_add(length).ok_or("region overflow")?;
        let aligned_start = base.checked_add(FRAME_SIZE - 1)
            .ok_or("alignment overflow")? & !(FRAME_SIZE - 1);
        let aligned_end = end & !(FRAME_SIZE - 1);
        if aligned_start >= aligned_end {
            return Ok(());
        }
        if self.region_count == MAX_REGIONS {
            return Err("region capacity reached");
        }
        self.regions[self.region_count] = Region {
            start: aligned_start,
            next: aligned_start,
            end: aligned_end,
        };
        self.region_count += 1;
        Ok(())
    }

    pub fn allocate_frame(&mut self) -> Option<u64> {
        if self.free_count > 0 {
            self.free_count -= 1;
            let frame = self.free_frames[self.free_count];
            self.free_frames[self.free_count] = 0;
            return Some(frame);
        }

        while self.cursor < self.region_count {
            let region = &mut self.regions[self.cursor];
            if region.next < region.end {
                let frame = region.next;
                region.next += FRAME_SIZE;
                return Some(frame);
            }
            self.cursor += 1;
        }
        None
    }

    /// Release a frame previously returned by this allocator.
    pub fn release_frame(&mut self, frame: u64) -> Result<(), &'static str> {
        if frame & (FRAME_SIZE - 1) != 0 {
            return Err("unaligned physical frame");
        }
        let allocated_here = self.regions[..self.region_count].iter()
            .any(|region| frame >= region.start && frame < region.next && frame < region.end);
        if !allocated_here {
            return Err("frame was not allocated by this allocator");
        }
        if self.free_frames[..self.free_count].contains(&frame) {
            return Err("frame already released");
        }
        if self.free_count == FREE_LIST_CAPACITY {
            return Err("free-list capacity reached");
        }
        self.free_frames[self.free_count] = frame;
        self.free_count += 1;
        Ok(())
    }

    pub fn unallocated_frames(&self) -> u64 {
        self.regions[..self.region_count].iter()
            .map(|region| (region.end - region.next) / FRAME_SIZE)
            .sum()
    }

    pub fn available_frames(&self) -> u64 {
        self.unallocated_frames().saturating_add(self.free_count as u64)
    }

    pub fn free_list_count(&self) -> usize { self.free_count }
    pub fn region_count(&self) -> usize { self.region_count }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_aligned_frames_and_exhausts_region() {
        let mut allocator = FrameAllocator::new();
        allocator.add_region(0x1003, FRAME_SIZE * 2).unwrap();
        assert_eq!(allocator.allocate_frame(), Some(0x2000));
        assert_eq!(allocator.allocate_frame(), Some(0x3000));
        assert_eq!(allocator.allocate_frame(), None);
    }

    #[test]
    fn released_frame_is_reused() {
        let mut allocator = FrameAllocator::new();
        allocator.add_region(0x1000, FRAME_SIZE * 2).unwrap();
        let frame = allocator.allocate_frame().unwrap();
        allocator.release_frame(frame).unwrap();
        assert_eq!(allocator.allocate_frame(), Some(frame));
    }

    #[test]
    fn rejects_duplicate_and_unallocated_release() {
        let mut allocator = FrameAllocator::new();
        allocator.add_region(0x1000, FRAME_SIZE * 2).unwrap();
        assert_eq!(allocator.release_frame(0x1000), Err("frame was not allocated by this allocator"));
        let frame = allocator.allocate_frame().unwrap();
        allocator.release_frame(frame).unwrap();
        assert_eq!(allocator.release_frame(frame), Err("frame already released"));
    }

    #[test]
    fn rejects_unaligned_release() {
        let mut allocator = FrameAllocator::new();
        allocator.add_region(0x1000, FRAME_SIZE).unwrap();
        assert_eq!(allocator.release_frame(0x1001), Err("unaligned physical frame"));
    }

    #[test]
    fn counts_released_frames_as_available() {
        let mut allocator = FrameAllocator::new();
        allocator.add_region(0x1000, FRAME_SIZE * 3).unwrap();
        let frame = allocator.allocate_frame().unwrap();
        assert_eq!(allocator.available_frames(), 2);
        allocator.release_frame(frame).unwrap();
        assert_eq!(allocator.available_frames(), 3);
    }
}
