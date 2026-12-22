//! Small, allocation-free compositor primitives.
//!
//! The desktop currently has a single kernel-owned framebuffer. This module
//! establishes the geometry and damage-region contract used as window
//! surfaces and a real compositor are introduced. Coordinates are unsigned
//! screen pixels; all clipping uses saturating arithmetic.

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rect {
    pub x: u64,
    pub y: u64,
    pub width: u64,
    pub height: u64,
}

impl Rect {
    pub const EMPTY: Self = Self { x: 0, y: 0, width: 0, height: 0 };

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn clip(self, bounds: Self) -> Self {
        let x0 = self.x.max(bounds.x);
        let y0 = self.y.max(bounds.y);
        let x1 = self.x.saturating_add(self.width)
            .min(bounds.x.saturating_add(bounds.width));
        let y1 = self.y.saturating_add(self.height)
            .min(bounds.y.saturating_add(bounds.height));
        if x0 >= x1 || y0 >= y1 {
            Self::EMPTY
        } else {
            Self { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
        }
    }

    const fn touches(self, other: Self) -> bool {
        self.x <= other.x.saturating_add(other.width)
            && other.x <= self.x.saturating_add(self.width)
            && self.y <= other.y.saturating_add(other.height)
            && other.y <= self.y.saturating_add(self.height)
    }

    fn union(self, other: Self) -> Self {
        let x = if self.x < other.x { self.x } else { other.x };
        let y = if self.y < other.y { self.y } else { other.y };
        let right = self.x.saturating_add(self.width)
            .max(other.x.saturating_add(other.width));
        let bottom = self.y.saturating_add(self.height)
            .max(other.y.saturating_add(other.height));
        Self { x, y, width: right.saturating_sub(x), height: bottom.saturating_sub(y) }
    }
}

/// Borrowed ARGB surface used by the window compositor. The backing pixels
/// remain owned by the caller, so creating a view never allocates.
pub struct Surface<'a> {
    pixels: &'a [u32],
    width: u64,
    height: u64,
    stride: usize,
}

impl<'a> Surface<'a> {
    pub fn new(pixels: &'a [u32], width: u64, height: u64, stride: usize) -> Option<Self> {
        let row = usize::try_from(width).ok()?;
        let rows = usize::try_from(height).ok()?;
        if stride < row { return None; }
        let required = stride.checked_mul(rows)?;
        if pixels.len() < required { return None; }
        Some(Self { pixels, width, height, stride })
    }

    /// Composite this surface into a caller-owned framebuffer. Destination
    /// coordinates may be negative; both source and destination are clipped.
    /// Returns the exact destination damage rectangle, or None for invalid or
    /// fully off-screen surfaces.
    pub fn blit(
        &self,
        target: &mut [u32],
        target_width: u64,
        target_height: u64,
        target_stride: usize,
        dest_x: i64,
        dest_y: i64,
    ) -> Option<Rect> {
        let tw = usize::try_from(target_width).ok()?;
        let th = usize::try_from(target_height).ok()?;
        if target_stride < tw || target_stride.checked_mul(th)? > target.len() {
            return None;
        }

        let dx = dest_x as i128;
        let dy = dest_y as i128;
        let left = 0i128.max(-dx);
        let top = 0i128.max(-dy);
        let right = (self.width as i128).min(target_width as i128 - dx);
        let bottom = (self.height as i128).min(target_height as i128 - dy);
        if right <= left || bottom <= top { return None; }

        let copy_width = usize::try_from(right - left).ok()?;
        let source_x = usize::try_from(left).ok()?;
        let source_y = usize::try_from(top).ok()?;
        let target_x = usize::try_from(dx + left).ok()?;
        let target_y = usize::try_from(dy + top).ok()?;
        for row in 0..usize::try_from(bottom - top).ok()? {
            let src = (source_y + row) * self.stride + source_x;
            let dst = (target_y + row) * target_stride + target_x;
            target[dst..dst + copy_width].copy_from_slice(&self.pixels[src..src + copy_width]);
        }
        Some(Rect {
            x: u64::try_from(dx + left).ok()?,
            y: u64::try_from(dy + top).ok()?,
            width: u64::try_from(right - left).ok()?,
            height: u64::try_from(bottom - top).ok()?,
        })
    }
}

/// Bounded dirty-region accumulator. It merges touching regions and safely
/// falls back to one full-screen region when its fixed capacity is exhausted.
pub struct DamageSet<const N: usize> {
    regions: [Rect; N],
    len: usize,
    bounds: Rect,
    full: bool,
}

impl<const N: usize> DamageSet<N> {
    pub const fn new(width: u64, height: u64) -> Self {
        Self {
            regions: [Rect::EMPTY; N],
            len: 0,
            bounds: Rect { x: 0, y: 0, width, height },
            full: false,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.full = false;
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_full(&self) -> bool {
        self.full
    }

    pub fn add(&mut self, rect: Rect) {
        if self.full { return; }
        let mut merged = rect.clip(self.bounds);
        if merged.is_empty() { return; }

        // Repeat because a union may bridge two previously separate regions.
        let mut index = 0;
        while index < self.len {
            if merged.touches(self.regions[index]) {
                merged = merged.union(self.regions[index]);
                self.len -= 1;
                self.regions[index] = self.regions[self.len];
                self.regions[self.len] = Rect::EMPTY;
                index = 0;
            } else {
                index += 1;
            }
        }

        if self.len == N {
            self.regions = [Rect::EMPTY; N];
            self.regions[0] = self.bounds;
            self.len = 1;
            self.full = true;
            return;
        }
        self.regions[self.len] = merged;
        self.len += 1;
    }

    pub fn get(&self, index: usize) -> Option<Rect> {
        if index < self.len { Some(self.regions[index]) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::{DamageSet, Rect};

    #[test]
    fn surface_blit_copies_rows_and_preserves_target_stride_padding() {
        let source = [1, 2, 3, 4, 5, 6];
        let surface = super::Surface::new(&source, 3, 2, 3).unwrap();
        let mut target = [0; 12];
        let damage = surface.blit(&mut target, 4, 2, 6, 1, 0).unwrap();
        assert_eq!(damage, Rect { x: 1, y: 0, width: 3, height: 2 });
        assert_eq!(target, [0, 1, 2, 3, 0, 0, 0, 4, 5, 6, 0, 0]);
    }

    #[test]
    fn surface_blit_clips_negative_origin() {
        let source = [1, 2, 3, 4, 5, 6];
        let surface = super::Surface::new(&source, 3, 2, 3).unwrap();
        let mut target = [0; 4];
        let damage = surface.blit(&mut target, 2, 2, 2, -1, 0).unwrap();
        assert_eq!(damage, Rect { x: 0, y: 0, width: 2, height: 2 });
        assert_eq!(target, [2, 3, 5, 6]);
    }

    #[test]
    fn surface_rejects_invalid_stride_or_short_backing_storage() {
        assert!(super::Surface::new(&[0; 4], 3, 2, 2).is_none());
        assert!(super::Surface::new(&[0; 5], 3, 2, 3).is_none());
    }

    #[test]
    fn surface_blit_returns_none_when_off_screen() {
        let surface = super::Surface::new(&[1, 2, 3, 4], 2, 2, 2).unwrap();
        let mut target = [0; 4];
        assert!(surface.blit(&mut target, 2, 2, 2, 5, 5).is_none());
    }

    #[test]
    fn clips_regions_to_screen_bounds() {
        let mut damage = DamageSet::<4>::new(100, 80);
        damage.add(Rect { x: 90, y: 70, width: 30, height: 30 });
        assert_eq!(damage.get(0), Some(Rect { x: 90, y: 70, width: 10, height: 10 }));
        damage.add(Rect { x: 120, y: 90, width: 10, height: 10 });
        assert_eq!(damage.len(), 1);
    }

    #[test]
    fn merges_overlapping_and_touching_regions() {
        let mut damage = DamageSet::<4>::new(200, 100);
        damage.add(Rect { x: 10, y: 10, width: 20, height: 20 });
        damage.add(Rect { x: 30, y: 10, width: 20, height: 20 });
        assert_eq!(damage.len(), 1);
        assert_eq!(damage.get(0), Some(Rect { x: 10, y: 10, width: 40, height: 20 }));
    }

    #[test]
    fn bridging_region_merges_multiple_existing_regions() {
        let mut damage = DamageSet::<4>::new(200, 100);
        damage.add(Rect { x: 0, y: 0, width: 10, height: 10 });
        damage.add(Rect { x: 30, y: 0, width: 10, height: 10 });
        damage.add(Rect { x: 10, y: 0, width: 20, height: 10 });
        assert_eq!(damage.len(), 1);
        assert_eq!(damage.get(0), Some(Rect { x: 0, y: 0, width: 40, height: 10 }));
    }

    #[test]
    fn capacity_overflow_falls_back_to_full_screen() {
        let mut damage = DamageSet::<2>::new(100, 100);
        damage.add(Rect { x: 0, y: 0, width: 5, height: 5 });
        damage.add(Rect { x: 20, y: 20, width: 5, height: 5 });
        damage.add(Rect { x: 40, y: 40, width: 5, height: 5 });
        assert!(damage.is_full());
        assert_eq!(damage.len(), 1);
        assert_eq!(damage.get(0), Some(Rect { x: 0, y: 0, width: 100, height: 100 }));
    }

    #[test]
    fn clear_resets_full_screen_fallback() {
        let mut damage = DamageSet::<1>::new(64, 64);
        damage.add(Rect { x: 0, y: 0, width: 4, height: 4 });
        damage.add(Rect { x: 20, y: 20, width: 4, height: 4 });
        assert!(damage.is_full());
        damage.clear();
        assert!(!damage.is_full());
        assert!(damage.is_empty());
    }
}
