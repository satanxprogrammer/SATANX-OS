//! Stable, adapter-independent SATANX VGPU ABI primitives and validator.
//! No backend in this module claims hardware acceleration.
pub const ABI_MAJOR:u16=1;
pub const ABI_MINOR:u16=0;
pub const MAX_RESOURCES:usize=128;
pub const MAX_COMMAND_BYTES:usize=64*1024;
pub const MAX_COMMANDS:usize=1024;
pub const COMMAND_HEADER_BYTES:usize=16;

#[repr(C)]
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct AbiHeader{pub size:u32,pub major:u16,pub minor:u16,pub reserved:u64}
impl AbiHeader{
 pub const fn current(size:u32)->Self{Self{size,major:ABI_MAJOR,minor:ABI_MINOR,reserved:0}}
 pub fn validate(&self,minimum_size:u32)->Result<(),VgpuError>{
  if self.size<minimum_size{return Err(VgpuError::StructureTooSmall);}
  if self.major!=ABI_MAJOR{return Err(VgpuError::AbiMismatch);}
  if self.reserved!=0{return Err(VgpuError::ReservedFieldNonZero);}
  Ok(())
 }
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
#[repr(u8)]
pub enum AccelerationClass{Framebuffer=0,Software=1,Virtual3d=2,Hardware=3}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Capabilities{
 pub abi_major:u16,pub abi_minor:u16,pub acceleration:AccelerationClass,
 pub max_width:u32,pub max_height:u32,pub max_resources:u32,
 pub max_command_bytes:u32,pub feature_bits:u64,
}
pub const FEATURE_PRESENT:u64=1<<0;
pub const FEATURE_TIMELINE_FENCE:u64=1<<1;
pub const FEATURE_TEXTURES:u64=1<<2;
pub const FEATURE_SHADERS:u64=1<<3;
pub const FEATURE_VIRGL:u64=1<<4;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ResourceKind{Buffer=1,Texture=2,RenderTarget=3,Shader=4,Pipeline=5}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct ResourceHandle(pub u64);
impl ResourceHandle{
 fn new(index:usize,generation:u32)->Self{Self(((generation as u64)<<32)|(index as u64+1))}
 fn parts(self)->Option<(usize,u32)>{let low=self.0 as u32;if low==0{return None;}Some(((low-1) as usize,(self.0>>32) as u32))}
}
#[derive(Clone,Copy)]
struct Resource{generation:u32,kind:ResourceKind,bytes:u64,last_fence:u64,alive:bool}
impl Resource{const EMPTY:Self=Self{generation:0,kind:ResourceKind::Buffer,bytes:0,last_fence:0,alive:false};}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum VgpuError{
 StructureTooSmall,AbiMismatch,ReservedFieldNonZero,InvalidHandle,StaleHandle,
 ResourceTableFull,ResourceBudgetExceeded,ResourceBusy,InvalidResourceSize,
 CommandTooLarge,CommandTruncated,TooManyCommands,UnknownOpcode,
 InvalidCommandSize,InvalidSequence,UnsupportedFlags,WrongResourceKind,
 InvalidDrawCount,QueueFull,InvalidFence,InvalidSurface,BackendUnavailable,DeviceLost,UnsupportedFeature,
}

pub struct ResourceTable{entries:[Resource;MAX_RESOURCES],budget:u64,used:u64}
impl ResourceTable{
 pub const fn new(budget:u64)->Self{Self{entries:[Resource::EMPTY;MAX_RESOURCES],budget,used:0}}
 pub fn create(&mut self,kind:ResourceKind,bytes:u64)->Result<ResourceHandle,VgpuError>{
  if bytes==0{return Err(VgpuError::InvalidResourceSize);}
  let new_used=self.used.checked_add(bytes).ok_or(VgpuError::ResourceBudgetExceeded)?;
  if new_used>self.budget{return Err(VgpuError::ResourceBudgetExceeded);}
  let Some((index,entry))=self.entries.iter_mut().enumerate().find(|(_,e)|!e.alive) else{return Err(VgpuError::ResourceTableFull);};
  let generation=entry.generation.wrapping_add(1).max(1);
  *entry=Resource{generation,kind,bytes,last_fence:0,alive:true};
  self.used=new_used;Ok(ResourceHandle::new(index,generation))
 }
 fn get_mut(&mut self,handle:ResourceHandle)->Result<&mut Resource,VgpuError>{
  let (index,generation)=handle.parts().ok_or(VgpuError::InvalidHandle)?;
  let entry=self.entries.get_mut(index).ok_or(VgpuError::InvalidHandle)?;
  if !entry.alive||entry.generation!=generation{return Err(VgpuError::StaleHandle);}Ok(entry)
 }
 pub fn validate(&self,handle:ResourceHandle,kind:ResourceKind)->Result<(),VgpuError>{
  let (index,generation)=handle.parts().ok_or(VgpuError::InvalidHandle)?;
  let e=self.entries.get(index).ok_or(VgpuError::InvalidHandle)?;
  if !e.alive||e.generation!=generation{return Err(VgpuError::StaleHandle);}
  if e.kind!=kind{return Err(VgpuError::WrongResourceKind);}Ok(())
 }
 pub fn mark_used(&mut self,handle:ResourceHandle,fence:u64)->Result<(),VgpuError>{
  let e=self.get_mut(handle)?;e.last_fence=e.last_fence.max(fence);Ok(())
 }
 pub fn destroy(&mut self,handle:ResourceHandle,completed_fence:u64)->Result<(),VgpuError>{
  let e=self.get_mut(handle)?;
  if e.last_fence>completed_fence{return Err(VgpuError::ResourceBusy);}
  let bytes=e.bytes;e.alive=false;e.bytes=0;e.last_fence=0;
  self.used=self.used.saturating_sub(bytes);Ok(())
 }
 pub fn used_bytes(&self)->u64{self.used}
 pub fn reset(&mut self){
  for e in &mut self.entries{
   e.generation=e.generation.wrapping_add(1).max(1);
   e.alive=false;e.bytes=0;e.last_fence=0;
  }
  self.used=0;
 }
 pub fn live_count(&self)->usize{self.entries.iter().filter(|e|e.alive).count()}
}

pub const OP_NOP:u16=0;
pub const OP_CLEAR:u16=1;
pub const OP_DRAW:u16=2;
pub const OP_PRESENT:u16=3;
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct ValidationSummary{pub commands:u32,pub last_sequence:u64}
fn u16_at(b:&[u8],o:usize)->Option<u16>{Some(u16::from_le_bytes([*b.get(o)?,*b.get(o+1)?]))}
fn u32_at(b:&[u8],o:usize)->Option<u32>{Some(u32::from_le_bytes([*b.get(o)?,*b.get(o+1)?,*b.get(o+2)?,*b.get(o+3)?]))}
fn u64_at(b:&[u8],o:usize)->Option<u64>{Some(u64::from_le_bytes([*b.get(o)?,*b.get(o+1)?,*b.get(o+2)?,*b.get(o+3)?,*b.get(o+4)?,*b.get(o+5)?,*b.get(o+6)?,*b.get(o+7)?]))}

/// Validate a complete little-endian command batch before backend execution.
/// Commands are 8-byte aligned, have monotonically increasing sequence IDs,
/// and refer only to live generation-checked resources.
pub fn validate_batch(bytes:&[u8],resources:&ResourceTable,first_sequence:u64)->Result<ValidationSummary,VgpuError>{
 if bytes.len()>MAX_COMMAND_BYTES{return Err(VgpuError::CommandTooLarge);}
 let mut offset=0usize;let mut count=0u32;let mut expected=first_sequence;
 while offset<bytes.len(){
  if count as usize>=MAX_COMMANDS{return Err(VgpuError::TooManyCommands);}
  if bytes.len()-offset<COMMAND_HEADER_BYTES{return Err(VgpuError::CommandTruncated);}
  let opcode=u16_at(bytes,offset).ok_or(VgpuError::CommandTruncated)?;
  let flags=u16_at(bytes,offset+2).ok_or(VgpuError::CommandTruncated)?;
  let size=u32_at(bytes,offset+4).ok_or(VgpuError::CommandTruncated)? as usize;
  let sequence=u64_at(bytes,offset+8).ok_or(VgpuError::CommandTruncated)?;
  if flags!=0{return Err(VgpuError::UnsupportedFlags);}
  if sequence!=expected{return Err(VgpuError::InvalidSequence);}
  if size<COMMAND_HEADER_BYTES||size%8!=0{return Err(VgpuError::InvalidCommandSize);}
  let end=offset.checked_add(size).ok_or(VgpuError::InvalidCommandSize)?;
  if end>bytes.len(){return Err(VgpuError::CommandTruncated);}
  let payload=size-COMMAND_HEADER_BYTES;
  match opcode{
   OP_NOP=>if payload!=0{return Err(VgpuError::InvalidCommandSize);},
   OP_CLEAR=>{
    if payload!=16{return Err(VgpuError::InvalidCommandSize);}
    let h=ResourceHandle(u64_at(bytes,offset+16).ok_or(VgpuError::CommandTruncated)?);
    let _color=u32_at(bytes,offset+24).ok_or(VgpuError::CommandTruncated)?;
    let reserved=u32_at(bytes,offset+28).ok_or(VgpuError::CommandTruncated)?;
    if reserved!=0{return Err(VgpuError::UnsupportedFlags);}
    resources.validate(h,ResourceKind::RenderTarget)?;
   },
   OP_DRAW=>{
    if payload!=24{return Err(VgpuError::InvalidCommandSize);}
    let pipeline=ResourceHandle(u64_at(bytes,offset+16).ok_or(VgpuError::CommandTruncated)?);
    let buffer=ResourceHandle(u64_at(bytes,offset+24).ok_or(VgpuError::CommandTruncated)?);
    let vertices=u32_at(bytes,offset+32).ok_or(VgpuError::CommandTruncated)?;
    if vertices==0{return Err(VgpuError::InvalidDrawCount);}
    resources.validate(pipeline,ResourceKind::Pipeline)?;
    resources.validate(buffer,ResourceKind::Buffer)?;
   },
   OP_PRESENT=>{
    if payload!=8{return Err(VgpuError::InvalidCommandSize);}
    let h=ResourceHandle(u64_at(bytes,offset+16).ok_or(VgpuError::CommandTruncated)?);
    resources.validate(h,ResourceKind::RenderTarget)?;
   },
   _=>return Err(VgpuError::UnknownOpcode),
  }
  offset=end;count+=1;expected=expected.checked_add(1).ok_or(VgpuError::InvalidSequence)?;
 }
 Ok(ValidationSummary{commands:count,last_sequence:expected.saturating_sub(1)})
}

#[cfg(test)]
mod tests{
 use super::*;
 fn command(op:u16,sequence:u64,payload:&[u8])->allocless::Bytes{
  let size=COMMAND_HEADER_BYTES+payload.len();let mut b=allocless::Bytes::new();
  b.extend(&op.to_le_bytes());b.extend(&0u16.to_le_bytes());b.extend(&(size as u32).to_le_bytes());b.extend(&sequence.to_le_bytes());b.extend(payload);b
 }
 mod allocless{
  pub struct Bytes{data:[u8;128],len:usize}
  impl Bytes{pub fn new()->Self{Self{data:[0;128],len:0}}pub fn extend(&mut self,b:&[u8]){let end=self.len+b.len();self.data[self.len..end].copy_from_slice(b);self.len=end;}pub fn as_slice(&self)->&[u8]{&self.data[..self.len]}}
 }
 #[test]fn abi_rejects_major_mismatch(){let mut h=AbiHeader::current(16);h.major=2;assert_eq!(h.validate(16),Err(VgpuError::AbiMismatch));}
 #[test]fn resource_handles_are_generation_checked(){let mut t=ResourceTable::new(1024);let h=t.create(ResourceKind::Buffer,64).unwrap();t.destroy(h,0).unwrap();assert_eq!(t.validate(h,ResourceKind::Buffer),Err(VgpuError::StaleHandle));}
 #[test]fn resource_lifetime_waits_for_fence(){let mut t=ResourceTable::new(1024);let h=t.create(ResourceKind::Texture,128).unwrap();t.mark_used(h,7).unwrap();assert_eq!(t.destroy(h,6),Err(VgpuError::ResourceBusy));t.destroy(h,7).unwrap();assert_eq!(t.used_bytes(),0);}
 #[test]fn rejects_budget_overflow(){let mut t=ResourceTable::new(10);assert_eq!(t.create(ResourceKind::Buffer,11),Err(VgpuError::ResourceBudgetExceeded));}
 #[test]fn validates_nop_batch(){let b=command(OP_NOP,1,&[]);assert_eq!(validate_batch(b.as_slice(),&ResourceTable::new(0),1).unwrap(),ValidationSummary{commands:1,last_sequence:1});}
 #[test]fn rejects_bad_sequence(){let b=command(OP_NOP,2,&[]);assert_eq!(validate_batch(b.as_slice(),&ResourceTable::new(0),1),Err(VgpuError::InvalidSequence));}
 #[test]fn rejects_unknown_opcode(){let b=command(99,1,&[]);assert_eq!(validate_batch(b.as_slice(),&ResourceTable::new(0),1),Err(VgpuError::UnknownOpcode));}
}

/// Safe, allocation-free encoder for the initial VGPU command set.
/// Sequence numbers are assigned here; callers never need to write wire headers.
pub struct CommandEncoder {
 bytes: [u8; MAX_BATCH_BYTES],
 len: usize,
 next_sequence: u64,
}
impl CommandEncoder {
 pub const fn new(first_sequence:u64)->Self {
  Self { bytes:[0;MAX_BATCH_BYTES],len:0,next_sequence:first_sequence }
 }
 fn push(&mut self,opcode:u16,payload:&[u8])->Result<(),VgpuError> {
  let raw=COMMAND_HEADER_BYTES.checked_add(payload.len()).ok_or(VgpuError::CommandTooLarge)?;
  let size=raw.checked_add(7).ok_or(VgpuError::CommandTooLarge)? & !7;
  let end=self.len.checked_add(size).ok_or(VgpuError::CommandTooLarge)?;
  if end>MAX_BATCH_BYTES{return Err(VgpuError::CommandTooLarge);}
  let next=self.next_sequence.checked_add(1).ok_or(VgpuError::InvalidSequence)?;
  let start=self.len;
  self.bytes[start..start+2].copy_from_slice(&opcode.to_le_bytes());
  self.bytes[start+2..start+4].copy_from_slice(&0u16.to_le_bytes());
  self.bytes[start+4..start+8].copy_from_slice(&(size as u32).to_le_bytes());
  self.bytes[start+8..start+16].copy_from_slice(&self.next_sequence.to_le_bytes());
  self.bytes[start+COMMAND_HEADER_BYTES..start+COMMAND_HEADER_BYTES+payload.len()].copy_from_slice(payload);
  self.bytes[start+COMMAND_HEADER_BYTES+payload.len()..end].fill(0);
  self.len=end;self.next_sequence=next;Ok(())
 }
 pub fn nop(&mut self)->Result<(),VgpuError>{self.push(OP_NOP,&[])}
 pub fn clear(&mut self,target:ResourceHandle,argb:u32)->Result<(),VgpuError>{
  let mut payload=[0u8;16];
  payload[..8].copy_from_slice(&target.0.to_le_bytes());
  payload[8..12].copy_from_slice(&argb.to_le_bytes());
  self.push(OP_CLEAR,&payload)
 }
 pub fn draw(&mut self,pipeline:ResourceHandle,vertices:ResourceHandle,count:u32)->Result<(),VgpuError>{
  if count==0{return Err(VgpuError::InvalidDrawCount);}
  let mut payload=[0u8;24];
  payload[..8].copy_from_slice(&pipeline.0.to_le_bytes());
  payload[8..16].copy_from_slice(&vertices.0.to_le_bytes());
  payload[16..20].copy_from_slice(&count.to_le_bytes());
  self.push(OP_DRAW,&payload)
 }
 pub fn present(&mut self,target:ResourceHandle)->Result<(),VgpuError>{
  self.push(OP_PRESENT,&target.0.to_le_bytes())
 }
 pub fn as_bytes(&self)->&[u8]{&self.bytes[..self.len]}
 pub fn len(&self)->usize{self.len}
 pub fn is_empty(&self)->bool{self.len==0}
 pub fn next_sequence(&self)->u64{self.next_sequence}
 pub fn clear_all(&mut self){self.bytes.fill(0);self.len=0;}
}

pub const MAX_QUEUED_BATCHES:usize=8;
pub const MAX_BATCH_BYTES:usize=4096;
#[derive(Clone,Copy)]
struct Batch{bytes:[u8;MAX_BATCH_BYTES],len:usize,fence:u64,ready:bool,submitted:bool}
impl Batch{const EMPTY:Self=Self{bytes:[0;MAX_BATCH_BYTES],len:0,fence:0,ready:false,submitted:false};}
pub struct CommandQueue{
 batches:[Batch;MAX_QUEUED_BATCHES],head:usize,tail:usize,count:usize,
 next_fence:u64,completed_fence:u64,next_sequence:u64,
}
impl CommandQueue{
 pub const fn new()->Self{Self{batches:[Batch::EMPTY;MAX_QUEUED_BATCHES],head:0,tail:0,count:0,next_fence:1,completed_fence:0,next_sequence:1}}
 pub fn submit(&mut self,bytes:&[u8],resources:&mut ResourceTable)->Result<u64,VgpuError>{
  if self.count==MAX_QUEUED_BATCHES{return Err(VgpuError::QueueFull);}
  if bytes.len()>MAX_BATCH_BYTES{return Err(VgpuError::CommandTooLarge);}
  let summary=validate_batch(bytes,resources,self.next_sequence)?;
  let fence=self.next_fence;
  let next_fence=self.next_fence.checked_add(1).ok_or(VgpuError::InvalidFence)?;
  let next_sequence=self.next_sequence.checked_add(summary.commands as u64).ok_or(VgpuError::InvalidSequence)?;
  mark_batch_resources(bytes,fence,resources)?;
  let batch=&mut self.batches[self.tail];batch.bytes[..bytes.len()].copy_from_slice(bytes);
  batch.len=bytes.len();batch.fence=fence;batch.ready=true;batch.submitted=false;
  self.tail=(self.tail+1)%MAX_QUEUED_BATCHES;self.count+=1;
  self.next_fence=next_fence;self.next_sequence=next_sequence;
  Ok(fence)
 }
 /// Backend obtains the oldest validated batch and submits it to its device.
 pub fn next_submission(&self)->Option<(u64,&[u8])>{
  if self.count==0{return None;}let b=&self.batches[self.head];
  if !b.ready{return None;}Some((b.fence,&b.bytes[..b.len]))
 }
 /// Retire only the oldest in-order batch after backend completion is confirmed.
 pub fn complete(&mut self,fence:u64)->Result<(),VgpuError>{
  if self.count==0{return Err(VgpuError::InvalidFence);}
  let b=&mut self.batches[self.head];
  if !b.ready||b.fence!=fence{return Err(VgpuError::InvalidFence);}
  b.ready=false;b.submitted=false;b.len=0;b.fence=0;self.head=(self.head+1)%MAX_QUEUED_BATCHES;
  self.count-=1;self.completed_fence=fence;Ok(())
 }

 /// Submit the oldest batch to a backend exactly once.
 pub fn dispatch_next(&mut self,backend:&mut impl Backend)->Result<bool,VgpuError>{
  if self.count==0{return Ok(false);}
  let batch=&mut self.batches[self.head];
  if !batch.ready||batch.submitted{return Ok(false);}
  backend.submit(batch.fence,&batch.bytes[..batch.len])?;
  batch.submitted=true;Ok(true)
 }
 /// Retire every in-order batch covered by a backend completion watermark.
 pub fn retire_through(&mut self,completed:u64)->Result<usize,VgpuError>{
  let mut retired=0;
  while self.count>0{
   let fence=self.batches[self.head].fence;
   if fence>completed{break;}
   self.complete(fence)?;retired+=1;
  }
  Ok(retired)
 }

 pub fn completed_fence(&self)->u64{self.completed_fence}
 pub fn pending_batches(&self)->usize{self.count}
 /// Drop all queued work after device loss. Old resource handles are invalidated.
 pub fn reset(&mut self,resources:&mut ResourceTable){
  for b in &mut self.batches{*b=Batch::EMPTY;}
  self.head=0;self.tail=0;self.count=0;
  self.completed_fence=self.next_fence.saturating_sub(1);
  self.next_sequence=1;
  resources.reset();
 }
}
fn mark_batch_resources(bytes:&[u8],fence:u64,resources:&mut ResourceTable)->Result<(),VgpuError>{
 let mut offset=0usize;
 while offset<bytes.len(){
  let opcode=u16_at(bytes,offset).ok_or(VgpuError::CommandTruncated)?;
  let size=u32_at(bytes,offset+4).ok_or(VgpuError::CommandTruncated)? as usize;
  match opcode{
   OP_CLEAR|OP_PRESENT=>{let h=ResourceHandle(u64_at(bytes,offset+16).ok_or(VgpuError::CommandTruncated)?);resources.mark_used(h,fence)?;},
   OP_DRAW=>{
    let p=ResourceHandle(u64_at(bytes,offset+16).ok_or(VgpuError::CommandTruncated)?);
    let b=ResourceHandle(u64_at(bytes,offset+24).ok_or(VgpuError::CommandTruncated)?);
    resources.mark_used(p,fence)?;resources.mark_used(b,fence)?;
   },
   _=>{},
  }
  offset=offset.checked_add(size).ok_or(VgpuError::InvalidCommandSize)?;
 }
 Ok(())
}

#[cfg(test)]
#[cfg(test)]
mod encoder_tests {
 use super::*;
 #[test] fn encoder_builds_valid_clear_and_present_batch() {
  let mut resources=ResourceTable::new(1024);
  let target=resources.create(ResourceKind::RenderTarget,256).unwrap();
  let mut encoder=CommandEncoder::new(1);
  encoder.clear(target,0xff102030).unwrap();
  encoder.present(target).unwrap();
  let summary=validate_batch(encoder.as_bytes(),&resources,1).unwrap();
  assert_eq!(summary.commands,2);
  assert_eq!(summary.last_sequence,2);
  assert_eq!(encoder.next_sequence(),3);
 }
 #[test] fn encoder_rejects_zero_vertex_draws_without_consuming_sequence() {
  let mut encoder=CommandEncoder::new(9);
  assert_eq!(encoder.draw(ResourceHandle(1),ResourceHandle(2),0),Err(VgpuError::InvalidDrawCount));
  assert_eq!(encoder.next_sequence(),9);
 }
 #[test] fn encoder_respects_fixed_batch_capacity() {
  let mut encoder=CommandEncoder::new(1);
  for _ in 0..MAX_BATCH_BYTES/COMMAND_HEADER_BYTES { encoder.nop().unwrap(); }
  assert_eq!(encoder.nop(),Err(VgpuError::CommandTooLarge));
 }
}

mod queue_tests{
 use super::*;
 #[test]fn queue_fence_protects_resources_until_completion(){
  let mut resources=ResourceTable::new(4096);
  let pipeline=resources.create(ResourceKind::Pipeline,256).unwrap();
  let buffer=resources.create(ResourceKind::Buffer,512).unwrap();
  let mut bytes=[0u8;40];
  bytes[0..2].copy_from_slice(&OP_DRAW.to_le_bytes());
  bytes[4..8].copy_from_slice(&40u32.to_le_bytes());
  bytes[8..16].copy_from_slice(&1u64.to_le_bytes());
  bytes[16..24].copy_from_slice(&pipeline.0.to_le_bytes());
  bytes[24..32].copy_from_slice(&buffer.0.to_le_bytes());
  bytes[32..36].copy_from_slice(&3u32.to_le_bytes());
  let mut queue=CommandQueue::new();
  let fence=queue.submit(&bytes,&mut resources).unwrap();
  assert_eq!(fence,1);assert_eq!(queue.pending_batches(),1);
  assert_eq!(resources.destroy(pipeline,0),Err(VgpuError::ResourceBusy));
  let (submitted_fence,submitted_bytes)=queue.next_submission().unwrap();
  assert_eq!(submitted_fence,fence);assert_eq!(submitted_bytes,&bytes[..]);
  queue.complete(fence).unwrap();assert_eq!(queue.completed_fence(),fence);
  resources.destroy(pipeline,queue.completed_fence()).unwrap();
  resources.destroy(buffer,queue.completed_fence()).unwrap();
  assert_eq!(resources.used_bytes(),0);
 }
 #[test]fn reset_invalidates_resource_handles_and_drops_batches(){
  let mut resources=ResourceTable::new(1024);
  let handle=resources.create(ResourceKind::Buffer,64).unwrap();
  let mut queue=CommandQueue::new();
  queue.reset(&mut resources);
  assert_eq!(resources.validate(handle,ResourceKind::Buffer),Err(VgpuError::StaleHandle));
  assert_eq!(queue.pending_batches(),0);
 }
}

/// Bounds-checked CPU 2D surface used by the software fallback and UI layer.
/// This is not a 3D shader implementation and never reports GPU acceleration.
pub struct SoftwareSurface<'a>{pixels:&'a mut [u32],width:u32,height:u32,stride:u32}
impl<'a> SoftwareSurface<'a>{
 pub fn new(pixels:&'a mut [u32],width:u32,height:u32,stride:u32)->Result<Self,VgpuError>{
  if width==0||height==0||stride<width{return Err(VgpuError::InvalidSurface);}
  let required=(stride as usize).checked_mul(height as usize-1)
   .and_then(|v|v.checked_add(width as usize)).ok_or(VgpuError::InvalidSurface)?;
  if required>pixels.len(){return Err(VgpuError::InvalidSurface);}
  Ok(Self{pixels,width,height,stride})
 }
 pub fn dimensions(&self)->(u32,u32){(self.width,self.height)}
 pub fn clear(&mut self,argb:u32){
  for y in 0..self.height as usize{
   let start=y*self.stride as usize;
   self.pixels[start..start+self.width as usize].fill(argb);
  }
 }
 pub fn fill_rect(&mut self,x:i32,y:i32,width:u32,height:u32,argb:u32){
  if width==0||height==0{return;}
  let x0=(x as i64).max(0).min(self.width as i64) as usize;
  let y0=(y as i64).max(0).min(self.height as i64) as usize;
  let x1=(x as i64+width as i64).max(0).min(self.width as i64) as usize;
  let y1=(y as i64+height as i64).max(0).min(self.height as i64) as usize;
  if x0>=x1||y0>=y1{return;}
  for row in y0..y1{
   let start=row*self.stride as usize+x0;
   self.pixels[start..start+(x1-x0)].fill(argb);
  }
 }
}

#[cfg(test)]
mod software_tests{
 use super::*;
 #[test]fn surface_rejects_invalid_stride_and_size(){
  let mut p=[0u32;16];assert_eq!(SoftwareSurface::new(&mut p,4,4,3).err(),Some(VgpuError::InvalidSurface));
  let mut p=[0u32;8];assert_eq!(SoftwareSurface::new(&mut p,4,4,4).err(),Some(VgpuError::InvalidSurface));
 }
 #[test]fn clear_and_clipped_rect_respect_stride(){
  let mut p=[0u32;12];let mut s=SoftwareSurface::new(&mut p,3,3,4).unwrap();
  s.clear(0xff000000);s.fill_rect(-1,1,3,2,0xffff0000);
  assert_eq!(&p[0..3],&[0xff000000;3]);
  assert_eq!(&p[4..7],&[0xffff0000,0xffff0000,0xff000000]);
  assert_eq!(&p[8..11],&[0xffff0000,0xffff0000,0xff000000]);
  assert_eq!(p[3],0);
 }
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum BackendKind{Framebuffer,Software,VirtioGpu,VmwareSvga,VirtualBoxVmsvga,QemuStandardVga}
/// Adapter backends translate validated VGPU batches to a real device or
/// software renderer. Implementations must be bounded and must not panic.
pub trait Backend{
 fn kind(&self)->BackendKind;
 fn initialize(&mut self)->Result<Capabilities,VgpuError>;
 fn submit(&mut self,fence:u64,commands:&[u8])->Result<(),VgpuError>;
 /// Return the highest contiguous fence known complete, or None if no progress.
 fn poll_completed(&mut self)->Result<Option<u64>,VgpuError>;
 fn reset(&mut self)->Result<Capabilities,VgpuError>;
 fn shutdown(&mut self);
}

/// Owns the negotiated backend, bounded queue, resources, and reset generation.
pub struct VgpuDevice<B:Backend>{
 backend:B,caps:Option<Capabilities>,resources:ResourceTable,queue:CommandQueue,
 ready:bool,generation:u32,
}
impl<B:Backend> VgpuDevice<B>{
 pub const fn new(backend:B,resource_budget:u64)->Self{
  Self{backend,caps:None,resources:ResourceTable::new(resource_budget),queue:CommandQueue::new(),ready:false,generation:1}
 }
 pub fn initialize(&mut self)->Result<Capabilities,VgpuError>{
  let caps=self.backend.initialize()?;
  if caps.abi_major!=ABI_MAJOR{return Err(VgpuError::AbiMismatch);}
  if caps.max_resources==0||(caps.max_command_bytes as usize)<COMMAND_HEADER_BYTES{return Err(VgpuError::UnsupportedFeature);}
  self.caps=Some(caps);self.ready=true;Ok(caps)
 }
 pub fn create_resource(&mut self,kind:ResourceKind,bytes:u64)->Result<ResourceHandle,VgpuError>{
  if !self.ready{return Err(VgpuError::DeviceLost);}
  let limit=self.caps.ok_or(VgpuError::DeviceLost)?.max_resources as usize;
  if self.resources.live_count()>=limit.min(MAX_RESOURCES){return Err(VgpuError::ResourceTableFull);}
  self.resources.create(kind,bytes)
 }
 pub fn destroy_resource(&mut self,handle:ResourceHandle)->Result<(),VgpuError>{
  self.resources.destroy(handle,self.queue.completed_fence())
 }
 pub fn submit(&mut self,commands:&[u8])->Result<u64,VgpuError>{
  if !self.ready{return Err(VgpuError::DeviceLost);}
  let limit=self.caps.ok_or(VgpuError::DeviceLost)?.max_command_bytes as usize;
  if commands.len()>limit{return Err(VgpuError::CommandTooLarge);}
  self.queue.submit(commands,&mut self.resources)
 }
 pub fn pump(&mut self)->Result<usize,VgpuError>{
  if !self.ready{return Err(VgpuError::DeviceLost);}
  let _=self.queue.dispatch_next(&mut self.backend)?;
  let completed=self.backend.poll_completed()?.unwrap_or(self.queue.completed_fence());
  self.queue.retire_through(completed)
 }
 pub fn reset(&mut self)->Result<Capabilities,VgpuError>{
  self.ready=false;
  let caps=self.backend.reset()?;
  if caps.abi_major!=ABI_MAJOR{return Err(VgpuError::AbiMismatch);}
  self.queue.reset(&mut self.resources);self.generation=self.generation.wrapping_add(1).max(1);
  self.caps=Some(caps);self.ready=true;Ok(caps)
 }
 pub fn capabilities(&self)->Option<Capabilities>{self.caps}
 pub fn generation(&self)->u32{self.generation}
 pub fn backend_kind(&self)->BackendKind{self.backend.kind()}
 pub fn shutdown(&mut self){self.ready=false;self.backend.shutdown();self.caps=None;}
}

#[cfg(test)]
mod device_tests{
 use super::*;
 struct MockBackend{completed:u64}
 impl Backend for MockBackend{
  fn kind(&self)->BackendKind{BackendKind::Software}
  fn initialize(&mut self)->Result<Capabilities,VgpuError>{Ok(caps())}
  fn submit(&mut self,fence:u64,_commands:&[u8])->Result<(),VgpuError>{self.completed=fence;Ok(())}
  fn poll_completed(&mut self)->Result<Option<u64>,VgpuError>{Ok(if self.completed==0{None}else{Some(self.completed)})}
  fn reset(&mut self)->Result<Capabilities,VgpuError>{self.completed=0;Ok(caps())}
  fn shutdown(&mut self){}
 }
 fn caps()->Capabilities{Capabilities{abi_major:ABI_MAJOR,abi_minor:ABI_MINOR,acceleration:AccelerationClass::Software,max_width:1024,max_height:768,max_resources:MAX_RESOURCES as u32,max_command_bytes:MAX_BATCH_BYTES as u32,feature_bits:FEATURE_PRESENT|FEATURE_TIMELINE_FENCE}}
 #[test]fn device_submits_and_retires_fenced_resources(){
  let mut d=VgpuDevice::new(MockBackend{completed:0},4096);d.initialize().unwrap();
  let p=d.create_resource(ResourceKind::Pipeline,64).unwrap();
  let b=d.create_resource(ResourceKind::Buffer,128).unwrap();
  let mut bytes=[0u8;40];bytes[0..2].copy_from_slice(&OP_DRAW.to_le_bytes());
  bytes[4..8].copy_from_slice(&40u32.to_le_bytes());bytes[8..16].copy_from_slice(&1u64.to_le_bytes());
  bytes[16..24].copy_from_slice(&p.0.to_le_bytes());bytes[24..32].copy_from_slice(&b.0.to_le_bytes());bytes[32..36].copy_from_slice(&3u32.to_le_bytes());
  let fence=d.submit(&bytes).unwrap();assert_eq!(fence,1);assert_eq!(d.destroy_resource(p),Err(VgpuError::ResourceBusy));
  assert_eq!(d.pump().unwrap(),1);d.destroy_resource(p).unwrap();d.destroy_resource(b).unwrap();
 }
 #[test]fn reset_advances_generation_and_invalidates_resources(){
  let mut d=VgpuDevice::new(MockBackend{completed:0},1024);d.initialize().unwrap();
  let h=d.create_resource(ResourceKind::Buffer,32).unwrap();let old=d.generation();
  d.reset().unwrap();assert!(d.generation()>old);assert_eq!(d.destroy_resource(h),Err(VgpuError::StaleHandle));
 }
}

/// CPU framebuffer backend. It implements bounded clear/present commands only;
/// draw calls and shader execution remain explicitly unsupported.
pub struct SoftwareFramebufferBackend<'a>{pixels:&'a mut [u32],width:u32,height:u32,stride:u32,completed:u64,initialized:bool}
impl<'a> SoftwareFramebufferBackend<'a>{
 pub fn new(pixels:&'a mut [u32],width:u32,height:u32,stride:u32)->Result<Self,VgpuError>{
  let surface=SoftwareSurface::new(pixels,width,height,stride)?;
  drop(surface);
  Ok(Self{pixels,width,height,stride,completed:0,initialized:false})
 }
 fn caps()->Capabilities{Capabilities{abi_major:ABI_MAJOR,abi_minor:ABI_MINOR,acceleration:AccelerationClass::Software,max_width:16384,max_height:16384,max_resources:MAX_RESOURCES as u32,max_command_bytes:MAX_BATCH_BYTES as u32,feature_bits:FEATURE_PRESENT|FEATURE_TIMELINE_FENCE}}
}
impl Backend for SoftwareFramebufferBackend<'_>{
 fn kind(&self)->BackendKind{BackendKind::Software}
 fn initialize(&mut self)->Result<Capabilities,VgpuError>{self.initialized=true;Ok(Self::caps())}
 fn submit(&mut self,fence:u64,commands:&[u8])->Result<(),VgpuError>{
  if !self.initialized{return Err(VgpuError::DeviceLost);}
  let mut offset=0usize;
  while offset<commands.len(){
   let opcode=u16_at(commands,offset).ok_or(VgpuError::CommandTruncated)?;
   let size=u32_at(commands,offset+4).ok_or(VgpuError::CommandTruncated)? as usize;
   let end=offset.checked_add(size).ok_or(VgpuError::InvalidCommandSize)?;
   if end>commands.len()||size<COMMAND_HEADER_BYTES{return Err(VgpuError::CommandTruncated);}
   match opcode{
    OP_NOP|OP_PRESENT=>{},
    OP_CLEAR=>{
     let color=u32_at(commands,offset+24).ok_or(VgpuError::CommandTruncated)?;
     let mut surface=SoftwareSurface::new(&mut *self.pixels,self.width,self.height,self.stride)?;
     surface.clear(color);
    },
    OP_DRAW=>return Err(VgpuError::UnsupportedFeature),
    _=>return Err(VgpuError::UnknownOpcode),
   }
   offset=end;
  }
  self.completed=fence;Ok(())
 }
 fn poll_completed(&mut self)->Result<Option<u64>,VgpuError>{Ok(if self.completed==0{None}else{Some(self.completed)})}
 fn reset(&mut self)->Result<Capabilities,VgpuError>{self.completed=0;self.initialized=true;Ok(Self::caps())}
 fn shutdown(&mut self){self.initialized=false;}
}

#[cfg(test)]
mod software_backend_tests{
 use super::*;
 #[test]fn command_queue_renders_clear_into_software_framebuffer(){
  let mut pixels=[0u32;64];
  {
   let backend=SoftwareFramebufferBackend::new(&mut pixels,8,8,8).unwrap();
   let mut device=VgpuDevice::new(backend,1024);device.initialize().unwrap();
   let target=device.create_resource(ResourceKind::RenderTarget,256).unwrap();
   let mut command=[0u8;32];command[0..2].copy_from_slice(&OP_CLEAR.to_le_bytes());
   command[4..8].copy_from_slice(&32u32.to_le_bytes());command[8..16].copy_from_slice(&1u64.to_le_bytes());
   command[16..24].copy_from_slice(&target.0.to_le_bytes());command[24..28].copy_from_slice(&0xff123456u32.to_le_bytes());
   device.submit(&command).unwrap();assert_eq!(device.pump().unwrap(),1);
   device.destroy_resource(target).unwrap();
  }
  assert!(pixels.iter().all(|&pixel|pixel==0xff123456));
 }
}
