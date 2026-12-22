//! x86-64 four-level page-table operations.
//! Edits the active Limine-provided address space without replacing CR3.
use crate::memory::{self, FrameAllocator, FRAME_SIZE};
const PRESENT:u64=1; const WRITABLE:u64=2; const USER:u64=4; const HUGE:u64=1<<7;
const NX:u64=1<<63; const MASK:u64=0x000f_ffff_ffff_f000;
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct PageFlags { pub writable:bool, pub user:bool, pub executable:bool }
impl PageFlags {
 pub const KERNEL_DATA:Self=Self{writable:true,user:false,executable:false};
 pub const KERNEL_CODE:Self=Self{writable:false,user:false,executable:true};
 pub const USER_DATA:Self=Self{writable:true,user:true,executable:false};
}
fn canonical(a:u64)->bool { let u=a>>48; if (a>>47)&1==0 {u==0} else {u==0xffff} }
fn indices(a:u64)->[usize;4] { [((a>>39)&511) as usize,((a>>30)&511) as usize,((a>>21)&511) as usize,((a>>12)&511) as usize] }
fn table_ptr(h:u64,p:u64)->Result<*mut u64,&'static str>{
 let v=memory::direct_map_address(h,p).ok_or("page-table HHDM address overflow")?;
 if v==0 || v&7!=0 {return Err("invalid page-table direct-map address");} Ok(v as *mut u64)
}
fn read(t:*mut u64,i:usize)->u64 {unsafe{core::ptr::read_volatile(t.add(i))}}
fn write(t:*mut u64,i:usize,v:u64){unsafe{core::ptr::write_volatile(t.add(i),v)}}
pub fn active_root()->u64 {let v:u64; unsafe{core::arch::asm!("mov {}, cr3",out(reg)v,options(nomem,nostack,preserves_flags));} v&MASK}
/// Walk the active four-level page tables. Caller guarantees HHDM coverage.
pub unsafe fn translate(h:u64,v:u64)->Result<Option<u64>,&'static str>{
 if !canonical(v){return Err("non-canonical virtual address");}
 let mut p=active_root();
 for (level,i) in indices(v).iter().copied().enumerate(){
  let e=read(table_ptr(h,p)?,i); if e&PRESENT==0{return Ok(None);}
  if level==1 && e&HUGE!=0{return Ok(Some((e&0x000f_ffff_c000_0000)|(v&0x3fff_ffff)));}
  if level==2 && e&HUGE!=0{return Ok(Some((e&0x000f_ffff_ffe0_0000)|(v&0x1f_ffff)));}
  p=e&MASK;
 }
 Ok(Some(p|(v&(FRAME_SIZE-1))))
}
/// Map a 4 KiB page. Caller serializes page-table edits and owns the VA range.
pub unsafe fn map_page(h:u64,a:&mut FrameAllocator,v:u64,p:u64,f:PageFlags)->Result<(),&'static str>{
 if !canonical(v){return Err("non-canonical virtual address");}
 if v&(FRAME_SIZE-1)!=0 || p&(FRAME_SIZE-1)!=0{return Err("virtual and physical addresses must be page aligned");}
 if p&!MASK!=0{return Err("physical address exceeds page-table address width");}
 let path=indices(v); let mut table_phys=active_root();
 for i in path.iter().take(3).copied(){
  let t=table_ptr(h,table_phys)?; let mut e=read(t,i);
  if e&PRESENT==0 {
   let frame=a.allocate_frame().ok_or("out of physical frames for page table")?;
   if let Err(err)=memory::zero_frame(h,frame){let _=a.release_frame(frame);return Err(err);}
   e=frame|PRESENT|WRITABLE|if f.user{USER}else{0}; write(t,i,e);
  } else {
   if e&HUGE!=0{return Err("cannot descend through a huge page");}
   if f.user && e&USER==0{e|=USER;write(t,i,e);}
   if f.writable && e&WRITABLE==0{e|=WRITABLE;write(t,i,e);}
  }
  table_phys=e&MASK;
 }
 let t=table_ptr(h,table_phys)?; if read(t,path[3])&PRESENT!=0{return Err("virtual page is already mapped");}
 let mut e=p|PRESENT; if f.writable{e|=WRITABLE;} if f.user{e|=USER;} if !f.executable{e|=NX;}
 write(t,path[3],e); unsafe{core::arch::asm!("invlpg [{}]",in(reg)v,options(nostack,preserves_flags));} Ok(())
}
/// Remove a 4 KiB mapping; empty intermediate tables are retained.
pub unsafe fn unmap_page(h:u64,v:u64)->Result<Option<u64>,&'static str>{
 if !canonical(v){return Err("non-canonical virtual address");}
 if v&(FRAME_SIZE-1)!=0{return Err("virtual address must be page aligned");}
 let path=indices(v); let mut p=active_root();
 for i in path.iter().take(3).copied(){let t=table_ptr(h,p)?;let e=read(t,i);if e&PRESENT==0{return Ok(None);}if e&HUGE!=0{return Err("cannot unmap a subpage of a huge mapping");}p=e&MASK;}
 let t=table_ptr(h,p)?;let old=read(t,path[3]);if old&PRESENT==0{return Ok(None);}
 write(t,path[3],0);unsafe{core::arch::asm!("invlpg [{}]",in(reg)v,options(nostack,preserves_flags));}Ok(Some(old&MASK))
}
#[cfg(test)] mod tests{
 use super::*;
 #[test]fn canonical_address_validation(){assert!(canonical(0x0000_7fff_ffff_ffff));assert!(canonical(0xffff_8000_0000_0000));assert!(!canonical(0x0000_8000_0000_0000));assert!(!canonical(0xffff_7fff_ffff_ffff));}
 #[test]fn four_level_indices(){assert_eq!(indices(0x0000_1234_5678_9abc),[0,0,0x91,0x67]);}
}
