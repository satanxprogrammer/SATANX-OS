#![no_std]
#![no_main]

use core::arch::asm;
use core::alloc::{GlobalAlloc, Layout};
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_volatile, write_volatile};

mod ramfs;
mod persistent_fs;
mod memory;
mod heap;
mod interrupts;
mod timer;
mod sync;
mod paging;
mod scheduler;
mod vgpu;
mod pci;
mod storage;
mod keyboard;
mod mouse;
mod desktop;
mod compositor;


impl persistent_fs::FsDevice for storage::AhciDisk {
    fn block_count(&self) -> u64 { storage::BlockDevice::block_count(self) }
    fn read_block(&mut self, lba: u64, out: &mut [u8; 512]) -> Result<(), &'static str> {
        storage::BlockDevice::read_block(self, lba, out)
    }
    fn write_block(&mut self, lba: u64, data: &[u8; 512]) -> Result<(), &'static str> {
        storage::BlockDevice::write_block(self, lba, data)
    }
    fn flush(&mut self) -> Result<(), &'static str> { storage::BlockDevice::flush(self) }
}

const COM1: u16 = 0x3F8;
const LIMINE_COMMON_MAGIC_0: u64 = 0xc7b1_dd30_df4c_8b88;
const LIMINE_COMMON_MAGIC_1: u64 = 0x0a82_e883_a194_f07b;
const LINE_CAPACITY: usize = 128;

static mut DISPLAY_ADDRESS: *mut u8 = core::ptr::null_mut();
static mut FRAMEBUFFER_ADDRESS: *mut u8 = core::ptr::null_mut();
static mut FRAMEBUFFER_BYTES: u64 = 0;
static mut DISPLAY_WIDTH: u64 = 0;
static mut DISPLAY_HEIGHT: u64 = 0;
static mut DISPLAY_PITCH: u64 = 0;
static mut DISPLAY_CURSOR_X: u64 = 32;
static mut DISPLAY_CURSOR_Y: u64 = 136;
static mut DISPLAY_CONSOLE_ACTIVE: bool = false;
static mut CURSOR_X: u64 = 0;
static mut CURSOR_Y: u64 = 0;
static mut CURSOR_VISIBLE: bool = false;
static mut CURSOR_BACKGROUND: [u32; 216] = [0; 216];

static FRAME_ALLOCATOR: sync::IrqSpinLock<memory::FrameAllocator> = sync::IrqSpinLock::new(memory::FrameAllocator::new());
static mut HHDM_OFFSET: u64 = 0;
static mut STORAGE_DISK: Option<storage::AhciDisk> = None;
static mut SETTINGS_DISK: Option<storage::AhciDisk> = None;
static mut FILESYSTEM_DISK: Option<storage::AhciDisk> = None;
static mut FILES_CURRENT_PATH: [u8; 48] = [0; 48];
static mut FILES_CURRENT_PATH_LEN: usize = 0;
static mut FILES_OPEN_FILE: [u8; 48] = [0; 48];
static mut FILES_OPEN_FILE_LEN: usize = 0;
static mut FILES_STATUS: [u8; 64] = [0; 64];
static mut FILES_STATUS_LEN: usize = 0;
static mut FILES_PAGE: usize = 0;
static mut FILES_DELETE_ARMED: bool = false;
static mut FILES_EDITING: bool = false;
static mut FILES_EDIT_BUFFER: [u8; 4096] = [0; 4096];
static mut FILES_EDIT_LEN: usize = 0;
static mut FILES_EDIT_CURSOR: usize = 0;

#[repr(C)]
struct FramebufferResponse {
    revision: u64,
    framebuffer_count: u64,
    framebuffers: *mut *mut Framebuffer,
}
#[repr(C)]
struct Framebuffer {
    address: *mut u8,
    width: u64,
    height: u64,
    pitch: u64,
    bpp: u16,
    memory_model: u8,
    red_mask_size: u8,
    red_mask_shift: u8,
    green_mask_size: u8,
    green_mask_shift: u8,
    blue_mask_size: u8,
    blue_mask_shift: u8,
    unused: [u8; 7],
    edid_size: u64,
    edid: *mut u8,
}
#[repr(C)]
struct FramebufferRequest {
    id: [u64; 4],
    revision: u64,
    response: *mut FramebufferResponse,
}
unsafe impl Sync for FramebufferRequest {}
#[repr(C)]
struct HhdmResponse {
    revision: u64,
    offset: u64,
}
#[repr(C)]
struct HhdmRequest {
    id: [u64; 4],
    revision: u64,
    response: *mut HhdmResponse,
}
unsafe impl Sync for HhdmRequest {}

#[repr(C)]
struct MemoryMapEntry {
    base: u64,
    length: u64,
    kind: u64,
}
#[repr(C)]
struct MemoryMapResponse {
    revision: u64,
    entry_count: u64,
    entries: *mut *mut MemoryMapEntry,
}
#[repr(C)]
struct MemoryMapRequest {
    id: [u64; 4],
    revision: u64,
    response: *mut MemoryMapResponse,
}
unsafe impl Sync for MemoryMapRequest {}

#[used]
#[unsafe(link_section = ".limine_requests_start")]
static LIMINE_REQUESTS_START: [u64; 4] = [
    0xf6b8_f4b3_9de7_d1ae, 0xfab9_1a69_40fc_b9cf,
    0x785c_6ed0_15d3_e316, 0x181e_920a_7852_b9d9,
];
#[used]
#[unsafe(link_section = ".limine_requests")]
static mut FRAMEBUFFER_REQUEST: FramebufferRequest = FramebufferRequest {
    id: [LIMINE_COMMON_MAGIC_0, LIMINE_COMMON_MAGIC_1, 0x9d58_27dc_d881_dd75, 0xa314_8604_f6fa_b11b],
    revision: 0,
    response: core::ptr::null_mut(),
};
#[used]
#[unsafe(link_section = ".limine_requests")]
static mut HHDM_REQUEST: HhdmRequest = HhdmRequest {
    id: [LIMINE_COMMON_MAGIC_0, LIMINE_COMMON_MAGIC_1, 0x48dc_f1cb_8ad2_b852, 0x6398_4e95_9a98_244b],
    revision: 0,
    response: core::ptr::null_mut(),
};
#[used]
#[unsafe(link_section = ".limine_requests")]
static mut MEMORY_MAP_REQUEST: MemoryMapRequest = MemoryMapRequest {
    id: [LIMINE_COMMON_MAGIC_0, LIMINE_COMMON_MAGIC_1, 0x67cf_3d9d_378a_806f, 0xe304_acdf_c50c_3c62],
    revision: 0,
    response: core::ptr::null_mut(),
};
#[used]
#[unsafe(link_section = ".limine_requests_end")]
static LIMINE_REQUESTS_END: [u64; 2] = [0xadc0_e053_1bb1_0d03, 0x9572_709f_3176_4c62];

#[inline]
pub(crate) unsafe fn outb(port: u16, value: u8) {
    unsafe { asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags)); }
}
#[inline]
pub(crate) unsafe fn outl(port:u16,value:u32){
 unsafe{asm!("out dx, eax",in("dx") port,in("eax") value,options(nomem,nostack,preserves_flags));}
}
#[inline]
pub(crate) unsafe fn inl(port:u16)->u32{
 let value:u32;
 unsafe{asm!("in eax, dx",in("dx") port,out("eax") value,options(nomem,nostack,preserves_flags));}
 value
}
#[inline]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe { asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags)); }
    value
}

fn serial_init() {
    unsafe {
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x80);
        outb(COM1, 0x01);
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x03);
        outb(COM1 + 2, 0xC7);
        outb(COM1 + 4, 0x0B);
    }
}
fn display_fill_rect(
    address: *mut u8, pitch: u64, width: u64, height: u64,
    x: u64, y: u64, rect_width: u64, rect_height: u64, color: u32,
) {
    if address.is_null() { return; }
    let x0 = x.min(width);
    let y0 = y.min(height);
    let x1 = x.saturating_add(rect_width).min(width);
    let y1 = y.saturating_add(rect_height).min(height);
    if x0 >= x1 || y0 >= y1 { return; }
    for py in y0..y1 {
        for px in x0..x1 {
            let offset = py.saturating_mul(pitch).saturating_add(px.saturating_mul(4));
            unsafe { write_volatile(address.add(offset as usize).cast::<u32>(), color); }
        }
    }
}

fn display_fill_round_rect(
    address:*mut u8,pitch:u64,width:u64,height:u64,
    x:u64,y:u64,rect_width:u64,rect_height:u64,radius:u64,color:u32,
) {
    let radius=radius.min(rect_width/2).min(rect_height/2);
    if radius==0 { display_fill_rect(address,pitch,width,height,x,y,rect_width,rect_height,color); return; }
    for row in 0..rect_height {
        let dy=if row<radius {radius-row} else if row>=rect_height-radius {row-(rect_height-radius-1)} else {0};
        let mut inset=0u64;
        if dy>0 {
            let rr=radius*radius;
            let target=rr.saturating_sub(dy*dy);
            while inset<radius && (radius-inset)*(radius-inset)>target {inset+=1;}
        }
        if rect_width>inset*2 {
            display_fill_rect(address,pitch,width,height,x+inset,y+row,rect_width-inset*2,1,color);
        }
    }
}

fn display_blend_pixel(address:*mut u8,pitch:u64,width:u64,height:u64,x:u64,y:u64,color:u32,alpha:u8) {
    if address.is_null()||x>=width||y>=height||alpha==0{return;}
    let offset=y*pitch+x*4;
    let old=unsafe{read_volatile(address.add(offset as usize).cast::<u32>())};
    let a=alpha as u32;let inverse=255-a;
    let channel=|shift:u32|((((color>>shift)&0xff)*a+((old>>shift)&0xff)*inverse)/255)<<shift;
    let mixed=channel(16)|channel(8)|channel(0);
    unsafe{write_volatile(address.add(offset as usize).cast::<u32>(),mixed);}
}

fn display_blend_rect(
    address:*mut u8,pitch:u64,width:u64,height:u64,
    x:u64,y:u64,rect_width:u64,rect_height:u64,color:u32,alpha:u8,
) {
    if address.is_null(){return;}
    let x0=x.min(width);let y0=y.min(height);
    let x1=x.saturating_add(rect_width).min(width);
    let y1=y.saturating_add(rect_height).min(height);
    if x0>=x1||y0>=y1{return;}
    let a=alpha as u32;let inverse=255-a;
    for py in y0..y1 {for px in x0..x1 {
        let offset=py*pitch+px*4;
        let old=unsafe{read_volatile(address.add(offset as usize).cast::<u32>())};
        let channel=|shift:u32|{
            ((((color>>shift)&0xff)*a+((old>>shift)&0xff)*inverse)/255)<<shift
        };
        let mixed=channel(16)|channel(8)|channel(0);
        unsafe{write_volatile(address.add(offset as usize).cast::<u32>(),mixed);}
    }}
}
fn display_blend_round_rect(
    address:*mut u8,pitch:u64,width:u64,height:u64,
    x:u64,y:u64,rect_width:u64,rect_height:u64,radius:u64,color:u32,alpha:u8,
) {
    let radius=radius.min(rect_width/2).min(rect_height/2);
    if radius==0 {display_blend_rect(address,pitch,width,height,x,y,rect_width,rect_height,color,alpha);return;}
    for row in 0..rect_height {
        let dy=if row<radius{radius-row}else if row>=rect_height-radius{row-(rect_height-radius-1)}else{0};
        let mut inset=0u64;
        if dy>0 {
            let target=(radius*radius).saturating_sub(dy*dy);
            while inset<radius&&(radius-inset)*(radius-inset)>target{inset+=1;}
        }
        if rect_width>inset*2 {
            display_blend_rect(address,pitch,width,height,x+inset,y+row,rect_width-inset*2,1,color,alpha);
        }
    }
}

fn display_glyph(ch: u8) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        b'A' => [14,17,17,31,17,17,17], b'B' => [30,17,17,30,17,17,30],
        b'C' => [14,17,16,16,16,17,14], b'D' => [30,17,17,17,17,17,30],
        b'E' => [31,16,16,30,16,16,31], b'F' => [31,16,16,30,16,16,16],
        b'G' => [14,17,16,23,17,17,15], b'H' => [17,17,17,31,17,17,17],
        b'I' => [14,4,4,4,4,4,14], b'J' => [7,2,2,2,18,18,12],
        b'K' => [17,18,20,24,20,18,17], b'L' => [16,16,16,16,16,16,31],
        b'M' => [17,27,21,21,17,17,17], b'N' => [17,25,21,19,17,17,17],
        b'O' => [14,17,17,17,17,17,14], b'P' => [30,17,17,30,16,16,16],
        b'Q' => [14,17,17,17,21,18,13], b'R' => [30,17,17,30,20,18,17],
        b'S' => [15,16,16,14,1,1,30], b'T' => [31,4,4,4,4,4,4],
        b'U' => [17,17,17,17,17,17,14], b'V' => [17,17,17,17,17,10,4],
        b'W' => [17,17,17,21,21,21,10], b'X' => [17,17,10,4,10,17,17],
        b'Y' => [17,17,10,4,4,4,4], b'Z' => [31,1,2,4,8,16,31],
        b'0' => [14,17,19,21,25,17,14], b'1' => [4,12,4,4,4,4,14],
        b'2' => [14,17,1,2,4,8,31], b'3' => [30,1,1,14,1,1,30],
        b'4' => [2,6,10,18,31,2,2], b'5' => [31,16,16,30,1,1,30],
        b'6' => [14,16,16,30,17,17,14], b'7' => [31,1,2,4,8,8,8],
        b'8' => [14,17,17,14,17,17,14], b'9' => [14,17,17,15,1,1,14],
        b'-' => [0,0,0,31,0,0,0], b'_' => [0,0,0,0,0,0,31],
        b'.' => [0,0,0,0,0,12,12], b':' => [0,12,12,0,12,12,0],
        b'/' => [1,2,2,4,8,8,16], b'>' => [16,8,4,2,4,8,16],
        b'<' => [1,2,4,8,4,2,1], b'[' => [14,8,8,8,8,8,14],
        b']' => [14,2,2,2,2,2,14], b'(' => [2,4,8,8,8,4,2],
        b')' => [8,4,2,2,2,4,8], b'+' => [0,4,4,31,4,4,0],
        b'=' => [0,31,0,31,0,0,0], b',' => [0,0,0,0,4,4,8],
        b'!' => [4,4,4,4,4,0,4], b'?' => [14,17,1,2,4,0,4],
        b' ' => [0; 7],
        _ => [31,17,5,9,4,0,4],
    }
}

const FONT_GLYPH_WIDTH:usize=24;
const FONT_GLYPH_BYTES:usize=FONT_GLYPH_WIDTH*FONT_GLYPH_WIDTH;
#[derive(Clone,Copy)]
struct CachedGlyph { width:u16,height:u16,xmin:i16,ymin:i16,advance:u16,bitmap:[u8;FONT_GLYPH_BYTES] }
const EMPTY_GLYPH:CachedGlyph=CachedGlyph{width:0,height:0,xmin:0,ymin:0,advance:8,bitmap:[0;FONT_GLYPH_BYTES]};
static mut FONT_CACHE:[CachedGlyph;128]=[EMPTY_GLYPH;128];
static mut FONT_READY:bool=false;

fn display_draw_glyph(address: *mut u8, pitch: u64, width: u64, height: u64,
                      x: u64, y: u64, ch: u8, color: u32) {
    const SCALE: u64 = 2;
    let glyph = display_glyph(ch);
    for row in 0..7u64 {
        for col in 0..5u64 {
            if glyph[row as usize] & (1u8 << (4 - col)) != 0 {
                display_fill_rect(address, pitch, width, height,
                    x + col * SCALE, y + row * SCALE, SCALE, SCALE, color);
            }
        }
    }
}

fn display_draw_text(address: *mut u8, pitch: u64, width: u64, height: u64,
                     mut x: u64, y: u64, text: &str, color: u32) {
    if unsafe{read_volatile(core::ptr::addr_of!(FONT_READY))} {
        let baseline=y as i64+15;
        for byte in text.bytes() {
            if byte>=128 {x=x.saturating_add(8);continue;}
            let entry=unsafe{core::ptr::addr_of!(FONT_CACHE).cast::<CachedGlyph>().add(byte as usize)};
            let glyph_width=unsafe{read_volatile(core::ptr::addr_of!((*entry).width))} as usize;
            let glyph_height=unsafe{read_volatile(core::ptr::addr_of!((*entry).height))} as usize;
            let xmin=unsafe{read_volatile(core::ptr::addr_of!((*entry).xmin))} as i64;
            let ymin=unsafe{read_volatile(core::ptr::addr_of!((*entry).ymin))} as i64;
            let advance=unsafe{read_volatile(core::ptr::addr_of!((*entry).advance))} as u64;
            let top=baseline-(ymin+glyph_height as i64);
            let bitmap=unsafe{core::ptr::addr_of!((*entry).bitmap).cast::<u8>()};
            for gy in 0..glyph_height {for gx in 0..glyph_width {
                let alpha=unsafe{read_volatile(bitmap.add(gy*FONT_GLYPH_WIDTH+gx))};
                if alpha==0{continue;}
                let px=x as i64+xmin+gx as i64;let py=top+gy as i64;
                if px>=0&&py>=0 {
                    display_blend_pixel(address,pitch,width,height,px as u64,py as u64,color,alpha);
                }
            }}
            x=x.saturating_add(advance);
            if x>=width{break;}
        }
        return;
    }
    for byte in text.bytes() {
        if x.saturating_add(12) >= width { break; }
        display_draw_glyph(address, pitch, width, height, x, y, byte, color);
        x = x.saturating_add(14);
    }
}

fn display_console_clear() {
    let address = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS)) };
    let width = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH)) };
    let height = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT)) };
    let pitch = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_PITCH)) };
    if address.is_null() { return; }
    display_fill_rect(address, pitch, width, height, 0, 4, width, height.saturating_sub(4), 0x0010_1420);
    display_fill_rect(address, pitch, width, height, 0, 4, width, 64, 0x0018_2434);
    display_draw_text(address, pitch, width, height, 32, 22, "SATANX-OS", 0x0039_d5ff);
    display_draw_text(address, pitch, width, height, 32, 44, "DEVELOPMENT KERNEL 0.1.0", 0x00b8_c7d9);
    display_fill_rect(address, pitch, width, height, 24, 82, width.saturating_sub(48), 1, 0x0030_465e);
    display_draw_text(address, pitch, width, height, 32, 104, "SYSTEM CONSOLE", 0x0039_d5ff);
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_X), 32);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_Y), 136);
    }
}

fn display_console_byte(byte: u8) {
    if !unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_CONSOLE_ACTIVE)) } { return; }
    let address = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS)) };
    if address.is_null() { return; }
    let width = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH)) };
    let height = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT)) };
    let pitch = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_PITCH)) };
    let mut x = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_CURSOR_X)) };
    let mut y = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_CURSOR_Y)) };
    if byte == b'\r' { return; }
    if byte == b'\n' {
        x = 32;
        y = y.saturating_add(20);
    } else if byte == 8 || byte == 127 {
        if x > 32 {
            x = x.saturating_sub(14);
            display_fill_rect(address, pitch, width, height, x, y, 14, 18, 0x0010_1420);
        }
    } else if (0x20..=0x7e).contains(&byte) {
        if x.saturating_add(12) >= width {
            x = 32;
            y = y.saturating_add(20);
        }
        display_fill_rect(address, pitch, width, height, x, y, 12, 18, 0x0010_1420);
        display_draw_glyph(address, pitch, width, height, x, y, byte, 0x00e6_edf3);
        x = x.saturating_add(14);
    } else {
        return;
    }
    if y.saturating_add(18) >= height {
        display_fill_rect(address, pitch, width, height, 16, 128,
            width.saturating_sub(32), height.saturating_sub(132), 0x0010_1420);
        y = 136;
        x = 32;
    }
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_X), x);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_Y), y);
    }
}

fn serial_write_byte(byte: u8) {
    for _ in 0..1_000_000 {
        if unsafe { inb(COM1 + 5) } & 0x20 != 0 {
            unsafe { outb(COM1, byte) };
            break;
        }
        core::hint::spin_loop();
    }
    display_console_byte(byte);
}
pub(crate) fn serial_write(message: &str) {
    for byte in message.bytes() {
        if byte == b'\n' { serial_write_byte(b'\r'); }
        serial_write_byte(byte);
    }
}
fn serial_read_byte() -> Option<u8> {
    if unsafe { inb(COM1 + 5) } & 1 != 0 {
        Some(unsafe { inb(COM1) })
    } else {
        None
    }
}
pub(crate) fn serial_write_u64(mut value: u64) {
    let mut digits = [0u8; 20];
    let mut cursor = digits.len();
    if value == 0 { serial_write_byte(b'0'); return; }
    while value != 0 {
        cursor -= 1;
        digits[cursor] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    for digit in &digits[cursor..] { serial_write_byte(*digit); }
}
pub(crate) fn serial_write_hex(mut value: u64) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut buffer = [b'0'; 16];
    let mut cursor = buffer.len();
    if value == 0 {
        serial_write("0x0");
        return;
    }
    while value != 0 {
        cursor -= 1;
        buffer[cursor] = DIGITS[(value & 0xf) as usize];
        value >>= 4;
    }
    serial_write("0x");
    for byte in &buffer[cursor..] { serial_write_byte(*byte); }
}

fn memory_kind_name(kind: u64) -> &'static str {
    match kind {
        0 => "usable",
        1 => "reserved",
        2 => "acpi-reclaimable",
        3 => "acpi-nvs",
        4 => "bad-memory",
        5 => "bootloader-reclaimable",
        6 => "executable-modules",
        7 => "framebuffer",
        _ => "unknown",
    }
}

fn report_memory_map() {
    const MAX_MEMORY_MAP_ENTRIES: u64 = 4096;
    let response_ptr = unsafe { read_volatile(addr_of!(MEMORY_MAP_REQUEST.response)) };
    if response_ptr.is_null() {
        serial_write("Memory map: unavailable\n");
        return;
    }

    let response = unsafe { &*response_ptr };
    if response.entry_count == 0 || response.entry_count > MAX_MEMORY_MAP_ENTRIES || response.entries.is_null() {
        serial_write("Memory map: invalid response bounds\n");
        return;
    }

    let mut usable_bytes = 0u64;
    let mut previous_end = 0u64;
    let mut valid = true;

    serial_write("Limine memory map entries: ");
    serial_write_u64(response.entry_count);
    serial_write("\n");

    for index in 0..response.entry_count {
        let entry_ptr = unsafe { read_volatile(response.entries.add(index as usize)) };
        if entry_ptr.is_null() {
            serial_write("Memory map: null entry at index ");
            serial_write_u64(index);
            serial_write("\n");
            valid = false;
            continue;
        }

        let entry = unsafe { &*entry_ptr };
        let end = match entry.base.checked_add(entry.length) {
            Some(end) if entry.length != 0 => end,
            _ => {
                serial_write("Memory map: invalid range at index ");
                serial_write_u64(index);
                serial_write("\n");
                valid = false;
                continue;
            }
        };

        if index != 0 && entry.base < previous_end {
            serial_write("Memory map: unsorted or overlapping region at index ");
            serial_write_u64(index);
            serial_write("\n");
            valid = false;
        }
        previous_end = end;

        serial_write("  [");
        serial_write_u64(index);
        serial_write("] kind=");
        serial_write(memory_kind_name(entry.kind));
        serial_write("(");
        serial_write_u64(entry.kind);
        serial_write(")");
        serial_write(" base=");
        serial_write_hex(entry.base);
        serial_write(" length=");
        serial_write_hex(entry.length);
        serial_write("\n");

        if entry.kind == 0 {
            usable_bytes = usable_bytes.saturating_add(entry.length);
        }
    }

    serial_write("Memory map validation: ");
    serial_write(if valid { "passed\n" } else { "FAILED\n" });
    serial_write("Usable memory reported (MiB): ");
    serial_write_u64(usable_bytes / (1024 * 1024));
    serial_write("\n");
}

fn initialize_hhdm() {
    let response_ptr = unsafe { read_volatile(addr_of!(HHDM_REQUEST.response)) };
    if response_ptr.is_null() {
        serial_write("HHDM: unavailable\n");
        return;
    }
    let response = unsafe { &*response_ptr };
    unsafe { core::ptr::addr_of_mut!(HHDM_OFFSET).write_volatile(response.offset); }
    serial_write("HHDM: active at virtual offset ");
    serial_write_hex(response.offset);
    serial_write("\n");
}

fn initialize_storage() {
    let hhdm = unsafe { core::ptr::addr_of!(HHDM_OFFSET).read_volatile() };
    let mut allocator = FRAME_ALLOCATOR.lock();
    match unsafe { storage::AhciDisk::probe(&mut allocator, hhdm) } {
        Ok(mut disk) => {
            serial_write("Storage: AHCI SATA disk detected: ");
            serial_write(disk.model());
            serial_write(" sectors=");
            serial_write_u64(disk.sector_count());
            serial_write(" port=");
            serial_write_u64(disk.port_number() as u64);
            serial_write("\n");
            match storage::read_gpt(&mut disk) {
                Ok(table) => {
                    let used = table.partitions.iter().filter(|p| p.is_used()).count();
                    serial_write("Storage: GPT primary table valid; partitions=");
                    serial_write_u64(used as u64);
                    serial_write("\\n");
                }
                Err(error) => {
                    serial_write("Storage: GPT not mounted: ");
                    serial_write(error);
                    serial_write("\\n");
                }
            }
            unsafe { core::ptr::addr_of_mut!(STORAGE_DISK).write(Some(disk)); }
        }
        Err(error) => {
            serial_write("Storage: ");
            serial_write(error);
            serial_write("\n");
        }
    }
}

fn initialize_settings_storage() {
    let hhdm = unsafe { core::ptr::addr_of!(HHDM_OFFSET).read_volatile() };
    let mut allocator = FRAME_ALLOCATOR.lock();
    match unsafe { storage::AhciDisk::probe_port(&mut allocator, hhdm, Some(1)) } {
        Ok(disk) => {
            serial_write("Settings storage: dedicated SATA disk detected; sectors=");
            serial_write_u64(disk.sector_count());
            serial_write("\n");
            unsafe { core::ptr::addr_of_mut!(SETTINGS_DISK).write(Some(disk)); }
        }
        Err(error) => {
            serial_write("Settings storage: ");
            serial_write(error);
            serial_write("\n");
        }
    }
}

fn initialize_filesystem_storage() {
    let hhdm = unsafe { core::ptr::addr_of!(HHDM_OFFSET).read_volatile() };
    let mut allocator = FRAME_ALLOCATOR.lock();
    match unsafe { storage::AhciDisk::probe_port(&mut allocator, hhdm, Some(2)) } {
        Ok(disk) => {
            serial_write("Filesystem storage: dedicated SATA disk detected; sectors=");
            serial_write_u64(disk.sector_count());
            serial_write("\n");
            unsafe { core::ptr::addr_of_mut!(FILESYSTEM_DISK).write(Some(disk)); }
        }
        Err(error) => {
            serial_write("Filesystem storage: ");
            serial_write(error);
            serial_write("\n");
        }
    }
}

fn with_persistent_fs<R>(
    operation: impl FnOnce(&mut persistent_fs::PersistentFs<'_, storage::AhciDisk>) -> Result<R, &'static str>,
) -> Result<R, &'static str> {
    let disk = unsafe { (&mut *core::ptr::addr_of_mut!(FILESYSTEM_DISK)).as_mut() }
        .ok_or("dedicated filesystem disk is unavailable")?;
    let mut filesystem = persistent_fs::PersistentFs::mount(disk)?;
    operation(&mut filesystem)
}

fn normalize_fs_path<'a>(path: &str, current: &str, buffer: &'a mut [u8; 96]) -> Result<&'a str, &'static str> {
    let normalized = ramfs::normalize(path, current, buffer)?;
    if normalized.len() >= 48 { return Err("SXFS paths must be shorter than 48 bytes"); }
    Ok(normalized)
}


fn load_desktop_settings() -> Option<desktop::DesktopSettings> {
    let disk = unsafe { (&mut *core::ptr::addr_of_mut!(SETTINGS_DISK)).as_mut() }?;
    let mut sector = [0u8; 512];
    match unsafe { disk.read_sector(0, &mut sector) } {
        Ok(()) => match desktop::DesktopSettings::decode(&sector[..desktop::DesktopSettings::ENCODED_LEN]) {
            Ok(settings) => {
                serial_write("Desktop settings: loaded from persistent storage\n");
                Some(settings)
            }
            Err(_) => {
                serial_write("Desktop settings: no valid saved configuration; using defaults\n");
                None
            }
        },
        Err(error) => {
            serial_write("Desktop settings: read failed: ");
            serial_write(error);
            serial_write("\n");
            None
        }
    }
}

fn save_desktop_settings(settings: desktop::DesktopSettings) -> Result<(), &'static str> {
    let disk = unsafe { (&mut *core::ptr::addr_of_mut!(SETTINGS_DISK)).as_mut() }
        .ok_or("dedicated settings disk is unavailable")?;
    let mut sector = [0u8; 512];
    unsafe { disk.read_sector(0, &mut sector)?; }
    let owned = &sector[..4] == b"SXDS";
    if !owned && sector.iter().any(|byte| *byte != 0) {
        return Err("settings disk is not blank or owned by SATANX");
    }
    sector = [0; 512];
    sector[..desktop::DesktopSettings::ENCODED_LEN].copy_from_slice(&settings.encode());
    unsafe { disk.write_sector(0, &sector) }
}

fn run_settings_storage_test() {
    let expected = desktop::DesktopSettings { theme: desktop::ThemeId::Nord, layout: desktop::LayoutMode::Floating };
    match save_desktop_settings(expected) {
        Ok(()) => match load_desktop_settings() {
            Some(actual) if actual == expected => serial_write("Desktop settings storage test: PASS (write, flush, read, checksum)\n"),
            _ => serial_write("Desktop settings storage test: FAIL (read-back mismatch)\n"),
        },
        Err(error) => { serial_write("Desktop settings storage test: FAIL ("); serial_write(error); serial_write(")\n"); }
    }
}

fn report_storage() {
    let disk = unsafe { (&mut *core::ptr::addr_of_mut!(STORAGE_DISK)).as_mut() };
    match disk {
        Some(disk) => {
            serial_write("AHCI SATA: ");
            serial_write(disk.model());
            serial_write(" sectors=");
            serial_write_u64(disk.sector_count());
            serial_write(" capacity-MiB=");
            serial_write_u64(disk.sector_count().saturating_mul(512) / (1024 * 1024));
            serial_write("\n");
        }
        None => serial_write("Storage: no writable SATA disk is available\n"),
    }
}

fn report_gpt() {
    let disk = unsafe { (&mut *core::ptr::addr_of_mut!(STORAGE_DISK)).as_mut() };
    let Some(disk) = disk else {
        serial_write("GPT: no disk detected\\n");
        return;
    };
    match storage::read_gpt(disk) {
        Ok(table) => {
            serial_write("GPT: primary table valid; partitions=");
            let used = table.partitions.iter().filter(|p| p.is_used()).count();
            serial_write_u64(used as u64);
            serial_write(" usable-LBAs=");
            serial_write_u64(table.first_usable_lba);
            serial_write("-");
            serial_write_u64(table.last_usable_lba);
            serial_write("\\n");
            for (index, partition) in table.partitions.iter().enumerate() {
                if !partition.is_used() { continue; }
                serial_write("  partition ");
                serial_write_u64((index + 1) as u64);
                serial_write(": LBA ");
                serial_write_u64(partition.first_lba);
                serial_write("-");
                serial_write_u64(partition.last_lba);
                serial_write(" sectors=");
                serial_write_u64(partition.sector_count());
                serial_write("\\n");
            }
        }
        Err(error) => {
            serial_write("GPT: unavailable or invalid: ");
            serial_write(error);
            serial_write("\\n");
        }
    }
}

fn read_storage_sector(lba: u64) {
    let disk = unsafe { (&mut *core::ptr::addr_of_mut!(STORAGE_DISK)).as_mut() };
    let Some(disk) = disk else { serial_write("Storage: no disk detected\n"); return; };
    let mut sector = [0u8; 512];
    match unsafe { disk.read_sector(lba, &mut sector) } {
        Ok(()) => {
            serial_write("Disk sector ");
            serial_write_u64(lba);
            serial_write(" read OK; first 16 bytes:");
            for byte in &sector[..16] {
                serial_write(" ");
                serial_write_hex(*byte as u64);
            }
            serial_write("\n");
        }
        Err(error) => { serial_write("Disk read failed: "); serial_write(error); serial_write("\n"); }
    }
}

fn report_heap() {
    serial_write("Kernel heap: used=");
    serial_write_u64(heap::ALLOCATOR.used() as u64);
    serial_write(" bytes capacity=");
    serial_write_u64(heap::HEAP_SIZE as u64);
    serial_write(" bytes\n");
}

fn report_hhdm() {
    let offset = unsafe { core::ptr::addr_of!(HHDM_OFFSET).read_volatile() };
    if offset == 0 {
        serial_write("HHDM: unavailable\n");
    } else {
        serial_write("HHDM virtual offset: ");
        serial_write_hex(offset);
        serial_write("\n");
    }
}

fn initialize_physical_allocator() {
    const MAX_MEMORY_MAP_ENTRIES: u64 = 4096;
    let response_ptr = unsafe { read_volatile(addr_of!(MEMORY_MAP_REQUEST.response)) };
    if response_ptr.is_null() {
        serial_write("Physical allocator: memory map unavailable\n");
        return;
    }
    let response = unsafe { &*response_ptr };
    if response.entry_count == 0
        || response.entry_count > MAX_MEMORY_MAP_ENTRIES
        || response.entries.is_null()
    {
        serial_write("Physical allocator: invalid memory map\n");
        return;
    }

    let mut allocator = FRAME_ALLOCATOR.lock();
    let mut rejected = 0u64;
    for index in 0..response.entry_count {
        let entry_ptr = unsafe { read_volatile(response.entries.add(index as usize)) };
        if entry_ptr.is_null() {
            rejected += 1;
            continue;
        }
        let entry = unsafe { &*entry_ptr };
        if entry.kind == 0 {
            if allocator.add_region(entry.base, entry.length).is_err() {
                rejected += 1;
            }
        }
    }

    let regions = allocator.region_count();
    let frames = allocator.available_frames();
    serial_write("Physical frame allocator: ready; regions=");
    serial_write_u64(regions as u64);
    serial_write(" free-frames=");
    serial_write_u64(frames);
    serial_write(" frame-size=4096 bytes\n");
    if rejected != 0 {
        serial_write("Physical allocator: rejected regions=");
        serial_write_u64(rejected);
        serial_write("\n");
    }
}

fn print_frame_allocator_stats() {
    let allocator = FRAME_ALLOCATOR.lock();
    let regions = allocator.region_count();
    let frames = allocator.available_frames();
    serial_write("Physical memory: regions=");
    serial_write_u64(regions as u64);
    serial_write(" available-frames=");
    serial_write_u64(frames);
    serial_write(" reusable-frames=");
    serial_write_u64(allocator.free_list_count() as u64);
    serial_write(" available-MiB=");
    serial_write_u64(frames.saturating_mul(memory::FRAME_SIZE) / (1024 * 1024));
    serial_write("\n");
}

fn allocate_physical_frame_command() {
    let mut allocator = FRAME_ALLOCATOR.lock();
    match allocator.allocate_frame() {
        Some(address) => {
            serial_write("Allocated physical frame at ");
            serial_write_hex(address);
            let offset = unsafe { core::ptr::addr_of!(HHDM_OFFSET).read_volatile() };
            if offset == 0 {
                serial_write(" (HHDM unavailable; frame not touched)\n");
            } else {
                match unsafe { memory::zero_frame(offset, address) } {
                    Ok(()) => serial_write(" (mapped and zeroed through HHDM)\n"),
                    Err(error) => {
                        serial_write(" (frame clear failed: ");
                        serial_write(error);
                        serial_write(")\n");
                    }
                }
            }
        }
        None => serial_write("No physical frames available\n"),
    }
}

fn test_frame_reclaim_command() {
    let mut allocator = FRAME_ALLOCATOR.lock();
    let Some(first) = allocator.allocate_frame() else {
        serial_write("Frame reclaim test: no frame available\n");
        return;
    };
    let offset = unsafe { core::ptr::addr_of!(HHDM_OFFSET).read_volatile() };
    if offset != 0 {
        if let Err(error) = unsafe { memory::zero_frame(offset, first) } {
            serial_write("Frame reclaim test: clear failed: ");
            serial_write(error);
            serial_write("\n");
            let _ = allocator.release_frame(first);
            return;
        }
    }
    if let Err(error) = allocator.release_frame(first) {
        serial_write("Frame reclaim test: release failed: ");
        serial_write(error);
        serial_write("\n");
        return;
    }
    match allocator.allocate_frame() {
        Some(second) if second == first => {
            match allocator.release_frame(second) {
                Ok(()) => serial_write("Frame reclaim test: PASS (released frame reused)\n"),
                Err(error) => {
                    serial_write("Frame reclaim test: final release failed: ");
                    serial_write(error);
                    serial_write("\n");
                }
            }
        }
        Some(second) => {
            let _ = allocator.release_frame(second);
            serial_write("Frame reclaim test: FAIL (released frame not reused)\n");
        }
        None => serial_write("Frame reclaim test: FAIL (allocator empty after release)\n"),
    }
}

fn initialize_framebuffer_splash() {
    let response_ptr = unsafe { read_volatile(addr_of!(FRAMEBUFFER_REQUEST.response)) };
    if response_ptr.is_null() { serial_write("Framebuffer: unavailable\n"); return; }
    let response = unsafe { &*response_ptr };
    if response.framebuffer_count == 0 || response.framebuffers.is_null() {
        serial_write("Framebuffer: no display devices reported\n"); return;
    }
    let framebuffer_ptr = unsafe { read_volatile(response.framebuffers) };
    if framebuffer_ptr.is_null() { serial_write("Framebuffer: invalid descriptor\n"); return; }
    let fb = unsafe { &*framebuffer_ptr };
    if fb.address.is_null() || fb.bpp != 32 || fb.memory_model != 1 || fb.pitch < fb.width.saturating_mul(4) {
        serial_write("Framebuffer: unsupported pixel format\n"); return;
    }
    for y in 0..fb.height {
        for x in 0..fb.width {
            let color: u32 = if y < 4 { 0x0039_d5ff } else { 0x0010_1420 };
            let offset = y.saturating_mul(fb.pitch).saturating_add(x.saturating_mul(4));
            unsafe { write_volatile(fb.address.add(offset as usize).cast::<u32>(), color); }
        }
    }
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_CONSOLE_ACTIVE), true);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_ADDRESS), fb.address);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_WIDTH), fb.width);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_HEIGHT), fb.height);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_PITCH), fb.pitch);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_X), 32);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_Y), 136);
    }
    display_fill_rect(fb.address, fb.pitch, fb.width, fb.height, 0, 4, fb.width, 64, 0x0018_2434);
    display_draw_text(fb.address, fb.pitch, fb.width, fb.height, 32, 22, "SATANX-OS", 0x0039_d5ff);
    display_draw_text(fb.address, fb.pitch, fb.width, fb.height, 32, 44, "DEVELOPMENT KERNEL 0.1.0", 0x00b8_c7d9);
    display_fill_rect(fb.address, fb.pitch, fb.width, fb.height, 24, 82, fb.width.saturating_sub(48), 1, 0x0030_465e);
    display_draw_text(fb.address, fb.pitch, fb.width, fb.height, 32, 104, "SYSTEM CONSOLE", 0x0039_d5ff);
    serial_write("Framebuffer console initialized: ");
    serial_write_u64(fb.width);
    serial_write("x");
    serial_write_u64(fb.height);
    serial_write(" @ 32bpp\n");
}


fn initialize_font() {
    let font_data=&include_bytes!(concat!(env!("OUT_DIR"),"/FiraMono-Regular.ttf"))[..];
    let font=match fontdue::Font::from_bytes(font_data,fontdue::FontSettings::default()) {
        Ok(font)=>font,
        Err(_)=>{serial_write("Graphics: TrueType font load failed; bitmap fallback active\n");return;}
    };
    for code in 32u8..127u8 {
        let (metrics,bitmap)=font.rasterize(code as char,16.0);
        if metrics.width>FONT_GLYPH_WIDTH||metrics.height>FONT_GLYPH_WIDTH{continue;}
        let entry=unsafe{core::ptr::addr_of_mut!(FONT_CACHE).cast::<CachedGlyph>().add(code as usize)};
        unsafe {
            write_volatile(core::ptr::addr_of_mut!((*entry).width),metrics.width as u16);
            write_volatile(core::ptr::addr_of_mut!((*entry).height),metrics.height as u16);
            write_volatile(core::ptr::addr_of_mut!((*entry).xmin),metrics.xmin as i16);
            write_volatile(core::ptr::addr_of_mut!((*entry).ymin),metrics.ymin as i16);
            write_volatile(core::ptr::addr_of_mut!((*entry).advance),((metrics.advance_width+0.5) as u16).max(1));
            let target=core::ptr::addr_of_mut!((*entry).bitmap).cast::<u8>();
            for row in 0..metrics.height {
                for column in 0..metrics.width {
                    let source=row*metrics.width+column;
                    let destination=row*FONT_GLYPH_WIDTH+column;
                    write_volatile(target.add(destination),bitmap[source]);
                }
            }
        }
    }
    unsafe{write_volatile(core::ptr::addr_of_mut!(FONT_READY),true);}
    serial_write("Graphics: antialiased Fira Mono font loaded\n");
}

fn initialize_backbuffer() {
    let framebuffer=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    if framebuffer.is_null(){return;}
    let Some(bytes)=pitch.checked_mul(height) else {serial_write("Backbuffer: size overflow; using direct framebuffer\n");return;};
    let Ok(size)=usize::try_from(bytes) else {serial_write("Backbuffer: size exceeds address space\n");return;};
    let Ok(layout)=Layout::from_size_align(size,4096) else {serial_write("Backbuffer: invalid allocation layout\n");return;};
    let buffer=unsafe{heap::ALLOCATOR.alloc(layout)};
    if buffer.is_null(){serial_write("Backbuffer: allocation failed; using direct framebuffer\n");return;}
    for offset in (0..size).step_by(4) {
        let pixel=unsafe{read_volatile(framebuffer.add(offset).cast::<u32>())};
        unsafe{write_volatile(buffer.add(offset).cast::<u32>(),pixel);}
    }
    unsafe{
        write_volatile(core::ptr::addr_of_mut!(FRAMEBUFFER_ADDRESS),framebuffer);
        write_volatile(core::ptr::addr_of_mut!(FRAMEBUFFER_BYTES),bytes);
        write_volatile(core::ptr::addr_of_mut!(DISPLAY_ADDRESS),buffer);
    }
    serial_write("Graphics: double-buffered framebuffer surface enabled\n");
}

fn present_framebuffer_rect(x:u64,y:u64,width:u64,height:u64) {
    let framebuffer=unsafe{read_volatile(core::ptr::addr_of!(FRAMEBUFFER_ADDRESS))};
    let buffer=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    let screen_w=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let screen_h=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    if framebuffer.is_null()||buffer.is_null()||framebuffer==buffer{return;}
    let clipped=compositor::Rect{x,y,width,height}.clip(
        compositor::Rect{x:0,y:0,width:screen_w,height:screen_h});
    if clipped.is_empty(){return;}
    for py in clipped.y..clipped.y+clipped.height {
        for px in clipped.x..clipped.x+clipped.width {
            let offset=py*pitch+px*4;
            let pixel=unsafe{read_volatile(buffer.add(offset as usize).cast::<u32>())};
            unsafe{write_volatile(framebuffer.add(offset as usize).cast::<u32>(),pixel);}
        }
    }
}

fn present_framebuffer() {
    let framebuffer=unsafe{read_volatile(core::ptr::addr_of!(FRAMEBUFFER_ADDRESS))};
    let buffer=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let bytes=unsafe{read_volatile(core::ptr::addr_of!(FRAMEBUFFER_BYTES))};
    if framebuffer.is_null()||buffer.is_null()||framebuffer==buffer{return;}
    for offset in (0..bytes as usize).step_by(4) {
        let pixel=unsafe{read_volatile(buffer.add(offset).cast::<u32>())};
        unsafe{write_volatile(framebuffer.add(offset).cast::<u32>(),pixel);}
    }
}

fn display_blend_rgb(a:u32,b:u32,step:u32,total:u32)->u32 {
    let total=total.max(1);
    let channel=|shift:u32| {
        let left=(a>>shift)&0xff;let right=(b>>shift)&0xff;
        (left*(total-step.min(total))+right*step.min(total))/total
    };
    (channel(16)<<16)|(channel(8)<<8)|channel(0)
}

fn display_draw_line(address:*mut u8,pitch:u64,width:u64,height:u64,
                         x0:i64,y0:i64,x1:i64,y1:i64,color:u32) {
    let mut x=x0;let mut y=y0;
    let dx=(x1-x0).abs();let sx=if x0<x1{1}else{-1};
    let dy=-(y1-y0).abs();let sy=if y0<y1{1}else{-1};
    let mut error=dx+dy;
    loop {
        if x>=0&&y>=0 {display_blend_pixel(address,pitch,width,height,x as u64,y as u64,color,255);}
        if x==x1&&y==y1{break;}
        let twice=2*error;
        if twice>=dy{error+=dy;x+=sx;}
        if twice<=dx{error+=dx;y+=sy;}
    }
}
fn display_draw_circle(address:*mut u8,pitch:u64,width:u64,height:u64,
                        cx:i64,cy:i64,radius:i64,color:u32) {
    let mut x=radius;let mut y=0i64;let mut error=1-radius;
    while x>=y {
        let points=[(cx+x,cy+y),(cx+y,cy+x),(cx-y,cy+x),(cx-x,cy+y),
                    (cx-x,cy-y),(cx-y,cy-x),(cx+y,cy-x),(cx+x,cy-y)];
        for (px,py) in points {if px>=0&&py>=0{display_blend_pixel(address,pitch,width,height,px as u64,py as u64,color,255);}}
        y+=1;
        if error<0 {error+=2*y+1;} else {x-=1;error+=2*(y-x)+1;}
    }
}
fn desktop_draw_app_icon(address:*mut u8,pitch:u64,width:u64,height:u64,
                         x:u64,y:u64,size:u64,kind:u8,color:u32) {
    let l=x as i64;let t=y as i64;let r=(x+size) as i64;let b=(y+size) as i64;
    let cx=(l+r)/2;let cy=(t+b)/2;
    match kind {
        0=>{
            display_draw_line(address,pitch,width,height,l+3,t+5,r-3,t+5,color);
            display_draw_line(address,pitch,width,height,l+3,t+5,l+3,b-5,color);
            display_draw_line(address,pitch,width,height,r-3,t+5,r-3,b-5,color);
            display_draw_line(address,pitch,width,height,l+3,b-5,r-3,b-5,color);
            display_draw_line(address,pitch,width,height,l+6,cy-2,l+10,cy+1,color);
            display_draw_line(address,pitch,width,height,l+10,cy+1,l+6,cy+4,color);
            display_draw_line(address,pitch,width,height,l+13,cy+5,r-6,cy+5,color);
        }
        1=>{
            display_draw_line(address,pitch,width,height,l+3,t+8,l+3,b-4,color);
            display_draw_line(address,pitch,width,height,l+3,t+8,l+10,t+8,color);
            display_draw_line(address,pitch,width,height,l+10,t+8,l+13,t+11,color);
            display_draw_line(address,pitch,width,height,l+13,t+11,r-3,t+11,color);
            display_draw_line(address,pitch,width,height,r-3,t+11,r-3,b-4,color);
            display_draw_line(address,pitch,width,height,r-3,b-4,l+3,b-4,color);
        }
        2=>{
            display_draw_circle(address,pitch,width,height,cx,cy,10,color);
            display_draw_line(address,pitch,width,height,cx-10,cy,cx+10,cy,color);
            display_draw_line(address,pitch,width,height,cx,cy-10,cx,cy+10,color);
            display_draw_line(address,pitch,width,height,cx-5,cy-8,cx-5,cy+8,color);
            display_draw_line(address,pitch,width,height,cx+5,cy-8,cx+5,cy+8,color);
        }
        3=>{
            display_draw_circle(address,pitch,width,height,cx,cy,7,color);
            display_draw_circle(address,pitch,width,height,cx,cy,3,color);
            for (dx,dy) in [(0,-11),(8,-8),(11,0),(8,8),(0,11),(-8,8),(-11,0),(-8,-8)] {
                display_draw_line(address,pitch,width,height,cx+dx/2,cy+dy/2,cx+dx,cy+dy,color);
            }
        }
        _=>{
            display_draw_line(address,pitch,width,height,l+3,t+5,r-3,t+5,color);
            display_draw_line(address,pitch,width,height,l+3,t+5,l+3,b-8,color);
            display_draw_line(address,pitch,width,height,r-3,t+5,r-3,b-8,color);
            display_draw_line(address,pitch,width,height,l+3,b-8,r-3,b-8,color);
            display_draw_line(address,pitch,width,height,cx, b-8,cx,b-4,color);
            display_draw_line(address,pitch,width,height,cx-5,b-4,cx+5,b-4,color);
            display_draw_line(address,pitch,width,height,l+7,cy+2,l+7,cy-1,color);
            display_draw_line(address,pitch,width,height,l+11,cy+2,l+11,cy-3,color);
            display_draw_line(address,pitch,width,height,l+15,cy+2,l+15,cy-6,color);
        }
    }
}

fn desktop_render() {
    desktop_render_theme(desktop::ThemeId::Midnight.palette());
}

fn desktop_render_theme(palette:desktop::Palette) {
    let address=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let width=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    if address.is_null()||width<640||height<400{return;}

    // Full-resolution atmospheric wallpaper: smooth diagonal colour field,
    // restrained depth shapes, and no tiled or pixel-art motifs.
    for y in 0..height {
        let vertical=y.saturating_mul(150)/height.max(1);
        for x in 0..width {
            let horizontal=x.saturating_mul(42)/width.max(1);
            let lift=(width.saturating_sub(x).min(y).saturating_mul(12)/width.max(1)).min(12);
            let r=7+horizontal/5+lift/3;
            let g=12+vertical/5+horizontal/4+lift/2;
            let b=23+vertical/3+horizontal/2+lift;
            let color=((r.min(255) as u32)<<16)|((g.min(255) as u32)<<8)|b.min(255) as u32;
            let offset=y*pitch+x*4;
            unsafe{write_volatile(address.add(offset as usize).cast::<u32>(),color);}
        }
    }
    display_blend_round_rect(address,pitch,width,height,width*55/100,height/10,width*55/100,height*58/100,220,0x00133d59,34);
    display_blend_round_rect(address,pitch,width,height,width/12,height*48/100,width*52/100,height*45/100,190,0x00102d4a,34);
    display_blend_round_rect(address,pitch,width,height,width*35/100,height*32/100,width*48/100,height*55/100,240,0x001b2449,22);
    display_draw_line(address,pitch,width,height,(width*58/100) as i64,(height*22/100) as i64,(width*92/100) as i64,(height*62/100) as i64,0x001b3a52);
    display_draw_line(address,pitch,width,height,(width*63/100) as i64,(height*16/100) as i64,(width*96/100) as i64,(height*55/100) as i64,0x00152e46);

    // Compact floating top panel, inspired by modern Waybar/Hyprland layouts.
    display_blend_round_rect(address,pitch,width,height,12,8,width.saturating_sub(24),38,13,0x00101828,226);
    display_fill_round_rect(address,pitch,width,height,22,15,24,24,8,palette.accent);
    display_draw_text(address,pitch,width,height,29,21,"S",0x00081218);
    display_draw_text(address,pitch,width,height,58,21,"SATANX",palette.text);
    display_draw_text(address,pitch,width,height,132,21,"DESKTOP",palette.muted);

    let ws_left=width/2-108;
    for i in 0..4u64 {
        let x=ws_left+i*52;
        let active=i==0;
        display_fill_round_rect(address,pitch,width,height,x,14,42,26,9,if active{palette.accent_surface}else{0x00202c40});
        let digit=[b'1'+i as u8];
        display_draw_text(address,pitch,width,height,x+17,21,core::str::from_utf8(&digit).unwrap_or("1"),if active{palette.accent}else{palette.muted});
    }
    display_draw_text(address,pitch,width,height,width.saturating_sub(166),21,"VGPU  •  SW",palette.muted);

    // Minimal desktop identity and shortcut hint; keep the canvas uncluttered.
    let left=width/2-250;
    let top=height/2-78;
    display_draw_text(address,pitch,width,height,left,top,"SATANX",palette.text);
    display_fill_round_rect(address,pitch,width,height,left,top+31,58,3,2,palette.accent);
    display_draw_text(address,pitch,width,height,left,top+57,"A DESKTOP BUILT FOR FOCUS.",palette.muted);
    display_draw_text(address,pitch,width,height,left,top+88,"SUPER + SPACE   OPEN APP LAUNCHER",0x008da8bf);

    // Centered glass dock; icon hit regions remain aligned with the window manager.
    let dock_w=380u64;
    let dock_x=width/2-dock_w/2;
    let dock_y=height.saturating_sub(72);
    display_blend_round_rect(address,pitch,width,height,dock_x,dock_y,dock_w,58,19,0x00101828,232);
    display_fill_round_rect(address,pitch,width,height,dock_x+18,dock_y+1,dock_w-36,1,1,0x00465b70);
    let dock_apps=[desktop::App::Terminal,desktop::App::Files,desktop::App::Browser,desktop::App::Settings,desktop::App::Monitor];
    for i in 0..5u64 {
        let x=dock_x+24+i*66;
        display_fill_round_rect(address,pitch,width,height,x,dock_y+9,42,39,13,0x00243142);
        desktop_draw_app_icon(address,pitch,width,height,x+9,dock_y+17,24,dock_apps[i as usize] as u8-1,0x00c5d4e3);
        display_fill_round_rect(address,pitch,width,height,x+18,dock_y+50,6,2,1,0x0060788d);
    }
    display_fill_round_rect(address,pitch,width,height,18,height.saturating_sub(60),76,40,12,0x00101828);
    display_draw_text(address,pitch,width,height,31,height.saturating_sub(45),"MENU",palette.text);
}
const POINTER_MASK: [u16; 18] = [
    0x800,0xC00,0xE00,0xF00,0xF80,0xFC0,0xFE0,0xFF0,0xFF8,
    0xF80,0xDC0,0x8E0,0x060,0x070,0x030,0x030,0,0,
];

fn cursor_hide() {
    let address=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    let width=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    if address.is_null() || !unsafe{read_volatile(core::ptr::addr_of!(CURSOR_VISIBLE))} { return; }
    let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))};
    let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))};
    for row in 0..18u64 { for col in 0..12u64 {
        if x+col>=width || y+row>=height { continue; }
        let off=(y+row)*pitch+(x+col)*4;
        let saved=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_BACKGROUND).cast::<u32>().add((row*12+col) as usize))};
        unsafe{write_volatile(address.add(off as usize).cast::<u32>(),saved);}
    }}
    unsafe{write_volatile(core::ptr::addr_of_mut!(CURSOR_VISIBLE),false);}
    present_framebuffer_rect(x,y,12,18);
}
fn cursor_draw() {
    let address=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    let width=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    if address.is_null() || width<12 || height<18 { return; }
    let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))}.min(width-12);
    let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))}.min(height-18);
    unsafe{write_volatile(core::ptr::addr_of_mut!(CURSOR_X),x);write_volatile(core::ptr::addr_of_mut!(CURSOR_Y),y);}
    for row in 0..18u64 { for col in 0..12u64 {
        let off=(y+row)*pitch+(x+col)*4; let slot=(row*12+col) as usize;
        let old=unsafe{read_volatile(address.add(off as usize).cast::<u32>())};
        unsafe{write_volatile(core::ptr::addr_of_mut!(CURSOR_BACKGROUND).cast::<u32>().add(slot),old);}
        if POINTER_MASK[row as usize] & (1 << (11-col)) != 0 {
            let edge=col==0 || row==0
                || (col>0 && POINTER_MASK[row as usize] & (1 << (12-col))==0)
                || (row>0 && POINTER_MASK[(row-1) as usize] & (1 << (11-col))==0);
            unsafe{write_volatile(address.add(off as usize).cast::<u32>(),if edge{0x0006_0b12}else{0x00f4_f8ff});}
        }
    }}
    unsafe{write_volatile(core::ptr::addr_of_mut!(CURSOR_VISIBLE),true);}
    present_framebuffer_rect(x,y,12,18);
}
fn cursor_move(dx:i16,dy:i16) {
    cursor_hide();
    let width=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))} as i64;
    let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))} as i64;
    unsafe{
        write_volatile(core::ptr::addr_of_mut!(CURSOR_X),(x+dx as i64).clamp(0,width.saturating_sub(12) as i64) as u64);
        write_volatile(core::ptr::addr_of_mut!(CURSOR_Y),(y+dy as i64).clamp(0,height.saturating_sub(18) as i64) as u64);
    }
    cursor_draw();
}
fn desktop_panel_render(panel:u8) {
    if panel==0{return;}
    let a=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let w=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let h=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    let p=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    let x=w/2-230; let y=h/2-150;
    display_fill_rect(a,p,w,h,x+5,y+7,460,300,0x0004_080e);
    display_fill_rect(a,p,w,h,x,y,460,300,0x0018_2639);
    display_fill_rect(a,p,w,h,x,y,460,42,0x0026_3b54);
    let heading=match panel{1=>"APPLICATION LAUNCHER",2=>"TERMINAL",3=>"FILES",4=>"SETTINGS",5=>"SYSTEM MONITOR",_=>"WORKSPACE"};
    let detail=match panel{2=>"USE THE CODESPACE TERMINAL FOR COMMANDS.",3=>"VIRTUAL FILESYSTEM - WORK IN PROGRESS.",4=>"MORE CONTROLS WILL BE ADDED HERE.",5=>"LIVE METRICS ARE NOT CONNECTED YET.",_=>"CLICK AN APP ICON OR CLOSE THIS PANEL."};
    display_draw_text(a,p,w,h,x+18,y+16,heading,0x00f4_f8ff);
    display_fill_rect(a,p,w,h,x+420,y+12,22,22,0x00a9_4050);
    display_draw_text(a,p,w,h,x+426,y+19,"X",0x00ffffff);
    display_draw_text(a,p,w,h,x+24,y+76,detail,0x0039_d5ff);
    display_draw_text(a,p,w,h,x+24,y+118,"MOUSE INPUT: PS/2 POLLING",0x00d0_dbea);
    display_draw_text(a,p,w,h,x+24,y+154,"VGPU: SOFTWARE FRAMEBUFFER",0x008b_a3ba);
}
fn desktop_update_clock(state:&desktop::Desktop) {
    let address=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let width=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    if address.is_null()||width<700||height<38{return;}
    let x=width.saturating_sub(600);
    display_blend_rect(address,pitch,width,height,x,0,160,38,state.palette().topbar,232);
    let uptime=timer::ticks()/timer::TICK_HZ;
    let minutes=(uptime/60)%100;let seconds=uptime%60;
    let mut clock=*b"UP 00:00";
    clock[3]=b'0'+(minutes/10) as u8;clock[4]=b'0'+(minutes%10) as u8;
    clock[6]=b'0'+(seconds/10) as u8;clock[7]=b'0'+(seconds%10) as u8;
    let clock_text=core::str::from_utf8(&clock).unwrap_or("UP --:--");
    display_draw_text(address,pitch,width,height,x,13,clock_text,state.palette().muted);
    present_framebuffer_rect(x,0,160,38);
}


fn files_path_snapshot(buffer: &mut [u8; 48]) -> &str {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_CURRENT_PATH_LEN)) };
    if len == 0 {
        buffer[0] = b'/';
        unsafe {
            write_volatile(core::ptr::addr_of_mut!(FILES_CURRENT_PATH_LEN), 1);
            write_volatile(core::ptr::addr_of_mut!(FILES_CURRENT_PATH).cast::<u8>(), b'/');
        }
        return "/";
    }
    let source = core::ptr::addr_of!(FILES_CURRENT_PATH).cast::<u8>();
    for (index, byte) in buffer.iter_mut().enumerate().take(len.min(48)) {
        *byte = unsafe { read_volatile(source.add(index)) };
    }
    core::str::from_utf8(&buffer[..len.min(48)]).unwrap_or("/")
}

fn files_set_path(path: &str) {
    if path.is_empty() || path.len() >= 48 { return; }
    let target = core::ptr::addr_of_mut!(FILES_CURRENT_PATH).cast::<u8>();
    for index in 0..48 {
        unsafe { write_volatile(target.add(index), path.as_bytes().get(index).copied().unwrap_or(0)); }
    }
    unsafe { write_volatile(core::ptr::addr_of_mut!(FILES_CURRENT_PATH_LEN), path.len()); }
    files_clear_open_file();
}

fn files_open_file_snapshot(buffer: &mut [u8; 48]) -> Option<&str> {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_OPEN_FILE_LEN)) };
    if len == 0 { return None; }
    let source = core::ptr::addr_of!(FILES_OPEN_FILE).cast::<u8>();
    for (index, byte) in buffer.iter_mut().enumerate().take(len.min(48)) {
        *byte = unsafe { read_volatile(source.add(index)) };
    }
    core::str::from_utf8(&buffer[..len.min(48)]).ok()
}

fn files_clear_open_file() {
    let target = core::ptr::addr_of_mut!(FILES_OPEN_FILE).cast::<u8>();
    for index in 0..48 { unsafe { write_volatile(target.add(index), 0); } }
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(FILES_OPEN_FILE_LEN), 0);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDITING), false);
    }
}

fn files_set_open_file(path: &str) {
    if path.is_empty() || path.len() >= 48 { return; }
    files_set_editing(false);
    let target = core::ptr::addr_of_mut!(FILES_OPEN_FILE).cast::<u8>();
    for index in 0..48 {
        unsafe { write_volatile(target.add(index), path.as_bytes().get(index).copied().unwrap_or(0)); }
    }
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(FILES_OPEN_FILE_LEN), path.len());
        write_volatile(core::ptr::addr_of_mut!(FILES_DELETE_ARMED), false);
    }
}

fn files_delete_armed() -> bool {
    unsafe { read_volatile(core::ptr::addr_of!(FILES_DELETE_ARMED)) }
}

fn files_set_delete_armed(armed: bool) {
    unsafe { write_volatile(core::ptr::addr_of_mut!(FILES_DELETE_ARMED), armed); }
}

fn files_is_editing() -> bool {
    unsafe { read_volatile(core::ptr::addr_of!(FILES_EDITING)) }
}

fn files_set_editing(editing: bool) {
    unsafe { write_volatile(core::ptr::addr_of_mut!(FILES_EDITING), editing); }
}

fn files_edit_snapshot(buffer: &mut [u8; 4096]) -> usize {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_LEN)) }.min(4096);
    let source = core::ptr::addr_of!(FILES_EDIT_BUFFER).cast::<u8>();
    for (index, byte) in buffer.iter_mut().enumerate().take(len) {
        *byte = unsafe { read_volatile(source.add(index)) };
    }
    len
}

fn files_edit_load(path: &str) -> Result<(), &'static str> {
    let mut buffer = [0u8; 4096];
    let len = with_persistent_fs(|fs| fs.read_file(path, &mut buffer))?;
    if core::str::from_utf8(&buffer[..len]).is_err() {
        return Err("binary files cannot be edited as text");
    }
    let target = core::ptr::addr_of_mut!(FILES_EDIT_BUFFER).cast::<u8>();
    for index in 0..4096 {
        unsafe { write_volatile(target.add(index), buffer.get(index).copied().unwrap_or(0)); }
    }
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_LEN), len);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_CURSOR), len);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDITING), true);
    }
    Ok(())
}

fn files_edit_insert(byte: u8) {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_LEN)) }.min(4096);
    let cursor = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_CURSOR)) }.min(len);
    if len >= 4096 { files_set_status("Editor full (4096 bytes)"); return; }
    let target = core::ptr::addr_of_mut!(FILES_EDIT_BUFFER).cast::<u8>();
    unsafe {
        for index in (cursor..len).rev() {
            let value = read_volatile(target.add(index));
            write_volatile(target.add(index + 1), value);
        }
        write_volatile(target.add(cursor), byte);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_LEN), len + 1);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_CURSOR), cursor + 1);
    }
}

fn files_edit_backspace() {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_LEN)) }.min(4096);
    let cursor = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_CURSOR)) }.min(len);
    if cursor == 0 { return; }
    let target = core::ptr::addr_of_mut!(FILES_EDIT_BUFFER).cast::<u8>();
    unsafe {
        for index in cursor..len {
            let value = read_volatile(target.add(index));
            write_volatile(target.add(index - 1), value);
        }
        write_volatile(target.add(len - 1), 0);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_LEN), len - 1);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_CURSOR), cursor - 1);
    }
}

fn files_edit_delete() {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_LEN)) }.min(4096);
    let cursor = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_CURSOR)) }.min(len);
    if cursor >= len { return; }
    let target = core::ptr::addr_of_mut!(FILES_EDIT_BUFFER).cast::<u8>();
    unsafe {
        for index in cursor + 1..len {
            let value = read_volatile(target.add(index));
            write_volatile(target.add(index - 1), value);
        }
        write_volatile(target.add(len - 1), 0);
        write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_LEN), len - 1);
    }
}

fn files_edit_move_cursor(direction: i8) {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_LEN)) }.min(4096);
    let mut cursor = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_CURSOR)) }.min(len);
    let source = core::ptr::addr_of!(FILES_EDIT_BUFFER).cast::<u8>();
    if direction == 2 {
        while cursor < len && unsafe { read_volatile(source.add(cursor)) } != b'\n' {
            cursor += 1;
        }
    } else if direction == 0 {
        while cursor > 0 && unsafe { read_volatile(source.add(cursor - 1)) } != b'\n' {
            cursor -= 1;
        }
    } else if direction < 0 {
        cursor = cursor.saturating_sub(1);
    } else if direction > 0 {
        cursor = cursor.saturating_add(1).min(len);
    }
    unsafe { write_volatile(core::ptr::addr_of_mut!(FILES_EDIT_CURSOR), cursor); }
}

fn files_edit_save() -> Result<(), &'static str> {
    let mut buffer = [0u8; 4096];
    let len = files_edit_snapshot(&mut buffer);
    let mut path_buffer = [0u8; 48];
    let path = files_open_file_snapshot(&mut path_buffer).ok_or("No file is open")?;
    with_persistent_fs(|fs| fs.write_file(path, &buffer[..len]))
}

fn format_page_label(current: usize, total: usize, output: &mut [u8; 24]) -> &str {
    let mut temp = [0u8; 24];
    let mut at = 0usize;
    for value in [current, total] {
        let mut digits = [0u8; 20];
        let mut n = value;
        let mut len = 0usize;
        loop {
            digits[len] = b'0' + (n % 10) as u8;
            len += 1;
            n /= 10;
            if n == 0 { break; }
        }
        for i in (0..len).rev() { temp[at] = digits[i]; at += 1; }
        if at < temp.len() { temp[at] = b'/'; at += 1; }
    }
    output[..at].copy_from_slice(&temp[..at]);
    core::str::from_utf8(&output[..at]).unwrap_or("")
}

fn files_page_snapshot() -> usize {
    unsafe { read_volatile(core::ptr::addr_of!(FILES_PAGE)) }
}

fn files_set_page(page: usize) {
    unsafe { write_volatile(core::ptr::addr_of_mut!(FILES_PAGE), page); }
}

fn files_set_status(message: &str) {
    let len = message.len().min(63);
    let target = core::ptr::addr_of_mut!(FILES_STATUS).cast::<u8>();
    for index in 0..64 {
        let byte = if index < len { message.as_bytes()[index] } else { 0 };
        unsafe { write_volatile(target.add(index), byte); }
    }
    unsafe { write_volatile(core::ptr::addr_of_mut!(FILES_STATUS_LEN), len); }
}

fn files_status_snapshot(buffer: &mut [u8; 64]) -> &str {
    let len = unsafe { read_volatile(core::ptr::addr_of!(FILES_STATUS_LEN)) }.min(63);
    let source = core::ptr::addr_of!(FILES_STATUS).cast::<u8>();
    for (index, byte) in buffer.iter_mut().enumerate().take(len) {
        *byte = unsafe { read_volatile(source.add(index)) };
    }
    core::str::from_utf8(&buffer[..len]).unwrap_or("")
}

fn files_join_path<'a>(parent: &str, name: &str, output: &'a mut [u8; 48]) -> Option<&'a str> {
    let mut len = 0usize;
    if parent != "/" {
        if parent.len() + 1 + name.len() >= output.len() { return None; }
        output[..parent.len()].copy_from_slice(parent.as_bytes());
        len = parent.len();
        output[len] = b'/';
        len += 1;
    } else {
        if 1 + name.len() >= output.len() { return None; }
        output[0] = b'/';
        len = 1;
    }
    output[len..len + name.len()].copy_from_slice(name.as_bytes());
    len += name.len();
    core::str::from_utf8(&output[..len]).ok()
}

fn desktop_render_files(
    address: *mut u8, pitch: u64, width: u64, height: u64,
    bounds: desktop::Rect, palette: desktop::Palette,
) {
    let x = bounds.x + 18;
    let content_width = bounds.width.saturating_sub(36);
    let top = bounds.y + 92;
    display_fill_round_rect(address,pitch,width,height,x,top,content_width,34,8,palette.surface_alt);
    display_draw_text(address,pitch,width,height,x+12,top+10,"UP",palette.accent);
    display_fill_round_rect(address,pitch,width,height,x+54,top+4,104,26,6,palette.accent_surface);
    display_draw_text(address,pitch,width,height,x+64,top+10,"NEW FOLDER",palette.accent);
    display_fill_round_rect(address,pitch,width,height,x+166,top+4,92,26,6,palette.accent_surface);
    display_draw_text(address,pitch,width,height,x+176,top+10,"NEW FILE",palette.accent);
    display_fill_round_rect(address,pitch,width,height,x+264,top+4,68,26,6,palette.accent_surface);
    display_draw_text(address,pitch,width,height,x+274,top+10,"EDIT",palette.accent);
    display_fill_round_rect(address,pitch,width,height,x+336,top+4,76,26,6,palette.accent_surface);
    display_draw_text(address,pitch,width,height,x+346,top+10,"DELETE",if files_delete_armed() {0x00e0_5a67} else {palette.muted});
    let mut status_buffer = [0u8; 64];
    let status = files_status_snapshot(&mut status_buffer);
    if !status.is_empty() {
        display_draw_text(address,pitch,width,height,x+350,top+10,status,palette.muted);
    }
    let mut path_buffer = [0u8; 48];
    let path = files_path_snapshot(&mut path_buffer);
    display_draw_text(address,pitch,width,height,x+8,top+44,path,palette.muted);

    let mut opened_buffer = [0u8; 48];
    if let Some(opened) = files_open_file_snapshot(&mut opened_buffer) {
        display_draw_text(address,pitch,width,height,x+8,top+76,opened,palette.accent);
        if files_is_editing() {
            display_draw_text(address,pitch,width,height,x+12,top+104,"EDITING  Ctrl+S: SAVE  Esc: CANCEL",palette.accent);
            let mut edit_buffer = [0u8; 4096];
            let len = files_edit_snapshot(&mut edit_buffer);
            let text = core::str::from_utf8(&edit_buffer[..len]).unwrap_or("[binary file: editing disabled]");
            let cursor = unsafe { read_volatile(core::ptr::addr_of!(FILES_EDIT_CURSOR)) }.min(len);
            let before = &edit_buffer[..cursor];
            let cursor_line = before.iter().filter(|byte| **byte == b'\n').count();
            let scroll_line = cursor_line.saturating_sub(5);
            for (line, part) in text.split('\n').skip(scroll_line).take(6).enumerate() {
                display_draw_text(address,pitch,width,height,x+12,top+132+line as u64*28,part,palette.text);
            }
            let column = before.iter().rposition(|byte| *byte == b'\n')
                .map(|last| before.len() - last - 1).unwrap_or(before.len());
            let visible_line = cursor_line.saturating_sub(scroll_line);
            if visible_line < 6 {
                let caret_x = x + 12 + (column as u64 * 10).min(content_width.saturating_sub(28));
                display_fill_rect(address,pitch,width,height,caret_x,top+132+visible_line as u64*28,2,18,palette.accent);
            }
        } else {
            let mut contents = [0u8; 512];
            match with_persistent_fs(|fs| fs.read_file(opened, &mut contents)) {
                Ok(size) => {
                    let text = core::str::from_utf8(&contents[..size]).unwrap_or("[binary or non-UTF-8 file]");
                    for (line, part) in text.split('\n').take(7).enumerate() {
                        display_draw_text(address,pitch,width,height,x+12,top+108+line as u64*28,part,palette.text);
                    }
                }
                Err(error) => display_draw_text(address,pitch,width,height,x+12,top+108,error,palette.muted),
            }
        }
        return;
    }

    let page = files_page_snapshot();
    let first_row = page.saturating_mul(8);
    let mut total_rows = 0usize;
    match with_persistent_fs(|fs| fs.list(path, |name, directory, size| {
        if total_rows >= first_row && total_rows < first_row + 8 {
            let row = total_rows - first_row;
            let y = top + 76 + row as u64 * 38;
            display_fill_round_rect(address,pitch,width,height,x+4,y,content_width.saturating_sub(8),32,6,
                if row % 2 == 0 { palette.surface } else { palette.surface_alt });
            display_draw_text(address,pitch,width,height,x+14,y+9,if directory {"[DIR]"} else {"[FILE]"},
                if directory {palette.accent} else {palette.muted});
            display_draw_text(address,pitch,width,height,x+78,y+9,name,palette.text);
            if !directory {
                display_draw_text(address,pitch,width,height,x+content_width.saturating_sub(100),y+9,
                    if size==0 {"EMPTY"} else {"FILE"},palette.muted);
            }
        }
        total_rows += 1;
    })) {
        Ok(()) if total_rows == 0 => display_draw_text(address,pitch,width,height,x+12,top+90,"This folder is empty.",palette.muted),
        Ok(()) => {},
        Err(error) => display_draw_text(address,pitch,width,height,x+12,top+90,error,palette.muted),
    }
    let page_count = total_rows.max(1).div_ceil(8);
    let safe_page = page.min(page_count.saturating_sub(1));
    if safe_page != page { files_set_page(safe_page); }
    let footer_y = top + 76 + 8 * 38 + 6;
    display_fill_round_rect(address,pitch,width,height,x+4,footer_y,content_width.saturating_sub(8),28,6,palette.surface_alt);
    display_draw_text(address,pitch,width,height,x+14,footer_y+8,"PREV",if safe_page==0 {palette.muted} else {palette.accent});
    display_draw_text(address,pitch,width,height,x+72,footer_y+8,"NEXT",if safe_page+1>=page_count {palette.muted} else {palette.accent});
    let mut page_label = [0u8; 24];
    let label = format_page_label(safe_page + 1, page_count, &mut page_label);
    display_draw_text(address,pitch,width,height,x+132,footer_y+8,label,palette.text);

}

fn desktop_files_click(state: &desktop::Desktop, x: u64, y: u64) -> bool {
    let Some(window) = state.windows().iter().rev().find(|window|
        window.visible && window.workspace == state.workspace()
        && window.app == desktop::App::Files && window.bounds.contains(x,y)
    ) else { return false; };
    let bounds = window.bounds;
    let toolbar_y = bounds.y + 92;
    if y >= toolbar_y && y < toolbar_y + 34 {
        if x >= bounds.x + 18 && x < bounds.x + 70 {
            let mut current_buffer = [0u8; 48];
            let current = files_path_snapshot(&mut current_buffer);
            let mut opened_buffer = [0u8; 48];
            if files_open_file_snapshot(&mut opened_buffer).is_some() {
                files_clear_open_file();
                files_set_status("Returned to folder");
            } else if current != "/" {
                let bytes = current.as_bytes();
                let parent_end = bytes.iter().rposition(|byte| *byte == b'/').unwrap_or(0);
                let parent = if parent_end == 0 { "/" } else { core::str::from_utf8(&bytes[..parent_end]).unwrap_or("/") };
                files_set_path(parent);
                files_set_page(0);
            }
            return true;
        }
        if x >= bounds.x + 72 && x < bounds.x + 180 {
            let mut parent_buffer = [0u8; 48];
            let parent = files_path_snapshot(&mut parent_buffer);
            let mut new_path = [0u8; 48];
            files_set_page(0);
            if let Some(path) = files_join_path(parent,"New Folder",&mut new_path) {
                match with_persistent_fs(|fs| fs.mkdir(path)) {
                    Ok(()) => files_set_status("Folder created: New Folder"),
                    Err(error) => files_set_status(error),
                }
            } else {
                files_set_status("Path is too long");
            }
            return true;
        }
        if x >= bounds.x + 184 && x < bounds.x + 284 {
            let mut parent_buffer = [0u8; 48];
            let parent = files_path_snapshot(&mut parent_buffer);
            let mut new_path = [0u8; 48];
            files_set_page(0);
            if let Some(path) = files_join_path(parent,"New File.txt",&mut new_path) {
                match with_persistent_fs(|fs| fs.touch(path)) {
                    Ok(()) => files_set_status("File ready: New File.txt"),
                    Err(error) => files_set_status(error),
                }
            } else {
                files_set_status("Path is too long");
            }
            return true;
        }
        if x >= bounds.x + 282 && x < bounds.x + 354 {
            let mut opened_buffer = [0u8; 48];
            let Some(opened) = files_open_file_snapshot(&mut opened_buffer) else {
                files_set_status("Open a file before editing");
                return true;
            };
            match files_edit_load(opened) {
                Ok(()) => files_set_status("Editor ready - Ctrl+S saves"),
                Err(error) => files_set_status(error),
            }
            return true;
        }
        if x >= bounds.x + 354 && x < bounds.x + 430 {
            let mut opened_buffer = [0u8; 48];
            let Some(opened) = files_open_file_snapshot(&mut opened_buffer) else {
                files_set_delete_armed(false);
                files_set_status("Open a file before deleting it");
                return true;
            };
            if !files_delete_armed() {
                files_set_delete_armed(true);
                files_set_status("Click DELETE again to confirm");
                return true;
            }
            match with_persistent_fs(|fs| fs.remove(opened)) {
                Ok(()) => {
                    files_clear_open_file();
                    files_set_editing(false);
                    files_set_delete_armed(false);
                    files_set_page(0);
                    files_set_status("File deleted");
                }
                Err(error) => {
                    files_set_delete_armed(false);
                    files_set_status(error);
                }
            }
            return true;
        }
        return false;
    }
    let row_start = toolbar_y + 76;
    let footer_y = row_start + 8 * 38 + 6;
    if y >= footer_y && y < footer_y + 28 {
        let mut count = 0usize;
        let mut parent_buffer = [0u8; 48];
        let parent = files_path_snapshot(&mut parent_buffer);
        let _ = with_persistent_fs(|fs| fs.list(parent, |_name,_directory,_size| count += 1));
        let pages = count.max(1).div_ceil(8);
        let page = files_page_snapshot().min(pages.saturating_sub(1));
        if x >= bounds.x + 24 && x < bounds.x + 82 && page > 0 {
            files_set_page(page - 1);
            files_set_status("Previous page");
            return true;
        }
        if x >= bounds.x + 82 && x < bounds.x + 140 && page + 1 < pages {
            files_set_page(page + 1);
            files_set_status("Next page");
            return true;
        }
        return false;
    }

    if y < row_start || y >= row_start + 8*38 { return false; }
    let selected_row = files_page_snapshot().saturating_mul(8) + ((y - row_start) / 38) as usize;
    let mut parent_buffer = [0u8; 48];
    let parent = files_path_snapshot(&mut parent_buffer);
    let mut item_index = 0usize;
    let mut selected_path = [0u8; 48];
    let mut selected_len = 0usize;
    let mut selected_directory = false;
    let _ = with_persistent_fs(|fs| fs.list(parent, |name,directory,_size| {
        if item_index == selected_row {
            if let Some(path) = files_join_path(parent,name,&mut selected_path) {
                selected_len = path.len();
                selected_directory = directory;
            }
        }
        item_index += 1;
    }));
    if selected_len == 0 { return false; }
    let selected = core::str::from_utf8(&selected_path[..selected_len]).unwrap_or("/");
    if selected_directory {
        files_set_page(0);
        files_set_path(selected);
        files_set_status("Folder opened");
    } else {
        files_set_open_file(selected);
        files_set_status("File preview opened");
    }
    true
}

fn desktop_render_all(state:&desktop::Desktop) {
    let palette=state.palette();
    desktop_render_theme(palette);
    let a=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
    let w=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
    let h=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
    let p=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
    display_draw_text(a,p,w,h,w.saturating_sub(320),13,
        if state.layout()==desktop::LayoutMode::Tiling{"TILING"}else{"FLOAT"},palette.accent);
    for i in 0..4u64 {
        let x=w.saturating_sub(220)+i*48;
        let hot=matches!(state.hovered(),Some(desktop::HoverTarget::Workspace(ws)) if ws as u64==i);
        let occupied=state.windows().iter().any(|win|win.workspace==i as u8);
        let active=i==state.workspace() as u64;
        display_fill_round_rect(a,p,w,h,x,7,34,24,5,
            if active||hot{palette.accent_surface}else{palette.surface});
        display_draw_text(a,p,w,h,x+13,15,match i{0=>"1",1=>"2",2=>"3",_=>"4"},
            if active{palette.accent}else{palette.text});
        if occupied {
            display_fill_round_rect(a,p,w,h,x+14,33,6,2,1,
                if active{palette.accent}else{palette.muted});
        }
    }
    // Dock geometry is shared with Desktop::hit_test: 66px slots, 42px icons.
    // Show running applications and the focused app instead of hard-coding
    // Terminal as permanently active in the wallpaper renderer.
    let dock_left=w/2-166;
    let dock_apps=[desktop::App::Terminal,desktop::App::Files,desktop::App::Browser,desktop::App::Settings,desktop::App::Monitor];
    for (slot,app) in dock_apps.iter().enumerate() {
        let running=state.windows().iter().any(|win|win.visible&&win.workspace==state.workspace()&&win.app==*app);
        let focused=state.windows().iter().any(|win|win.visible&&win.workspace==state.workspace()&&win.focused&&win.app==*app);
        let x=dock_left+24+slot as u64*66;
        if focused {
            display_fill_round_rect(a,p,w,h,x,h.saturating_sub(63),42,39,13,palette.accent_surface);
        }
        display_fill_round_rect(a,p,w,h,x+18,h.saturating_sub(22),6,2,1,
            if running{palette.accent}else{palette.muted});
    }
    match state.hovered() {
        Some(desktop::HoverTarget::LauncherButton)=>{
            display_fill_round_rect(a,p,w,h,18,h.saturating_sub(68),58,46,12,palette.accent_surface);
        }
        Some(desktop::HoverTarget::Dock(app))=>{
            let slot=app as u8 as u64-1;
            let dock_left=w/2-166;
            display_fill_round_rect(a,p,w,h,dock_left+24+slot*66,h-63,42,39,13,palette.accent_surface);
        }
        _=>{}
    }
    for win in state.windows() {
        if !win.visible || win.workspace!=state.workspace(){continue;}
        let r=win.bounds;
        display_fill_round_rect(a,p,w,h,r.x+6,r.y+8,r.width,r.height,12,palette.shadow);
        let active_surface=if win.focused{palette.surface}else{palette.surface_alt};
        let active_title=if win.focused{palette.titlebar}else{palette.surface_alt};
        display_fill_round_rect(a,p,w,h,r.x,r.y,r.width,r.height,12,active_surface);
        display_fill_round_rect(a,p,w,h,r.x,r.y,r.width,desktop::TITLE_HEIGHT+10,12,active_title);
        display_fill_rect(a,p,w,h,r.x,r.y+desktop::TITLE_HEIGHT,r.width,8,active_surface);
        display_fill_rect(a,p,w,h,r.x,r.y,3,r.height,if win.focused||state.hovered()==Some(desktop::HoverTarget::Window(win.app)){palette.accent}else{palette.border});
        if win.focused {
            display_fill_round_rect(a,p,w,h,r.x+14,r.y+2,r.width.saturating_sub(28),2,1,palette.accent);
        }
        display_draw_text(a,p,w,h,r.x+18,r.y+13,win.app.title(),palette.text);
        let hot_min=state.hovered()==Some(desktop::HoverTarget::WindowMinimize(win.app));
        let hot_max=state.hovered()==Some(desktop::HoverTarget::WindowMaximize(win.app));
        let hot_close=state.hovered()==Some(desktop::HoverTarget::WindowClose(win.app));
        display_fill_round_rect(a,p,w,h,r.x+r.width-96,r.y+7,20,20,5,if hot_min{palette.accent_surface}else{0x007e_9bb8});
        display_fill_round_rect(a,p,w,h,r.x+r.width-70,r.y+7,20,20,5,if hot_max{palette.accent_surface}else{0x007e_9bb8});
        display_fill_round_rect(a,p,w,h,r.x+r.width-40,r.y+7,22,20,5,if hot_close{0x00d5_5367}else{0x00b4_4657});
        display_draw_text(a,p,w,h,r.x+r.width-92,r.y+12,"-",0x000b_1220);
        display_draw_text(a,p,w,h,r.x+r.width-66,r.y+12,"+",0x000b_1220);
        display_draw_text(a,p,w,h,r.x+r.width-32,r.y+10,"X",0x00ffffff);
        display_fill_rect(a,p,w,h,r.x+r.width-18,r.y+r.height-18,3,3,0x008b_a3ba);
        display_fill_rect(a,p,w,h,r.x+r.width-14,r.y+r.height-14,3,3,0x008b_a3ba);
        display_fill_rect(a,p,w,h,r.x+r.width-10,r.y+r.height-10,3,3,0x008b_a3ba);
        display_draw_text(a,p,w,h,r.x+24,r.y+58,win.app.description(),palette.text);
        match win.app {
            desktop::App::Terminal=>{
                display_fill_rect(a,p,w,h,r.x+18,r.y+92,r.width-36,r.height-112,0x0008_101a);
                display_draw_text(a,p,w,h,r.x+34,r.y+116,"SATANX KERNEL CONSOLE",palette.accent);
                display_draw_text(a,p,w,h,r.x+34,r.y+148,"SERIAL COMMANDS: USE THE CODESPACE TERMINAL",palette.text);
                display_draw_text(a,p,w,h,r.x+34,r.y+180,"NATIVE GRAPHICAL TTY IS STILL IN DEVELOPMENT",0x008b_a3ba);
            }
            desktop::App::Files=>{
                desktop_render_files(a,p,w,h,r,palette);
            }
            desktop::App::Browser=>{
                display_fill_rect(a,p,w,h,r.x+18,r.y+92,r.width-36,34,palette.surface_alt);
                display_draw_text(a,p,w,h,r.x+32,r.y+104,"https://start.satanx",palette.text);
                display_draw_text(a,p,w,h,r.x+34,r.y+164,"WELCOME TO SATANX WEB",palette.accent);
                display_draw_text(a,p,w,h,r.x+34,r.y+198,"NETWORK STACK AND HTML ENGINE NOT CONNECTED",0x008b_a3ba);
            }
            desktop::App::Settings=>{
                for row in 0..4u64 {
                    let yy=r.y+100+row*54;
                    let active=match row{0=>state.theme()==desktop::ThemeId::Midnight,1=>state.theme()==desktop::ThemeId::Nord,2=>state.theme()==desktop::ThemeId::Light,_=>false};
                    display_fill_round_rect(a,p,w,h,r.x+24,yy,r.width-48,42,8,if active{palette.accent_surface}else{palette.surface_alt});
                    let label=match row{
                        0=>"THEME: MIDNIGHT",1=>"THEME: NORD",2=>"THEME: LIGHT",
                        _=>if state.layout()==desktop::LayoutMode::Tiling{"LAYOUT: TILING"}else{"LAYOUT: FLOATING"}
                    };
                    display_draw_text(a,p,w,h,r.x+40,yy+15,label,if active{palette.accent}else{palette.text});
                }
            }
            desktop::App::Monitor=>{
                for i in 0..5u64 {
                    let yy=r.y+116+i*46;
                    display_draw_text(a,p,w,h,r.x+30,yy,match i{0=>"CPU - TELEMETRY PENDING",1=>"MEMORY - ALLOCATOR METRICS",2=>"GPU - SOFTWARE FALLBACK",3=>"DISK - DEVICE DISCOVERY",_=>"NETWORK - DRIVER PENDING"},palette.text);
                    display_fill_rect(a,p,w,h,r.x+390,yy-2,220,12,0x002d_435c);
                    display_fill_rect(a,p,w,h,r.x+390,yy-2,if i==2{34}else{4},12,palette.accent);
                }
            }
        }
    }
    // Running-app indicators are derived from the real window list, not hard-coded.
    for app in [desktop::App::Terminal,desktop::App::Files,desktop::App::Browser,desktop::App::Settings,desktop::App::Monitor] {
        let running=state.windows().iter().any(|win|win.app==app&&win.workspace==state.workspace());
        if running {
            let slot=app as u8 as u64-1;
            let dock_x=w/2-190;
            display_fill_round_rect(a,p,w,h,dock_x+36+slot*66,h-21,18,3,2,
                if state.focused_index().is_some_and(|index|state.windows()[index].app==app){palette.accent}else{palette.muted});
        }
    }
    // Taskbar entries also restore minimized windows.
    let mut task_x=w/2-220;
    for win in state.windows() {
        if win.workspace!=state.workspace(){continue;}
        if state.hovered()==Some(desktop::HoverTarget::Taskbar(win.app)) {
            display_fill_round_rect(a,p,w,h,task_x,h-25,44,12,5,palette.accent_surface);
        }
        display_fill_rect(a,p,w,h,task_x,h-20,44,3,if win.visible{palette.accent}else{palette.border});
        task_x=task_x.saturating_add(48);
    }
    if state.launcher_open() {
        let py=h.saturating_sub(360);
        display_fill_round_rect(a,p,w,h,24,py+6,300,350,14,palette.shadow);
        display_blend_round_rect(a,p,w,h,18,py,300,350,14,palette.surface,238);
        display_fill_round_rect(a,p,w,h,18,py,300,42,12,palette.titlebar);
        display_fill_rect(a,p,w,h,18,py+30,300,12,palette.titlebar);
        display_draw_text(a,p,w,h,34,py+14,"APPLICATIONS",palette.accent);
        let search_hot=state.hovered()==Some(desktop::HoverTarget::LauncherSearch);
        display_fill_round_rect(a,p,w,h,30,py+48,276,34,8,if search_hot{palette.accent_surface}else{palette.surface_alt});
        let query=if state.launcher_query().is_empty(){"SEARCH APPS..."}else{state.launcher_query()};
        display_draw_text(a,p,w,h,42,py+58,query,palette.muted);
        let (apps,count)=state.launcher_matches();
        for i in 0..count {
            let app=apps[i];
            let yy=py+92+i as u64*46;
            let hot=state.hovered()==Some(desktop::HoverTarget::LauncherItem(app));
            let selected=i==state.launcher_selection();
            display_fill_round_rect(a,p,w,h,30,yy,276,40,8,if hot||selected{palette.accent_surface}else{palette.surface_alt});
            desktop_draw_app_icon(a,p,w,h,40,yy+8,24,app as u8-1,palette.accent);
            display_draw_text(a,p,w,h,76,yy+13,app.title(),palette.text);
        }
    }
    if state.quick_settings_open() {
        display_fill_round_rect(a,p,w,h,22,56,296,276,15,palette.shadow);
        display_blend_round_rect(a,p,w,h,18,52,296,276,15,palette.surface,246);
        display_fill_round_rect(a,p,w,h,18,52,296,38,12,palette.titlebar);
        display_fill_rect(a,p,w,h,18,78,296,12,palette.titlebar);
        display_draw_text(a,p,w,h,34,66,"QUICK SETTINGS",palette.accent);
        let labels=[
            match state.theme(){desktop::ThemeId::Midnight=>"THEME / MIDNIGHT",desktop::ThemeId::Nord=>"THEME / NORD",desktop::ThemeId::Light=>"THEME / LIGHT"},
            if state.layout()==desktop::LayoutMode::Tiling{"WINDOWS / TILING"}else{"WINDOWS / FLOATING"},
            "OPEN SYSTEM SETTINGS","OPEN SYSTEM MONITOR","OPEN APP LAUNCHER",
            "MINIMIZE ALL WINDOWS",
        ];
        for row in 0..6u64 {
            let yy=94+row*38;
            let hot=state.hovered()==Some(desktop::HoverTarget::QuickSettingsItem(row as u8));
            let selected=state.quick_settings_selection()==row as u8;
            display_fill_round_rect(a,p,w,h,30,yy,272,32,8,if hot||selected{palette.accent_surface}else{palette.surface_alt});
            display_draw_text(a,p,w,h,44,yy+11,labels[row as usize],if hot||selected{palette.accent}else{palette.text});
            let indicator=match row {
                0=>palette.accent,
                1=>palette.muted,
                5=>palette.accent,
                _=>palette.border,
            };
            display_fill_round_rect(a,p,w,h,278,yy+12,8,8,4,indicator);
        }
    }
    if let Some((mx,my))=state.context_menu() {
        display_fill_round_rect(a,p,w,h,mx+5,my+7,208,254,13,palette.shadow);
        display_blend_round_rect(a,p,w,h,mx,my,208,254,13,palette.surface,246);
        display_fill_round_rect(a,p,w,h,mx,my,208,34,12,palette.titlebar);
        display_fill_rect(a,p,w,h,mx,my+24,208,10,palette.titlebar);
        display_draw_text(a,p,w,h,mx+12,my+12,"QUICK ACTIONS",palette.accent);
        let labels=["OPEN TERMINAL","OPEN FILES","OPEN BROWSER","OPEN SETTINGS","SYSTEM MONITOR","TOGGLE LAYOUT"];
        for row in 0..6u64 {
            let yy=my+38+row*34;
            let hot=state.hovered()==Some(desktop::HoverTarget::ContextMenuItem(row as u8));
            let selected=state.context_menu_selection()==row as u8;
            display_fill_round_rect(a,p,w,h,mx+8,yy,192,30,7,
                if hot||selected{palette.accent_surface}else{palette.surface_alt});
            display_draw_text(a,p,w,h,mx+18,yy+11,labels[row as usize],
                if hot||selected{palette.accent}else{palette.text});
        }
    }
    present_framebuffer();
}

fn desktop_mouse_click(x:u64,y:u64,w:u64,h:u64,panel:&mut u8) {
    if *panel!=0 {
        let left=w/2-230; let top=h/2-150;
        if x>=left+410 && x<=left+452 && y>=top && y<=top+42 {
            *panel=0;
            desktop_render();
        }
        return;
    }
    if x<=80 && y>=h.saturating_sub(88) {*panel=1;}
    else if y>=h.saturating_sub(70) && x>=w/2-155 && x<=w/2+155 {
        *panel=(((x-(w/2-155))/58).min(4)+2) as u8;
    } else if x<=82 && y>=76 && y<=370 {
        *panel=(((y-76)/60).min(4)+2) as u8;
    }
    if *panel!=0 { desktop_panel_render(*panel); }
}

fn desktop_loop() -> ! {
    let mut page = 0u8;
    desktop_render();
    serial_write("\nSATANX-OS graphical shell loaded. Keyboard: T=terminal, S=settings, H=home.\n");
    loop {
        if let Some(key) = keyboard::poll_char() {
            match key.to_ascii_lowercase() {
                b'h' => { page=0; desktop_render(); }
                b't' => {
                    page=1;
                    let address=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
                    let width=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
                    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
                    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
                    display_fill_rect(address,pitch,width,height,0,38,width,height.saturating_sub(52),0x000b_1220);
                    display_fill_rect(address,pitch,width,height,70,70,width.saturating_sub(140),height.saturating_sub(140),0x0018_2639);
                    display_fill_rect(address,pitch,width,height,70,70,width.saturating_sub(140),34,0x0022_344b);
                    display_draw_text(address,pitch,width,height,90,83,"SATANX TERMINAL",0x0039_d5ff);
                    display_draw_text(address,pitch,width,height,90,132,"SERIAL SHELL IS ACTIVE IN THE CODESPACE TERMINAL.",0x00e6_edf3);
                    display_draw_text(address,pitch,width,height,90,162,"TYPE COMMANDS IN THE VM LAUNCHER TERMINAL.",0x00a9_bbd0);
                    display_draw_text(address,pitch,width,height,90,212,"PRESS H TO RETURN TO DESKTOP.",0x0039_d5ff);
                }
                b's' => {
                    page=2;
                    let address=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_ADDRESS))};
                    let width=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH))};
                    let height=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT))};
                    let pitch=unsafe{read_volatile(core::ptr::addr_of!(DISPLAY_PITCH))};
                    display_fill_rect(address,pitch,width,height,0,38,width,height.saturating_sub(52),0x000b_1220);
                    display_fill_rect(address,pitch,width,height,90,70,width.saturating_sub(180),height.saturating_sub(140),0x0018_2639);
                    display_fill_rect(address,pitch,width,height,90,70,width.saturating_sub(180),34,0x0022_344b);
                    display_draw_text(address,pitch,width,height,110,83,"SYSTEM SETTINGS",0x0039_d5ff);
                    display_draw_text(address,pitch,width,height,112,132,"DISPLAY     FRAMEBUFFER / 32-BIT",0x00e6_edf3);
                    display_draw_text(address,pitch,width,height,112,162,"GRAPHICS    SOFTWARE FALLBACK",0x00e6_edf3);
                    display_draw_text(address,pitch,width,height,112,192,"MEMORY      512 MIB GUEST CONFIG",0x00e6_edf3);
                    display_draw_text(address,pitch,width,height,112,222,"INPUT       PS/2 KEYBOARD",0x00e6_edf3);
                    display_draw_text(address,pitch,width,height,112,272,"PRESS H TO RETURN TO DESKTOP.",0x0039_d5ff);
                }
                _ => { let _=page; }
            }
        } else { core::hint::spin_loop(); }
    }
}

fn print_help() {
    serial_write("Commands:\n");
    serial_write("  help          Show this help\n");
    serial_write("  clear         Clear the terminal\n");
    serial_write("  echo TEXT     Print TEXT\n");
    serial_write("  uname         Show kernel/platform information\n");
    serial_write("  version       Show OS version\n");
    serial_write("  mem           Show boot memory-map summary\n");
    serial_write("  frames        Show physical frame allocator statistics\n");
    serial_write("  palloc        Allocate and clear one physical frame\n");
    serial_write("  freetest      Verify physical frame release and reuse\n");
    serial_write("  hhdm          Show higher-half direct-map status\n");
    serial_write("  heap          Show early kernel heap usage\n");
    serial_write("  pci           Enumerate PCI devices\n");
    serial_write("  gfxdemo       Draw a software framebuffer demo\n");
    serial_write("  timer         Show PIT tick count and uptime\n");
    serial_write("  int3          Trigger a recoverable breakpoint test\n");
    serial_write("  pfault        Trigger a fatal page-fault diagnostic test\n");
    serial_write("  pwd           Print current directory\n");
    serial_write("  cd PATH       Change directory\n");
    serial_write("  ls [PATH]     List directory entries\n");
    serial_write("  mkdir PATH    Create directory\n");
    serial_write("  touch PATH    Create file\n");
    serial_write("  cat PATH      Read file\n");
    serial_write("  write PATH TEXT  Write file\n");
    serial_write("  rm PATH       Remove empty file/directory\n");
    serial_write("  fsformat      Format the dedicated blank SXFS disk (destructive)\n");
    serial_write("  fsinfo        Show persistent filesystem capacity\n");
    serial_write("  fsls [PATH]   List persistent directory entries\n");
    serial_write("  fsmkdir PATH  Create persistent directory\n");
    serial_write("  fstouch PATH  Create persistent file\n");
    serial_write("  fswrite PATH TEXT  Write persistent file\n");
    serial_write("  fscat PATH    Read persistent file (up to 512 bytes)\n");
    serial_write("  fsrm PATH     Remove persistent file or empty directory\n");
    serial_write("  run demo      Execute built-in demo\n");
    serial_write("  exit          Explain shell status\n");
}
fn execute_demo() {
    serial_write("[demo] SATANX-OS command runtime is executing.\n");
    let left = 19u64;
    let right = 23u64;
    serial_write("[demo] 19 + 23 = ");
    serial_write_u64(left + right);
    serial_write("\n[demo] program finished successfully.\n");
}
fn execute_command(line: &str, cwd: &mut [u8; 96], cwd_len: &mut usize) {
    let command = line.trim();
    if command.is_empty() { return; }
    let (name, argument) = match command.split_once(' ') {
        Some((name, rest)) => (name, rest.trim_start()),
        None => (command, ""),
    };
    let current = core::str::from_utf8(&cwd[..*cwd_len]).unwrap_or("/");
    match name {
        "help" | "?" => print_help(),
        "clear" => { desktop_render(); unsafe { write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_X), 90); write_volatile(core::ptr::addr_of_mut!(DISPLAY_CURSOR_Y), DISPLAY_HEIGHT.saturating_sub(118)); } },
        "echo" => { serial_write(argument); serial_write("\n"); }
        "uname" => serial_write("SATANX-OS x86_64 freestanding-kernel\n"),
        "version" => serial_write("SATANX-OS 0.1.0 (development)\n"),
        "mem" => report_memory_map(),
        "frames" => print_frame_allocator_stats(),
        "palloc" => allocate_physical_frame_command(),
        "freetest" => test_frame_reclaim_command(),
        "hhdm" => report_hhdm(),
        "heap" => report_heap(),
        "vmem" => {
            serial_write("Active CR3 page-table root: ");
            serial_write_hex(paging::active_root());
            serial_write("\n");
            let hhdm = unsafe { core::ptr::addr_of!(HHDM_OFFSET).read_volatile() };
            if hhdm != 0 {
                match unsafe { paging::translate(hhdm, hhdm.wrapping_add(paging::active_root())) } {
                    Ok(Some(_)) => serial_write("HHDM page-table walk: mapped\n"),
                    Ok(None) => serial_write("HHDM page-table walk: not mapped\n"),
                    Err(error) => { serial_write("Page-table walk failed: "); serial_write(error); serial_write("\n"); }
                }
            } else { serial_write("HHDM unavailable\n"); }
        },
        "schedtest" => run_scheduler_self_test(),
        "vmtest" => run_virtual_memory_self_test(),
        "heaptest" => run_heap_self_test(),
        "pci" => run_pci_enumeration(),
        "disk" => report_storage(),
        "gpt" => report_gpt(),
        "fsformat" => {
            let disk = unsafe { (&mut *core::ptr::addr_of_mut!(FILESYSTEM_DISK)).as_mut() };
            match disk {
                Some(device) => match persistent_fs::PersistentFs::format(device) {
                    Ok(fs) => { serial_write("SXFS format: PASS; capacity="); serial_write_u64(fs.capacity_bytes()); serial_write(" bytes\n"); }
                    Err(error) => { serial_write("SXFS format failed: "); serial_write(error); serial_write("\n"); }
                },
                None => serial_write("SXFS: dedicated filesystem disk is unavailable\n"),
            }
        },
        "fsinfo" => match with_persistent_fs(|fs| {
            serial_write("SXFS: mounted; capacity=");
            serial_write_u64(fs.capacity_bytes());
            serial_write(" bytes used-blocks=");
            serial_write_u64(fs.used_blocks() as u64);
            serial_write("\n");
            Ok(())
        }) { Ok(()) => {}, Err(error) => { serial_write("fsinfo: "); serial_write(error); serial_write("\n"); } },
        "fsmkdir" | "fstouch" | "fsrm" => {
            if argument.is_empty() { serial_write("path required\n"); return; }
            let mut path = [0u8; 96];
            match normalize_fs_path(argument, current, &mut path) {
                Ok(path) => {
                    let result = with_persistent_fs(|fs| match name {
                        "fsmkdir" => fs.mkdir(path),
                        "fstouch" => fs.touch(path),
                        _ => fs.remove(path),
                    });
                    match result { Ok(()) => serial_write("SXFS: operation complete\n"), Err(error) => { serial_write(name); serial_write(": "); serial_write(error); serial_write("\n"); } }
                }
                Err(error) => { serial_write("SXFS path: "); serial_write(error); serial_write("\n"); }
            }
        },
        "fswrite" => match argument.split_once(' ') {
            Some((file, contents)) => {
                let mut path = [0u8; 96];
                match normalize_fs_path(file, current, &mut path) {
                    Ok(path) => match with_persistent_fs(|fs| fs.write_file(path, contents.as_bytes())) {
                        Ok(()) => serial_write("SXFS: written\n"),
                        Err(error) => { serial_write("fswrite: "); serial_write(error); serial_write("\n"); }
                    },
                    Err(error) => { serial_write("fswrite: "); serial_write(error); serial_write("\n"); }
                }
            }
            None => serial_write("usage: fswrite PATH TEXT\n"),
        },
        "fscat" => {
            if argument.is_empty() { serial_write("usage: fscat PATH\n"); return; }
            let mut path = [0u8; 96];
            let mut data = [0u8; 512];
            match normalize_fs_path(argument, current, &mut path) {
                Ok(path) => match with_persistent_fs(|fs| fs.read_file(path, &mut data)) {
                    Ok(size) => { for byte in &data[..size] { serial_write_byte(*byte); } serial_write("\n"); }
                    Err(error) => { serial_write("fscat: "); serial_write(error); serial_write("\n"); }
                },
                Err(error) => { serial_write("fscat: "); serial_write(error); serial_write("\n"); }
            }
        },
        "fsls" => {
            let mut path = [0u8; 96];
            match normalize_fs_path(if argument.is_empty() { "." } else { argument }, current, &mut path) {
                Ok(path) => match with_persistent_fs(|fs| fs.list(path, |entry, directory, size| {
                    serial_write(entry);
                    if directory { serial_write("/"); } else { serial_write(" ("); serial_write_u64(size as u64); serial_write(" bytes)"); }
                    serial_write("  ");
                })) {
                    Ok(()) => serial_write("\n"),
                    Err(error) => { serial_write("fsls: "); serial_write(error); serial_write("\n"); }
                },
                Err(error) => { serial_write("fsls: "); serial_write(error); serial_write("\n"); }
            }
        },
        "diskread" => match argument.parse::<u64>() { Ok(lba) => read_storage_sector(lba), Err(_) => serial_write("usage: diskread LBA\n") },
        "settings-test" => run_settings_storage_test(),
        "gfxdemo" => run_software_graphics_demo(),
        "timer" => {
            serial_write("PIT ticks: ");
            serial_write_u64(timer::ticks());
            serial_write(" uptime-ms: ");
            serial_write_u64(timer::uptime_millis());
            serial_write("\n");
        },
        "int3" => unsafe { asm!("int3", options(nomem, nostack)); },
        "pfault" => {
            let value: u64;
            unsafe {
                asm!(
                    "mov {value}, qword ptr [{address}]",
                    value = out(reg) value,
                    address = in(reg) 0x4000_0000_0000usize,
                    options(nostack, readonly)
                );
            }
            let _ = core::hint::black_box(value);
            serial_write("Page-fault test unexpectedly returned\n");
        },
        "pwd" => { serial_write(current); serial_write("\n"); }
        "cd" => {
            let mut path = [0u8; 96];
            match ramfs::normalize(if argument.is_empty() { "/" } else { argument }, current, &mut path) {
                Ok(p) if ramfs::exists(p) && ramfs::is_dir(p) => {
                    *cwd_len = p.len(); cwd[..*cwd_len].copy_from_slice(p.as_bytes());
                }
                Ok(_) => serial_write("cd: directory not found\n"),
                Err(e) => { serial_write("cd: "); serial_write(e); serial_write("\n"); }
            }
        }
        "ls" => {
            let mut path = [0u8; 96];
            match ramfs::normalize(if argument.is_empty() { "." } else { argument }, current, &mut path) {
                Ok(p) => match ramfs::list(p, |entry, directory| {
                    serial_write(entry); if directory { serial_write("/"); } serial_write("  ");
                }) {
                    Ok(()) => serial_write("\n"),
                    Err(e) => { serial_write("ls: "); serial_write(e); serial_write("\n"); }
                },
                Err(e) => { serial_write("ls: "); serial_write(e); serial_write("\n"); }
            }
        }
        "mkdir" | "touch" | "rm" => {
            if argument.is_empty() { serial_write("path required\n"); return; }
            let mut path = [0u8; 96];
            match ramfs::normalize(argument, current, &mut path) {
                Ok(p) => {
                    let result = match name {
                        "mkdir" => ramfs::mkdir(p),
                        "touch" => ramfs::touch(p),
                        _ => ramfs::remove(p),
                    };
                    if let Err(e) = result { serial_write(name); serial_write(": "); serial_write(e); serial_write("\n"); }
                }
                Err(e) => { serial_write("path: "); serial_write(e); serial_write("\n"); }
            }
        }
        "cat" => {
            if argument.is_empty() { serial_write("usage: cat PATH\n"); return; }
            let mut path = [0u8; 96];
            let mut data = [0u8; 512];
            match ramfs::normalize(argument, current, &mut path) {
                Ok(p) => match ramfs::read(p, &mut data) {
                    Ok(n) => { for byte in &data[..n] { serial_write_byte(*byte); } serial_write("\n"); }
                    Err(e) => { serial_write("cat: "); serial_write(e); serial_write("\n"); }
                },
                Err(e) => { serial_write("cat: "); serial_write(e); serial_write("\n"); }
            }
        }
        "write" => match argument.split_once(' ') {
            Some((file, contents)) => {
                let mut path = [0u8; 96];
                match ramfs::normalize(file, current, &mut path) {
                    Ok(p) => match ramfs::write(p, contents.as_bytes()) {
                        Ok(()) => serial_write("written\n"),
                        Err(e) => { serial_write("write: "); serial_write(e); serial_write("\n"); }
                    },
                    Err(e) => { serial_write("write: "); serial_write(e); serial_write("\n"); }
                }
            }
            None => serial_write("usage: write PATH TEXT\n"),
        },
        "run" if argument == "demo" => execute_demo(),
        "run" if argument.is_empty() => serial_write("Usage: run demo\n"),
        "run" => serial_write("Program not found. Try: run demo\n"),
        "exit" => serial_write("The kernel shell is the system console and cannot exit yet.\n"),
        _ => {
            serial_write("Unknown command: "); serial_write(name);
            serial_write("\nType 'help' to list commands.\n");
        }
    }
}






fn run_software_graphics_demo(){
 let response_ptr=unsafe{read_volatile(addr_of!(FRAMEBUFFER_REQUEST.response))};
 if response_ptr.is_null(){serial_write("Software renderer: no framebuffer\n");return;}
 let response=unsafe{&*response_ptr};
 if response.framebuffer_count==0||response.framebuffers.is_null(){serial_write("Software renderer: no display\n");return;}
 let fb_ptr=unsafe{read_volatile(response.framebuffers)};
 if fb_ptr.is_null(){serial_write("Software renderer: invalid framebuffer\n");return;}
 let fb=unsafe{&*fb_ptr};
 if fb.address.is_null()||fb.bpp!=32||fb.memory_model!=1||fb.pitch%4!=0||fb.pitch<fb.width.saturating_mul(4){
  serial_write("Software renderer: unsupported framebuffer format\n");return;
 }
 let Ok(width)=u32::try_from(fb.width) else{serial_write("Software renderer: width out of range\n");return;};
 let Ok(height)=u32::try_from(fb.height) else{serial_write("Software renderer: height out of range\n");return;};
 let Ok(stride)=u32::try_from(fb.pitch/4) else{serial_write("Software renderer: stride out of range\n");return;};
 let Some(pixel_count)=(fb.pitch/4).checked_mul(fb.height).and_then(|n|usize::try_from(n).ok()) else{
  serial_write("Software renderer: framebuffer size overflow\n");return;
 };
 if pixel_count>isize::MAX as usize/core::mem::size_of::<u32>(){serial_write("Software renderer: framebuffer exceeds addressable slice size\n");return;}
 let pixels=unsafe{core::slice::from_raw_parts_mut(fb.address.cast::<u32>(),pixel_count)};
 match vgpu::SoftwareSurface::new(pixels,width,height,stride){
  Ok(mut surface)=>{
   surface.clear(0xff101827);
   surface.fill_rect(0,0,width,8,0xff39d5ff);
   surface.fill_rect(24,24,width.saturating_sub(48).min(420),height.saturating_sub(48).min(180),0xff202c42);
   surface.fill_rect(40,40,width.saturating_sub(80).min(180),12,0xff39d5ff);
   surface.fill_rect(40,64,width.saturating_sub(80).min(260),8,0xff6b7c99);
   surface.fill_rect(40,84,width.saturating_sub(80).min(220),8,0xff6b7c99);
   serial_write("Software renderer: framebuffer scene drawn (2D fallback)\n");
  },
  Err(_)=>serial_write("Software renderer: framebuffer bounds rejected\n"),
 }
}

fn run_pci_enumeration(){
 let mut total=0u64;let mut displayed=0u64;
 pci::enumerate(|device|{
  total=total.saturating_add(1);
  if displayed<64{
   serial_write("PCI ");serial_write_u64(device.bus as u64);serial_write(":");
   serial_write_u64(device.slot as u64);serial_write(".");serial_write_u64(device.function as u64);
   serial_write(" vendor=");serial_write_hex(device.vendor_id as u64);
   serial_write(" device=");serial_write_hex(device.device_id as u64);
   serial_write(" class=");serial_write_hex(device.class_code as u64);
   serial_write(":");serial_write_hex(device.subclass as u64);
   if let Some(adapter)=device.graphics_adapter(){
    serial_write(" [graphics:");
    serial_write(match adapter{
     pci::GraphicsAdapter::VirtioGpu=>"virtio-gpu",
     pci::GraphicsAdapter::VmwareSvga=>"vmware-svga",
     pci::GraphicsAdapter::VirtualBoxVmsvga=>"virtualbox-vmsvga",
     pci::GraphicsAdapter::QemuStandardVga=>"qemu-vga",
     pci::GraphicsAdapter::Qxl=>"qxl",
     pci::GraphicsAdapter::OtherDisplay=>"other",
    });
    serial_write("]");
   }
   serial_write("\n");displayed+=1;
  }
 });
 serial_write("PCI enumeration complete: devices=");serial_write_u64(total);
 serial_write(" displayed=");serial_write_u64(displayed);serial_write("\n");
}

fn run_heap_self_test(){
 use core::alloc::{GlobalAlloc,Layout};
 let baseline=heap::ALLOCATOR.used();
 let a=Layout::from_size_align(128,16).unwrap();
 let b=Layout::from_size_align(256,64).unwrap();
 let first=unsafe{GlobalAlloc::alloc(&heap::ALLOCATOR,a)};
 let second=unsafe{GlobalAlloc::alloc(&heap::ALLOCATOR,b)};
 if first.is_null()||second.is_null(){
  if !first.is_null(){unsafe{GlobalAlloc::dealloc(&heap::ALLOCATOR,first,a);}}
  if !second.is_null(){unsafe{GlobalAlloc::dealloc(&heap::ALLOCATOR,second,b);}}
  serial_write("Heap test: FAIL (allocation failed)\n");return;
 }
 unsafe{
  core::ptr::write_volatile(first,0xa5);
  core::ptr::write_volatile(second,0x5a);
 }
 let valid=(first as usize)%16==0&&(second as usize)%64==0
  &&unsafe{core::ptr::read_volatile(first)}==0xa5
  &&unsafe{core::ptr::read_volatile(second)}==0x5a;
 unsafe{GlobalAlloc::dealloc(&heap::ALLOCATOR,first,a);GlobalAlloc::dealloc(&heap::ALLOCATOR,second,b);}
 let reclaimed=heap::ALLOCATOR.used()==baseline;
 if valid&&reclaimed{serial_write("Heap test: PASS (alignment, allocation, data, free, coalesce)\n");}
 else{serial_write("Heap test: FAIL (alignment, data integrity, or reclamation)\n");}
}

fn run_virtual_memory_self_test(){
 const TEST_VA:u64=0x0000_5000_0000_0000;
 let hhdm=unsafe{core::ptr::addr_of!(HHDM_OFFSET).read_volatile()};
 if hhdm==0{serial_write("VM test: HHDM unavailable\n");return;}
 let mut allocator=FRAME_ALLOCATOR.lock();
 match unsafe{paging::translate(hhdm,TEST_VA)}{
  Ok(None)=>{},
  Ok(Some(_))=>{serial_write("VM test: test virtual address already mapped\n");return;},
  Err(e)=>{serial_write("VM test: initial walk failed: ");serial_write(e);serial_write("\n");return;}
 }
 let Some(frame)=allocator.allocate_frame() else{serial_write("VM test: no data frame available\n");return;};
 if let Err(e)=unsafe{memory::zero_frame(hhdm,frame)}{
  let _=allocator.release_frame(frame);serial_write("VM test: frame clear failed: ");serial_write(e);serial_write("\n");return;
 }
 if let Err(e)=unsafe{paging::map_page(hhdm,&mut allocator,TEST_VA,frame,paging::PageFlags::KERNEL_DATA)}{
  let _=allocator.release_frame(frame);serial_write("VM test: map failed: ");serial_write(e);serial_write("\n");return;
 }
 let marker=0x5341_5441_4e58_564du64;
 unsafe{core::ptr::write_volatile(TEST_VA as *mut u64,marker);}
 let observed=unsafe{core::ptr::read_volatile(TEST_VA as *const u64)};
 let translated=unsafe{paging::translate(hhdm,TEST_VA)};
 let unmapped=unsafe{paging::unmap_page(hhdm,TEST_VA)};
 let clean=matches!(translated,Ok(Some(p)) if p==frame)&&observed==marker&&matches!(unmapped,Ok(Some(p)) if p==frame);
 let released=allocator.release_frame(frame).is_ok();
 match unsafe{paging::translate(hhdm,TEST_VA)}{
  Ok(None) if clean&&released=>serial_write("VM test: PASS (map, write, translate, unmap, reclaim)\n"),
  Ok(None)=>serial_write("VM test: FAIL (mapping verification or frame reclaim)\n"),
  _=>serial_write("VM test: FAIL (virtual address remained mapped)\n"),
 }
}

fn scheduler_demo_task(state:&mut [u8; scheduler::TASK_STATE_BYTES])->scheduler::TaskStep{
 state[0]=state[0].saturating_add(1);
 serial_write("[sched] task quantum ");serial_write_u64(state[0] as u64);serial_write("\n");
 if state[0]>=3{scheduler::TaskStep::Complete}else{scheduler::TaskStep::Yield}
}
fn run_scheduler_self_test(){
 let state=[0u8;scheduler::TASK_STATE_BYTES];
 match scheduler::spawn(scheduler_demo_task,state){
  Ok(id)=>{
   serial_write("Scheduler: spawned task ");serial_write_u64(id as u64);serial_write("\n");
   let ran=scheduler::run_until_idle(16);let stats=scheduler::stats();
   serial_write("Scheduler: quanta=");serial_write_u64(ran as u64);
   serial_write(" dispatches=");serial_write_u64(stats.dispatches);
   serial_write(" completed=");serial_write_u64(stats.completed);
   serial_write(" ready=");serial_write_u64(stats.ready as u64);serial_write("\n");
  }
  Err(error)=>{serial_write("Scheduler: spawn failed: ");serial_write(error);serial_write("\n");}
 }
}

fn terminal_loop() -> ! {
    let mut line = [0u8; LINE_CAPACITY];
    let mut length = 0usize;
    let mut cwd = [0u8; 96]; cwd[0] = 47; let mut cwd_len = 1usize;
    let mut desktop_state = desktop::Desktop::new(
        unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH)) },
        unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT)) },
    );
    let mut last_saved_settings = desktop::DesktopSettings::defaults();
    if let Some(settings) = load_desktop_settings() {
        let _ = desktop_state.apply_settings(settings);
        last_saved_settings = settings;
    }
    cursor_hide();
    desktop_render_all(&desktop_state);
    cursor_draw();
    let mut last_clock_second=timer::ticks()/timer::TICK_HZ;
    serial_write("\nSATANX-OS terminal 0.1.0\nType 'help' for commands.\n");
    serial_write("satanx> ");
    loop {
        let clock_second=timer::ticks()/timer::TICK_HZ;
        if clock_second!=last_clock_second {
            last_clock_second=clock_second;
            desktop_update_clock(&desktop_state);
        }
        if let Some(event) = mouse::poll() {
            if event.dx != 0 || event.dy != 0 {
                cursor_move(event.dx, event.dy);
                let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))};
                let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))};
                if desktop_state.pointer_move(x,y)==desktop::DesktopAction::Redraw {
                    cursor_hide(); desktop_render_all(&desktop_state); cursor_draw();
                }
            }
            if event.pressed & 2 != 0 {
                let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))};
                let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))};
                cursor_hide();
                let _=desktop_state.open_context_menu(x,y);
                desktop_render_all(&desktop_state);
                cursor_draw();
            }
            if event.wheel != 0 {
                let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))};
                let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))};
                let action=desktop_state.scroll_at(x,y,event.wheel);
                if action!=desktop::DesktopAction::None {
                    cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                }
            }
            if event.pressed & 1 != 0 {
                let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))};
                let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))};
                cursor_hide();
                let action=desktop_state.pointer_down(x,y);
                let files_changed=desktop_files_click(&desktop_state,x,y);
                if action!=desktop::DesktopAction::None || files_changed { desktop_render_all(&desktop_state); }
                cursor_draw();
            }
            if event.released & 1 != 0 {
                if desktop_state.pointer_up()==desktop::DesktopAction::Redraw {
                    cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                }
            }
        }
        let mut input=serial_read_byte();
        if input.is_none() {
            if let Some(key)=keyboard::poll_event() {
                if desktop_state.context_menu().is_some() {
                    let action=if !key.extended && (key.code==0x01 || key.code==0x1c) {
                        desktop_state.context_menu_key(key.code)
                    } else if key.extended && (key.code==0x48 || key.code==0x50) {
                        desktop_state.context_menu_key(key.code)
                    } else {
                        desktop::DesktopAction::None
                    };
                    if action!=desktop::DesktopAction::None {
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    }
                } else if desktop_state.launcher_open() {
                    if key.super_key && key.code==0x39 {
                        let _=desktop_state.close_launcher();
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if !key.alt && !key.super_key && !key.ctrl && key.code==0x01 {
                        let _=desktop_state.close_launcher();
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if !key.alt && !key.super_key && !key.ctrl && key.extended && (key.code==0x48 || key.code==0x50) {
                        let action=desktop_state.launcher_move_selection(if key.code==0x48 {-1}else{1});
                        if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                    } else if !key.alt && !key.super_key && !key.ctrl && !key.extended && key.code==0x1c {
                        let action=desktop_state.launcher_activate();
                        if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                    } else if !key.alt && !key.super_key && !key.ctrl {
                        if let Some(byte)=key.ascii {
                            let action=desktop_state.launcher_key(byte);
                            if action!=desktop::DesktopAction::None {
                                cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                            }
                        }
                    }
                } else if (!key.extended && key.shift && key.code==0x44)
                    || (key.extended && key.code==0x5d) {
                    let x=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_X))};
                    let y=unsafe{read_volatile(core::ptr::addr_of!(CURSOR_Y))};
                    let _=desktop_state.open_context_menu(x,y);
                    cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                } else if key.ctrl && key.alt && key.shift && !key.extended {
                    if let 0x02..=0x05 = key.code {
                        let action=desktop_state.move_focused_to_workspace(key.code-0x02);
                        if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                    }
                } else if key.ctrl && key.alt && key.extended && (key.code==0x48 || key.code==0x50 || key.code==0x4b || key.code==0x4d) {
                    let action=match key.code {
                        0x48=>desktop_state.toggle_maximize(),
                        0x50=>desktop_state.restore_focused(),
                        0x4b=>desktop_state.snap_focused(false),
                        0x4d=>desktop_state.snap_focused(true),
                        _=>desktop::DesktopAction::None,
                    };
                    if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                } else if key.ctrl && key.alt && !key.extended {
                    if let 0x02..=0x05 = key.code {
                        let action=desktop_state.switch_workspace(key.code-0x02);
                        if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                    }
                } else if key.super_key && key.shift && !key.extended {
                    if let 0x02..=0x05 = key.code {
                        let action=desktop_state.move_focused_to_workspace(key.code-0x02);
                        if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                    }
                } else if key.super_key && key.shift && key.extended && (key.code==0x49 || key.code==0x51) {
                    let action=desktop_state.move_focused_to_adjacent_workspace(if key.code==0x49 {-1}else{1});
                    if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                } else if key.super_key && key.extended && (key.code==0x49 || key.code==0x51) {
                    let action=desktop_state.cycle_workspace(if key.code==0x49 {-1}else{1});
                    if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                } else if key.super_key && key.extended && (key.code==0x48 || key.code==0x50 || key.code==0x4b || key.code==0x4d) {
                    let action=match key.code {
                        0x48=>desktop_state.toggle_maximize(),
                        0x50=>desktop_state.restore_focused(),
                        0x4b=>desktop_state.snap_focused(false),
                        0x4d=>desktop_state.snap_focused(true),
                        _=>desktop::DesktopAction::None,
                    };
                    if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                } else if key.super_key && !key.extended {
                    match key.code {
                        0x02..=0x05 => {
                            let action=desktop_state.switch_workspace(key.code-0x02);
                            if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                        }
                        0x39 => {
                            let _=desktop_state.key(b'l');
                            cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                        }
                        0x22 => {
                            let _=desktop_state.toggle_layout();
                            cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                        }
                        0x2f => {
                            let _=desktop_state.cycle_theme();
                            cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                        }
                        
                         0x32 => {
                             let action=desktop_state.minimize_focused();
                             if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                         }
                         0x10 => {
                             let action=desktop_state.close_focused();
                             if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                         }
                         _=>{}
                    }
                } else if key.alt {
                    let action=match (key.code,key.extended,key.shift) {
                        (0x0f,false,true)=>desktop_state.focus_previous(),
                        (0x0f,false,false)=>desktop_state.focus_next(),
                        (0x3e,false,_)=>desktop_state.close_focused(),
                        (0x1c,false,_)=>desktop_state.open(desktop::App::Terminal),
                        _=>desktop::DesktopAction::None,
                    };
                    if action!=desktop::DesktopAction::None {cursor_hide();desktop_render_all(&desktop_state);cursor_draw();}
                } else if files_is_editing() {
                    if key.ctrl && key.ascii == Some(b's') {
                        match files_edit_save() {
                            Ok(()) => files_set_status("Saved to SXFS"),
                            Err(error) => files_set_status(error),
                        }
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if !key.extended && key.code == 0x01 {
                        files_set_editing(false);
                        files_set_status("Edit cancelled");
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if !key.extended && key.code == 0x0e {
                        files_edit_backspace();
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if key.extended && key.code == 0x4b {
                        files_edit_move_cursor(-1);
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if key.extended && key.code == 0x4d {
                        files_edit_move_cursor(1);
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if key.extended && key.code == 0x47 {
                        files_edit_move_cursor(0);
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if key.extended && key.code == 0x4f {
                        files_edit_move_cursor(2);
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if key.extended && key.code == 0x53 {
                        files_edit_delete();
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if !key.extended && key.code == 0x1c {
                        files_edit_insert(b'\n');
                        cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                    } else if !key.ctrl && !key.alt && !key.super_key {
                        if let Some(byte) = key.ascii.filter(|byte| *byte >= 32 && *byte < 127) {
                            files_edit_insert(byte);
                            cursor_hide();desktop_render_all(&desktop_state);cursor_draw();
                        }
                    }
                } else if key.ctrl && key.ascii==Some(b'c') {
                    input=Some(0x03);
                } else {
                    input=key.ascii;
                }
            }
        }
        if let Some(byte) = input {
            match byte {
                b'\r' | b'\n' => {
                    serial_write("\n");
                    let command = core::str::from_utf8(&line[..length]).unwrap_or("");
                    execute_command(command, &mut cwd, &mut cwd_len);
                    line = [0; LINE_CAPACITY];
                    length = 0;
                    serial_write("satanx> ");
                }
                8 | 127 => {
                    if length > 0 {
                        length -= 1;
                        line[length] = 0;
                        serial_write("\x08 \x08");
                    }
                }
                0x03 => {
                    length = 0;
                    line = [0; LINE_CAPACITY];
                    serial_write("^C\nsatanx> ");
                }
                0x20..=0x7e => {
                    if length < LINE_CAPACITY - 1 {
                        line[length] = byte;
                        length += 1;
                        serial_write_byte(byte);
                    } else {
                        serial_write("\nInput too long (maximum 127 characters).\nsatanx> ");
                        length = 0;
                        line = [0; LINE_CAPACITY];
                    }
                }
                _ => {}
            }
        } else {
            core::hint::spin_loop();
        }
        let current_settings = desktop_state.settings();
        if current_settings != last_saved_settings {
            match save_desktop_settings(current_settings) {
                Ok(()) => serial_write("Desktop settings: saved to disk\n"),
                Err(_) => serial_write("Desktop settings: change is active but could not be saved\n"),
            }
            last_saved_settings = current_settings;
        }
    }
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    serial_init();
    serial_write("\nSATANX-OS: Limine handoff reached\n");
    serial_write("Bootstrap: freestanding x86-64 kernel\n");
    report_memory_map();
    interrupts::initialize();
    initialize_hhdm();
    initialize_physical_allocator();
    initialize_storage();
    initialize_settings_storage();
    initialize_filesystem_storage();
    initialize_framebuffer_splash();
    initialize_backbuffer();
    initialize_font();
    // Draw the graphical workspace, then detach serial output from the
    // framebuffer. The COM1 shell must never clear or overwrite the desktop.
    desktop_render();
    present_framebuffer();
    unsafe { write_volatile(core::ptr::addr_of_mut!(DISPLAY_CONSOLE_ACTIVE), false); }
    let mouse_ready = mouse::initialize();
    if mouse_ready { serial_write("PS/2 mouse: polling enabled\n"); }
    else { serial_write("PS/2 mouse: unavailable; keyboard/serial fallback active\n"); }
    let width = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_WIDTH)) };
    let height = unsafe { read_volatile(core::ptr::addr_of!(DISPLAY_HEIGHT)) };
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(CURSOR_X), width / 2);
        write_volatile(core::ptr::addr_of_mut!(CURSOR_Y), height / 2);
    }
    cursor_draw();
    serial_write("SATANX-OS: early boot services initialized\n");
    terminal_loop()
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    serial_write("\nSATANX-OS: kernel panic\n");
    loop { unsafe { asm!("cli; hlt", options(nomem, nostack)); } }
}
