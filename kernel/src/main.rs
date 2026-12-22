#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;

const COM1: u16 = 0x3F8;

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
    // Bound the wait so a missing UART cannot hang kernel startup forever.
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

#[no_mangle]
pub extern "C" fn _start() -> ! {
    serial_init();
    serial_write("\nSATANX-OS: kernel entry reached\n");
    serial_write("Bootstrap stage: freestanding x86-64 Rust kernel\n");
    serial_write("Status: boot protocol integration is not installed yet\n");

    loop {
        // SAFETY: HLT is valid at this privileged kernel entry point.
        unsafe { asm!("hlt", options(nomem, nostack)) };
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
