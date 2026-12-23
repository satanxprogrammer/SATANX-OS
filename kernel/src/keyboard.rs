//! Poll-driven PS/2 set-1 keyboard driver with modifier-aware key events.
use core::sync::atomic::{AtomicBool,Ordering};

static SHIFT:AtomicBool=AtomicBool::new(false);
static CAPS:AtomicBool=AtomicBool::new(false);
static CTRL:AtomicBool=AtomicBool::new(false);
static ALT:AtomicBool=AtomicBool::new(false);
static SUPER:AtomicBool=AtomicBool::new(false);
static EXTENDED:AtomicBool=AtomicBool::new(false);

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct KeyEvent {
    pub code:u8,
    pub extended:bool,
    pub ascii:Option<u8>,
    pub ctrl:bool,
    pub alt:bool,
    pub super_key:bool,
    pub shift:bool,
}

fn translate(code:u8,shift:bool,caps:bool)->Option<u8>{
 let (plain,upper)=match code{
  0x02=>(b'1',b'!'),0x03=>(b'2',b'@'),0x04=>(b'3',b'#'),0x05=>(b'4',b'$'),
  0x06=>(b'5',b'%'),0x07=>(b'6',b'^'),0x08=>(b'7',b'&'),0x09=>(b'8',b'*'),
  0x0a=>(b'9',b'('),0x0b=>(b'0',b')'),0x0c=>(b'-',b'_'),0x0d=>(b'=',b'+'),
  0x0e=>(8,8),0x0f=>(9,9),
  0x10=>(b'q',b'Q'),0x11=>(b'w',b'W'),0x12=>(b'e',b'E'),0x13=>(b'r',b'R'),
  0x14=>(b't',b'T'),0x15=>(b'y',b'Y'),0x16=>(b'u',b'U'),0x17=>(b'i',b'I'),
  0x18=>(b'o',b'O'),0x19=>(b'p',b'P'),0x1a=>(b'[',b'{'),0x1b=>(b']',b'}'),
  0x1c=>(10,10),0x1e=>(b'a',b'A'),0x1f=>(b's',b'S'),0x20=>(b'd',b'D'),
  0x21=>(b'f',b'F'),0x22=>(b'g',b'G'),0x23=>(b'h',b'H'),0x24=>(b'j',b'J'),
  0x25=>(b'k',b'K'),0x26=>(b'l',b'L'),0x27=>(b';',b':'),0x28=>(39,34),
  0x29=>(b'`',b'~'),0x2b=>(92,124),0x2c=>(b'z',b'Z'),0x2d=>(b'x',b'X'),
  0x2e=>(b'c',b'C'),0x2f=>(b'v',b'V'),0x30=>(b'b',b'B'),0x31=>(b'n',b'N'),
  0x32=>(b'm',b'M'),0x33=>(b',',b'<'),0x34=>(b'.',b'>'),0x35=>(b'/',b'?'),
  0x39=>(b' ',b' '),_=>return None,
 };
 let alpha=plain.is_ascii_lowercase();
 Some(if alpha{if shift^caps{upper}else{plain}}else if shift{upper}else{plain})
}

/// Read one keyboard event without consuming auxiliary PS/2 mouse bytes.
pub fn poll_event()->Option<KeyEvent>{
 let status=unsafe{super::inb(0x64)};
 if status&1==0 || status&0x20!=0{return None;}
 let raw=unsafe{super::inb(0x60)};
 if raw==0xe0 {EXTENDED.store(true,Ordering::Relaxed);return None;}
 let extended=EXTENDED.swap(false,Ordering::Relaxed);
 let pressed=raw&0x80==0;
 let code=raw&0x7f;
 match (extended,code) {
  (_,0x2a|0x36)=>{SHIFT.store(pressed,Ordering::Relaxed);return None;},
  (_,0x1d)=>{CTRL.store(pressed,Ordering::Relaxed);return None;},
  (_,0x38)=>{ALT.store(pressed,Ordering::Relaxed);return None;},
  (true,0x5b|0x5c)=>{SUPER.store(pressed,Ordering::Relaxed);return None;},
  (false,0x3a) if pressed=>{CAPS.fetch_xor(true,Ordering::Relaxed);return None;},
  _=>{},
 }
 if !pressed{return None;}
 Some(KeyEvent{
  code,extended,
  ascii:if extended{None}else{translate(code,SHIFT.load(Ordering::Relaxed),CAPS.load(Ordering::Relaxed))},
  ctrl:CTRL.load(Ordering::Relaxed),
  alt:ALT.load(Ordering::Relaxed),
  super_key:SUPER.load(Ordering::Relaxed),
  shift:SHIFT.load(Ordering::Relaxed),
 })
}

pub fn poll_char()->Option<u8>{
 let event=poll_event()?;
 if event.ctrl||event.alt||event.super_key{return None;}
 event.ascii
}

#[cfg(test)]mod tests{
 use super::*;
 #[test]fn translates_basic_keys(){assert_eq!(translate(0x1e,false,false),Some(b'a'));assert_eq!(translate(0x1e,true,false),Some(b'A'));assert_eq!(translate(0x02,true,false),Some(b'!'));}
 #[test]fn caps_and_shift_combine_for_letters(){assert_eq!(translate(0x1e,false,true),Some(b'A'));assert_eq!(translate(0x1e,true,true),Some(b'a'));}
 #[test]fn ignores_unmapped_keys(){assert_eq!(translate(0x01,false,false),None);}
}
