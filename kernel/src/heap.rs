//! Reclaiming, statically-backed early kernel heap.
//! First-fit allocation with splitting and adjacent-block coalescing.
use core::alloc::{GlobalAlloc,Layout};
use core::mem::size_of;
use core::ptr::{addr_of_mut,read,write};
use core::sync::atomic::{AtomicBool,Ordering};
use core::hint::spin_loop;

pub const HEAP_SIZE:usize=9*1024*1024;
#[repr(align(4096))] struct HeapStorage([u8;HEAP_SIZE]);
static mut HEAP_STORAGE:HeapStorage=HeapStorage([0;HEAP_SIZE]);
#[repr(C,align(16))] struct Block{size:usize,free:bool}
const HEADER:usize=size_of::<Block>();
const BACKPTR:usize=size_of::<usize>();
static INITIALIZED:AtomicBool=AtomicBool::new(false);
static LOCK:AtomicBool=AtomicBool::new(false);

pub struct KernelHeap;
impl KernelHeap{
 pub const fn new()->Self{Self}
 fn base()->usize{unsafe{addr_of_mut!(HEAP_STORAGE.0) as *mut u8 as usize}}
 fn acquire()->bool{
  let flags:u64;
  unsafe{core::arch::asm!("pushfq","pop {}","cli",out(reg) flags,options(nomem));}
  while LOCK.compare_exchange_weak(false,true,Ordering::Acquire,Ordering::Relaxed).is_err(){while LOCK.load(Ordering::Relaxed){spin_loop();}}
  flags&(1<<9)!=0
 }
 fn release(restore_interrupts:bool){
  LOCK.store(false,Ordering::Release);
  if restore_interrupts{unsafe{core::arch::asm!("sti",options(nomem,nostack));}}
 }
 unsafe fn initialize(base:usize){
  if !INITIALIZED.load(Ordering::Acquire){
   unsafe{write(base as *mut Block,Block{size:HEAP_SIZE,free:true});}
   INITIALIZED.store(true,Ordering::Release);
  }
 }
 fn align_up(value:usize,alignment:usize)->Option<usize>{value.checked_add(alignment-1).map(|v|v&!(alignment-1))}
 pub fn used(&self)->usize{
  let restore_interrupts=Self::acquire();let base=Self::base();unsafe{Self::initialize(base);}
  let mut offset=0usize;let mut used=0usize;
  while offset+HEADER<=HEAP_SIZE{
   let b=unsafe{&*((base+offset) as *const Block)};
   if b.size<HEADER||offset.saturating_add(b.size)>HEAP_SIZE{break;}
   if !b.free{used=used.saturating_add(b.size);}
   offset+=b.size;
  }
  Self::release(restore_interrupts);used
 }
 fn allocate(&self,layout:Layout)->*mut u8{
  let restore_interrupts=Self::acquire();let base=Self::base();unsafe{Self::initialize(base);}
  let mut offset=0usize;let requested=layout.size().max(1);
  while offset+HEADER<=HEAP_SIZE{
   let block_ptr=(base+offset) as *mut Block;
   let block=unsafe{&mut *block_ptr};
   if block.size<HEADER||offset.saturating_add(block.size)>HEAP_SIZE{break;}
   if block.free{
    let Some(payload)=Self::align_up(base+offset+HEADER+BACKPTR,layout.align()) else{Self::release(restore_interrupts);return core::ptr::null_mut();};
    let Some(end)=payload.checked_add(requested) else{Self::release(restore_interrupts);return core::ptr::null_mut();};
    let Some(alloc_end)=Self::align_up(end,16) else{Self::release(restore_interrupts);return core::ptr::null_mut();};
    let block_end=base+offset+block.size;
    if alloc_end<=block_end{
     let remainder=block_end-alloc_end;
     let original_size=block.size;
     if remainder>=HEADER+16{
      unsafe{write(alloc_end as *mut Block,Block{size:remainder,free:true});}
      block.size=alloc_end-(base+offset);
     }else{block.size=original_size;}
     block.free=false;
     unsafe{write((payload-BACKPTR) as *mut usize,block_ptr as usize);}
     Self::release(restore_interrupts);return payload as *mut u8;
    }
   }
   offset+=block.size;
  }
  Self::release(restore_interrupts);core::ptr::null_mut()
 }
 unsafe fn deallocate(&self,ptr:*mut u8){
  if ptr.is_null(){return;}
  let restore_interrupts=Self::acquire();let base=Self::base();let address=ptr as usize;
  if address<base+HEADER+BACKPTR||address>=base+HEAP_SIZE{Self::release(restore_interrupts);return;}
  let block_addr=unsafe{read((address-BACKPTR) as *const usize)};
  if block_addr<base||block_addr>=base+HEAP_SIZE{Self::release(restore_interrupts);return;}
  let block=block_addr as *mut Block;
  let b=unsafe{&mut *block};
  if !b.free{
   b.free=true;
   // Merge all immediately following free blocks.
   let mut next=block_addr+b.size;
   while next+HEADER<=base+HEAP_SIZE{
    let n=unsafe{&mut *(next as *mut Block)};
    if n.size<HEADER||next.saturating_add(n.size)>base+HEAP_SIZE||!n.free{break;}
    b.size=b.size.saturating_add(n.size);next=block_addr+b.size;
   }
   // Merge into a preceding free block, if one exists.
   let mut offset=0usize;let mut previous:Option<*mut Block>=None;
   while base+offset<block_addr{
    let p=(base+offset) as *mut Block;let size=unsafe{(*p).size};
    if size<HEADER||offset.saturating_add(size)>HEAP_SIZE{break;}
    if base+offset+size==block_addr{previous=Some(p);break;}
    offset+=size;
   }
   if let Some(prev)=previous{
    if unsafe{(*prev).free}{unsafe{(*prev).size=(*prev).size.saturating_add(b.size);}}
   }
  }
  Self::release(restore_interrupts);
 }
}
unsafe impl GlobalAlloc for KernelHeap{
 unsafe fn alloc(&self,layout:Layout)->*mut u8{self.allocate(layout)}
 unsafe fn dealloc(&self,ptr:*mut u8,_layout:Layout){unsafe{self.deallocate(ptr);}}
}
#[global_allocator] pub static ALLOCATOR:KernelHeap=KernelHeap::new();
