//! Poll-driven PS/2 auxiliary mouse driver.
//! Supports standard three-byte packets and IntelliMouse wheel packets.
use core::sync::atomic::{AtomicU8, Ordering};

static PACKET_INDEX: AtomicU8 = AtomicU8::new(0);
static PACKET_LEN: AtomicU8 = AtomicU8::new(3);
static PACKET: [AtomicU8; 4] = [AtomicU8::new(0), AtomicU8::new(0), AtomicU8::new(0), AtomicU8::new(0)];
static LAST_BUTTONS: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MouseEvent {
    pub dx: i16,
    pub dy: i16,
    pub wheel: i8,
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
fn set_sample_rate(rate: u8) -> bool {
    mouse_command(0xF3) && mouse_command(rate)
}

/// Enable the auxiliary device and negotiate IntelliMouse wheel packets.
/// Devices that do not identify as wheel mice remain in standard 3-byte mode.
pub fn initialize() -> bool {
    if !controller_command(0xA8) { return false; }
    if !controller_command(0x20) || !wait_output_full() { return false; }
    let mut config = unsafe { super::inb(0x60) };
    config &= !0x02; // IRQ12 remains disabled; the driver polls the output buffer.
    config &= !0x20; // Enable the auxiliary clock.
    if !controller_command(0x60) || !controller_data(config) { return false; }
    if !mouse_command(0xF6) { return false; }

    // IntelliMouse identification sequence (sample rates 200, 100, 80).
    let wheel_enabled = set_sample_rate(200)
        && set_sample_rate(100)
        && set_sample_rate(80)
        && mouse_command(0xF2)
        && wait_output_full()
        && matches!(unsafe { super::inb(0x60) }, 3 | 4);
    PACKET_LEN.store(if wheel_enabled { 4 } else { 3 }, Ordering::Relaxed);
    PACKET_INDEX.store(0, Ordering::Relaxed);
    LAST_BUTTONS.store(0, Ordering::Relaxed);
    mouse_command(0xF4)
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
        let packet_len = PACKET_LEN.load(Ordering::Relaxed).max(3);
        if index + 1 < packet_len {
            PACKET_INDEX.store(index + 1, Ordering::Relaxed);
            continue;
        }
        PACKET_INDEX.store(0, Ordering::Relaxed);
        let first = PACKET[0].load(Ordering::Relaxed);
        let x = PACKET[1].load(Ordering::Relaxed) as i8 as i16;
        let dy = -(PACKET[2].load(Ordering::Relaxed) as i8 as i16);
        let wheel = if packet_len == 4 {
            let nibble = PACKET[3].load(Ordering::Relaxed) & 0x0f;
            if nibble & 0x08 != 0 { (nibble as i8) - 16 } else { nibble as i8 }
        } else { 0 };
        let buttons = first & 0x07;
        let previous = LAST_BUTTONS.swap(buttons, Ordering::Relaxed);
        return Some(MouseEvent {
            dx: x, dy, wheel, buttons,
            pressed: buttons & !previous,
            released: previous & !buttons,
        });
    }
    None
}
