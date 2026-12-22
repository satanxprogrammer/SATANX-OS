//! Early physical frame allocator.
//!
//! This allocator only returns physical frame addresses. It does not dereference
//! them; a higher-half/direct-map implementation must be added before using a
//! returned frame as a virtual pointer.

pub const FRAME_SIZE: u64 = 4096;
pub const MAX_REGIONS: usize = 256;

/// Convert a physical address to its HHDM virtual address.
#[inline]
pub fn direct_map_address(hhdm_offset: u64, physical_address: u64) -> Option<u64> {
    hhdm_offset.checked_add(physical_address)
}

#[derive(Clone, Copy)]
struct Region {
    next: u64,
    end: u64,
}

impl Region {
    const EMPTY: Self = Self { next: 0, end: 0 };
}

pub struct FrameAllocator {
    regions: [Region; MAX_REGIONS],
    region_count: usize,
    cursor: usize,
}

impl FrameAllocator {
    pub const fn new() -> Self {
        Self {
            regions: [Region::EMPTY; MAX_REGIONS],
            region_count: 0,
            cursor: 0,
        }
    }

    /// Add a usable physical-memory range. Unaligned edges are excluded so
    /// every returned address names a complete, page-aligned 4 KiB frame.
    pub fn add_region(&mut self, base: u64, length: u64) -> Result<(), &'static str> {
        if length == 0 {
            return Err("empty region");
        }
        let end = base.checked_add(length).ok_or("region overflow")?;
        let aligned_start = base
            .checked_add(FRAME_SIZE - 1)
            .ok_or("alignment overflow")?
            & !(FRAME_SIZE - 1);
        let aligned_end = end & !(FRAME_SIZE - 1);
        if aligned_start >= aligned_end {
            return Ok(());
        }
        if self.region_count == MAX_REGIONS {
            return Err("region capacity reached");
        }
        self.regions[self.region_count] = Region {
            next: aligned_start,
            end: aligned_end,
        };
        self.region_count += 1;
        Ok(())
    }

    /// Clear one frame through the Limine higher-half direct map.
///
/// # Safety
/// The caller must ensure the supplied HHDM offset maps this physical frame.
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

/// Allocate one frame and return its physical address.
    pub fn allocate_frame(&mut self) -> Option<u64> {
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

    pub fn available_frames(&self) -> u64 {
        self.regions[..self.region_count]
            .iter()
            .map(|region| (region.end - region.next) / FRAME_SIZE)
            .sum()
    }

    pub fn region_count(&self) -> usize {
        self.region_count
    }
}
