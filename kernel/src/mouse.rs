//! Poll-driven PS/2 auxiliary mouse driver (three-byte standard packets).
//! Uses controller polling; no IRQ12 handler is required.
use core::sync::atomic::{AtomicU8, Ordering};

static PACKET_INDEX: AtomicU8 = AtomicU8::new(0);
static PACKET: [AtomicU8; 3] = [AtomicU8::new(0), AtomicU8::new(0), AtomicU8::new(0)];
static LAST_BUTTONS: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MouseEvent {
    pub dx: i16,
    pub dy: i16,
    pub buttons: u8,
    pub pressed: u8,
    pub released: u8,
}

fn wait_input_empty() -> bool {
    for _ in 0..100_000 {
        if unsafe { super::inb(0x64) } & 2 == 0 { return true; }
        core::hint::spin_loop();
    }
    false
}
fn wait_output_full() -> bool {
    for _ in 0..100_000 {
        if unsafe { super::inb(0x64) } & 1 != 0 { return true; }
        core::hint::spin_loop();
    }
    false
}
fn controller_command(command: u8) -> bool {
    if !wait_input_empty() { return false; }
    unsafe { super::outb(0x64, command); }
    true
}
fn controller_data(value: u8) -> bool {
    if !wait_input_empty() { return false; }
    unsafe { super::outb(0x60, value); }
    true
}
fn mouse_command(value: u8) -> bool {
    if !controller_command(0xD4) || !controller_data(value) { return false; }
    if !wait_output_full() { return false; }
    unsafe { super::inb(0x60) == 0xFA }
}

/// Enable the standard PS/2 auxiliary device in polling mode.
pub fn initialize() -> bool {
    if !controller_command(0xA8) { return false; }
    if !controller_command(0x20) || !wait_output_full() { return false; }
    let mut config = unsafe { super::inb(0x60) };
    config &= !0x02; // Keep IRQ12 disabled; this driver polls the output buffer.
    config &= !0x20; // Enable the auxiliary clock.
    if !controller_command(0x60) || !controller_data(config) { return false; }
    mouse_command(0xF6) && mouse_command(0xF4)
}

/// Consume pending auxiliary bytes and return one completed mouse packet.
pub fn poll() -> Option<MouseEvent> {
    for _ in 0..32 {
        let status = unsafe { super::inb(0x64) };
        if status & 1 == 0 { break; }
        let byte = unsafe { super::inb(0x60) };
        if status & 0x20 == 0 { continue; } // Leave keyboard bytes to the keyboard driver.
        let index = PACKET_INDEX.load(Ordering::Relaxed);
        if index == 0 && byte & 0x08 == 0 { continue; } // Packet synchronization.
        PACKET[index as usize].store(byte, Ordering::Relaxed);
        if index < 2 {
            PACKET_INDEX.store(index + 1, Ordering::Relaxed);
            continue;
        }
        PACKET_INDEX.store(0, Ordering::Relaxed);
        let first = PACKET[0].load(Ordering::Relaxed);
        let x = PACKET[1].load(Ordering::Relaxed) as i8 as i16;
        let y = PACKET[2].load(Ordering::Relaxed) as i8 as i16;
        let buttons = first & 0x07;
        let previous = LAST_BUTTONS.swap(buttons, Ordering::Relaxed);
        return Some(MouseEvent { dx: x, dy: -y, buttons, pressed: buttons & !previous, released: previous & !buttons });
    }
    None
}
