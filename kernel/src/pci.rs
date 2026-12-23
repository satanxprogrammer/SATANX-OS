//! Legacy PCI configuration-mechanism-1 enumeration (x86).
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct PciDevice{
 pub bus:u8,pub slot:u8,pub function:u8,pub vendor_id:u16,pub device_id:u16,
 pub class_code:u8,pub subclass:u8,pub programming_interface:u8,pub header_type:u8,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum GraphicsAdapter{VirtioGpu,VmwareSvga,VirtualBoxVmsvga,QemuStandardVga,Qxl,OtherDisplay}
impl PciDevice{
 pub fn is_display_controller(&self)->bool{self.class_code==0x03}
 pub fn graphics_adapter(&self)->Option<GraphicsAdapter>{
  if !self.is_display_controller(){return None;}
  Some(match(self.vendor_id,self.device_id){
   (0x1af4,0x1050)|(0x1af4,0x1010)=>GraphicsAdapter::VirtioGpu,
   (0x15ad,0x0405)=>GraphicsAdapter::VmwareSvga,
   (0x80ee,0xbeef)=>GraphicsAdapter::VirtualBoxVmsvga,
   (0x1234,0x1111)=>GraphicsAdapter::QemuStandardVga,
   (0x1b36,0x0100)=>GraphicsAdapter::Qxl,
   _=>GraphicsAdapter::OtherDisplay,
  })
 }
}
#[inline]
fn config_address(bus:u8,slot:u8,function:u8,offset:u8)->u32{
 0x8000_0000|((bus as u32)<<16)|((slot as u32)<<11)|((function as u32)<<8)|((offset as u32)&0xfc)
}
/// Read one aligned PCI configuration dword.
///
/// # Safety
/// Requires exclusive ownership of PCI config mechanism-1 ports 0xCF8/0xCFC.
pub unsafe fn read_config_u32(bus:u8,slot:u8,function:u8,offset:u8)->u32{
 unsafe{
  super::outl(0xcf8,config_address(bus,slot,function,offset));
  super::inl(0xcfc)
 }

}
/// Write an aligned PCI configuration dword.
///
/// # Safety
/// Requires exclusive ownership of PCI config mechanism-1 ports 0xCF8/0xCFC.
pub unsafe fn write_config_u32(bus:u8,slot:u8,function:u8,offset:u8,value:u32){
 unsafe{
  super::outl(0xcf8,config_address(bus,slot,function,offset));
  super::outl(0xcfc,value);
 }
}
/// Enumerate all functions visible through legacy PCI configuration space.
pub fn enumerate(mut visitor:impl FnMut(PciDevice)){
 for bus in 0u16..=255{
  for slot in 0u8..32{
   let id=unsafe{read_config_u32(bus as u8,slot,0,0)};
   let vendor=id as u16;if vendor==0xffff{continue;}
   let header=unsafe{read_config_u32(bus as u8,slot,0,0x0c)};
   let header_type=((header>>16)&0xff) as u8;
   let functions=if header_type&0x80!=0{8}else{1};
   for function in 0..functions{
    let id=if function==0{id}else{unsafe{read_config_u32(bus as u8,slot,function,0)}};
    let vendor_id=id as u16;if vendor_id==0xffff{continue;}
    let class=unsafe{read_config_u32(bus as u8,slot,function,0x08)};
    let hdr=unsafe{read_config_u32(bus as u8,slot,function,0x0c)};
    visitor(PciDevice{
     bus:bus as u8,slot,function,vendor_id,device_id:(id>>16) as u16,
     class_code:(class>>24) as u8,subclass:(class>>16) as u8,
     programming_interface:(class>>8) as u8,header_type:((hdr>>16)&0xff) as u8,
    });
   }
  }
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn display_class_detection(){let d=PciDevice{bus:0,slot:2,function:0,vendor_id:0x1234,device_id:0x5678,class_code:3,subclass:0,programming_interface:0,header_type:0};assert!(d.is_display_controller());}
 #[test]fn identifies_known_virtual_graphics_adapters(){
  let mut d=PciDevice{bus:0,slot:2,function:0,vendor_id:0x1af4,device_id:0x1050,class_code:3,subclass:0,programming_interface:0,header_type:0};
  assert_eq!(d.graphics_adapter(),Some(GraphicsAdapter::VirtioGpu));
  d.vendor_id=0x15ad;d.device_id=0x0405;assert_eq!(d.graphics_adapter(),Some(GraphicsAdapter::VmwareSvga));
  d.vendor_id=0x80ee;d.device_id=0xbeef;assert_eq!(d.graphics_adapter(),Some(GraphicsAdapter::VirtualBoxVmsvga));
 }
 #[test]fn config_address_fields_are_positioned(){assert_eq!(config_address(1,2,3,0x10),0x8001_1310);}
}
