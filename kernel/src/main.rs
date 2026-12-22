#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_volatile, write_volatile};

const COM1: u16 = 0x3F8;
const LIMINE_COMMON_MAGIC_0: u64 = 0xc7b1_dd30_df4c_8b88;
const LIMINE_COMMON_MAGIC_1: u64 = 0x0a82_e883_a194_f07b;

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

// Limine fills request response pointers before transferring control to the kernel.
unsafe impl Sync for FramebufferRequest {}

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
    0xf6b8_f4b3_9de7_d1ae,
    0xfab9_1a69_40fc_b9cf,
    0x785c_6ed0_15d3_e316,
    0x181e_920a_7852_b9d9,
];

#[used]
#[unsafe(link_section = ".limine_requests")]
static mut FRAMEBUFFER_REQUEST: FramebufferRequest = FramebufferRequest {
    id: [
        LIMINE_COMMON_MAGIC_0,
        LIMINE_COMMON_MAGIC_1,
        0x9d58_27dc_d881_dd75,
        0xa314_8604_f6fa_b11b,
    ],
    revision: 0,
    response: core::ptr::null_mut(),
};

#[used]
#[unsafe(link_section = ".limine_requests")]
static mut MEMORY_MAP_REQUEST: MemoryMapRequest = MemoryMapRequest {
    id: [
        LIMINE_COMMON_MAGIC_0,
        LIMINE_COMMON_MAGIC_1,
        0x67cf_3d9d_378a_806f,
        0xe304_acdf_c50c_3c62,
    ],
    revision: 0,
    response: core::ptr::null_mut(),
};

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static LIMINE_REQUESTS_END: [u64; 2] = [
    0xadc0_e053_1bb1_0d03,
    0x9572_709f_3176_4c62,
];

#[inline]
unsafe fn outb(port: u16, value: u8) {
    // SAFETY: This kernel owns the machine while running at its entry point.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
}

fn serial_write_byte(byte: u8) {
    for _ in 0..1_000_000 {
        let status: u8;
        // SAFETY: COM1 is the conventional first PC UART I/O range.
        unsafe {
            asm!(
                "in al, dx",
                in("dx") (COM1 + 5),
                out("al") status,
                options(nomem, nostack, preserves_flags)
            );
        }
        if status & 0x20 != 0 {
            // SAFETY: COM1 has been selected as the kernel debug UART.
            unsafe { outb(COM1, byte) };
            return;
        }
        core::hint::spin_loop();
    }
}

fn serial_init() {
    // SAFETY: These are the standard 16550-compatible COM1 registers.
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

fn serial_write(message: &str) {
    for byte in message.bytes() {
        if byte == b'\n' {
            serial_write_byte(b'\r');
        }
        serial_write_byte(byte);
    }
}

fn serial_write_u64(mut value: u64) {
    let mut digits = [0u8; 20];
    let mut cursor = digits.len();
    if value == 0 {
        serial_write_byte(b'0');
        return;
    }
    while value != 0 {
        cursor -= 1;
        digits[cursor] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    for digit in &digits[cursor..] {
        serial_write_byte(*digit);
    }
}

fn report_memory_map() {
    // The bootloader writes this pointer before entering _start.
    let response_ptr = unsafe { read_volatile(addr_of!(MEMORY_MAP_REQUEST.response)) };
    if response_ptr.is_null() {
        serial_write("Limine memory map: unavailable\n");
        return;
    }

    // SAFETY: Limine owns and supplies this response for the duration of early boot.
    let response = unsafe { &*response_ptr };
    let mut usable_bytes = 0u64;
    for index in 0..response.entry_count {
        // SAFETY: The response array contains entry_count valid entry pointers.
        let entry_ptr = unsafe { read_volatile(response.entries.add(index as usize)) };
        if entry_ptr.is_null() {
            continue;
        }
        // SAFETY: Each non-null pointer is a Limine memory-map entry.
        let entry = unsafe { &*entry_ptr };
        if entry.kind == 0 {
            usable_bytes = usable_bytes.saturating_add(entry.length);
        }
    }

    serial_write("Limine memory map entries: ");
    serial_write_u64(response.entry_count);
    serial_write("\nUsable memory reported (MiB): ");
    serial_write_u64(usable_bytes / (1024 * 1024));
    serial_write("\n");
}

fn initialize_framebuffer_splash() {
    // The framebuffer response is populated by Limine before kernel entry.
    let response_ptr = unsafe { read_volatile(addr_of!(FRAMEBUFFER_REQUEST.response)) };
    if response_ptr.is_null() {
        serial_write("Framebuffer: unavailable\n");
        return;
    }

    // SAFETY: Limine owns and supplies this response and its framebuffer list.
    let response = unsafe { &*response_ptr };
    if response.framebuffer_count == 0 || response.framebuffers.is_null() {
        serial_write("Framebuffer: no display devices reported\n");
        return;
    }

    // SAFETY: The first framebuffer pointer is valid when framebuffer_count is nonzero.
    let framebuffer_ptr = unsafe { read_volatile(response.framebuffers) };
    if framebuffer_ptr.is_null() {
        serial_write("Framebuffer: invalid descriptor\n");
        return;
    }
    // SAFETY: The descriptor is supplied by the bootloader.
    let framebuffer = unsafe { &*framebuffer_ptr };

    if framebuffer.address.is_null()
        || framebuffer.bpp != 32
        || framebuffer.memory_model != 1
        || framebuffer.pitch < framebuffer.width.saturating_mul(4)
    {
        serial_write("Framebuffer: unsupported pixel format\n");
        return;
    }

    // Paint a restrained dark background and a narrow cyan accent.
    // Limine maps the framebuffer for kernel access before handing over control.
    for y in 0..framebuffer.height {
        for x in 0..framebuffer.width {
            let color: u32 = if y < 5 { 0x00_39_d5_ff } else { 0x00_10_14_20 };
            let offset = y
                .saturating_mul(framebuffer.pitch)
                .saturating_add(x.saturating_mul(4));
            // SAFETY: Bounds are constrained by the framebuffer dimensions and pitch.
            unsafe {
                write_volatile(framebuffer.address.add(offset as usize).cast::<u32>(), color);
            }
        }
    }

    serial_write("Framebuffer initialized: ");
    serial_write_u64(framebuffer.width);
    serial_write("x");
    serial_write_u64(framebuffer.height);
    serial_write(" @ 32bpp\n");
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    serial_init();
    serial_write("\nSATANX-OS: Limine handoff reached\n");
    serial_write("Bootstrap: freestanding x86-64 kernel\n");
    report_memory_map();
    initialize_framebuffer_splash();
    serial_write("SATANX-OS: early boot services initialized\n");

    loop {
        // Interrupts and the scheduler are not initialized yet.
        // SAFETY: HLT is valid at this privileged kernel entry point.
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    serial_write("\nSATANX-OS: kernel panic\n");
    loop {
        // SAFETY: Panic is terminal at this stage of kernel development.
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}
