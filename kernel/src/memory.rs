//! Physical frame allocator with bounded live-allocation tracking and reuse.
pub const FRAME_SIZE:u64=4096;
pub const MAX_REGIONS:usize=256;
pub const FREE_LIST_CAPACITY:usize=131072;
pub const LIVE_FRAME_CAPACITY:usize=131072;

#[inline] pub fn direct_map_address(hhdm_offset:u64,physical_address:u64)->Option<u64>{hhdm_offset.checked_add(physical_address)}

#[derive(Clone,Copy)] struct Region{start:u64,next:u64,end:u64}
impl Region{const EMPTY:Self=Self{start:0,next:0,end:0};}

pub struct FrameAllocator{
 regions:[Region;MAX_REGIONS],region_count:usize,cursor:usize,
 free_frames:[u64;FREE_LIST_CAPACITY],free_count:usize,
 live_frames:[u64;LIVE_FRAME_CAPACITY],live_count:usize,
}

/// Clear one physical frame through the HHDM.
///
/// # Safety
/// The caller must guarantee that the HHDM maps this frame and that it has
/// exclusive ownership of the frame while clearing it.
pub unsafe fn zero_frame(hhdm_offset:u64,physical_address:u64)->Result<(),&'static str>{
 if physical_address&(FRAME_SIZE-1)!=0{return Err("unaligned physical frame");}
 let virtual_address=direct_map_address(hhdm_offset,physical_address).ok_or("direct-map address overflow")?;
 if virtual_address==0{return Err("null direct-map address");}
 unsafe{core::ptr::write_bytes(virtual_address as *mut u8,0,FRAME_SIZE as usize);} Ok(())
}
impl FrameAllocator{
 pub const fn new()->Self{Self{regions:[Region::EMPTY;MAX_REGIONS],region_count:0,cursor:0,free_frames:[0;FREE_LIST_CAPACITY],free_count:0,live_frames:[0;LIVE_FRAME_CAPACITY],live_count:0}}
 pub fn add_region(&mut self,base:u64,length:u64)->Result<(),&'static str>{
  if length==0{return Err("empty region");}
  let end=base.checked_add(length).ok_or("region overflow")?;
  let start=base.checked_add(FRAME_SIZE-1).ok_or("alignment overflow")?&!(FRAME_SIZE-1);
  let end=end&!(FRAME_SIZE-1); if start>=end{return Ok(());}
  if self.region_count==MAX_REGIONS{return Err("region capacity reached");}
  if self.regions[..self.region_count].iter().any(|r|start<r.end&&end>r.start){return Err("overlapping memory region");}
  self.regions[self.region_count]=Region{start,next:start,end};self.region_count+=1;Ok(())
 }
 fn track_live(&mut self,frame:u64)->bool{
  if self.live_count==LIVE_FRAME_CAPACITY{return false;}
  self.live_frames[self.live_count]=frame;self.live_count+=1;true
 }
 pub fn allocate_frame(&mut self)->Option<u64>{
  if self.live_count==LIVE_FRAME_CAPACITY{return None;}
  let frame=if self.free_count>0{
   self.free_count-=1;let f=self.free_frames[self.free_count];self.free_frames[self.free_count]=0;f
  }else{
   loop{if self.cursor>=self.region_count{return None;}let r=&mut self.regions[self.cursor];if r.next<r.end{let f=r.next;r.next+=FRAME_SIZE;break f;}self.cursor+=1;}
  };
  if self.track_live(frame){Some(frame)}else{None}
 }
 pub fn release_frame(&mut self,frame:u64)->Result<(),&'static str>{
  if frame&(FRAME_SIZE-1)!=0{return Err("unaligned physical frame");}
  let Some(index)=self.live_frames[..self.live_count].iter().position(|&f|f==frame) else{return Err("frame is not currently allocated");};
  if self.free_count==FREE_LIST_CAPACITY{return Err("free-list capacity reached");}
  self.live_count-=1;self.live_frames[index]=self.live_frames[self.live_count];self.live_frames[self.live_count]=0;
  self.free_frames[self.free_count]=frame;self.free_count+=1;Ok(())
 }
 pub fn unallocated_frames(&self)->u64{self.regions[..self.region_count].iter().map(|r|(r.end-r.next)/FRAME_SIZE).sum()}
 pub fn available_frames(&self)->u64{self.unallocated_frames().saturating_add(self.free_count as u64)}
 pub fn free_list_count(&self)->usize{self.free_count}
 pub fn live_allocation_count(&self)->usize{self.live_count}
 pub fn region_count(&self)->usize{self.region_count}
}

#[cfg(test)] mod tests{
 use super::*;
 #[test]fn aligned_allocation_and_exhaustion(){let mut a=FrameAllocator::new();a.add_region(0x1003,FRAME_SIZE*3).unwrap();assert_eq!(a.allocate_frame(),Some(0x2000));assert_eq!(a.allocate_frame(),Some(0x3000));assert_eq!(a.allocate_frame(),None);}
 #[test]fn released_frame_is_reused(){let mut a=FrameAllocator::new();a.add_region(0x1000,FRAME_SIZE*2).unwrap();let f=a.allocate_frame().unwrap();a.release_frame(f).unwrap();assert_eq!(a.allocate_frame(),Some(f));}
 #[test]fn rejects_unallocated_and_duplicate_release(){let mut a=FrameAllocator::new();a.add_region(0x1000,FRAME_SIZE*2).unwrap();assert_eq!(a.release_frame(0x1000),Err("frame is not currently allocated"));let f=a.allocate_frame().unwrap();a.release_frame(f).unwrap();assert_eq!(a.release_frame(f),Err("frame is not currently allocated"));}
 #[test]fn rejects_stale_release_after_reallocation(){let mut a=FrameAllocator::new();a.add_region(0x1000,FRAME_SIZE).unwrap();let f=a.allocate_frame().unwrap();a.release_frame(f).unwrap();assert_eq!(a.allocate_frame(),Some(f));assert_eq!(a.release_frame(f),Ok(()));assert_eq!(a.release_frame(f),Err("frame is not currently allocated"));}
 #[test]fn rejects_unaligned_release(){let mut a=FrameAllocator::new();a.add_region(0x1000,FRAME_SIZE).unwrap();assert_eq!(a.release_frame(0x1001),Err("unaligned physical frame"));}
 #[test]fn rejects_overlapping_regions(){let mut a=FrameAllocator::new();a.add_region(0x1000,FRAME_SIZE*2).unwrap();assert_eq!(a.add_region(0x2000,FRAME_SIZE),Err("overlapping memory region"));}
 #[test]fn available_count_tracks_releases(){let mut a=FrameAllocator::new();a.add_region(0x1000,FRAME_SIZE*3).unwrap();let f=a.allocate_frame().unwrap();assert_eq!(a.available_frames(),2);a.release_frame(f).unwrap();assert_eq!(a.available_frames(),3);}
}
