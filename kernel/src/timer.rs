//! Programmable Interval Timer (PIT) and legacy PIC setup.
//!
//! The PIT runs at 100 Hz. Only IRQ0 is unmasked; all other legacy PIC IRQs
//! remain disabled until their drivers and handlers are installed.

use core::sync::atomic::{AtomicU64, Ordering};

const PIT_INPUT_HZ: u32 = 1_193_182;
pub const TICK_HZ: u64 = 100;
static TICKS: AtomicU64 = AtomicU64::new(0);

#[inline]
fn io_wait() {
    unsafe { super::outb(0x80, 0); }
}

fn remap_pic() {
    unsafe {
        let master_mask = super::inb(0x21);
        let slave_mask = super::inb(0xa1);

        super::outb(0x20, 0x11);
        io_wait();
        super::outb(0xa0, 0x11);
        io_wait();

        super::outb(0x21, 0x20);
        io_wait();
        super::outb(0xa1, 0x28);
        io_wait();

        super::outb(0x21, 0x04);
        io_wait();
        super::outb(0xa1, 0x02);
        io_wait();

        super::outb(0x21, 0x01);
        io_wait();
        super::outb(0xa1, 0x01);
        io_wait();

        // Keep every IRQ masked except the PIT on IRQ0.
        let _ = (master_mask, slave_mask);
        super::outb(0xa1, 0xff);
        super::outb(0x21, 0xfe);
    }
}

fn program_pit() {
    let divisor = (PIT_INPUT_HZ / TICK_HZ as u32) as u16;
    unsafe {
        // Channel 0, lobyte/hibyte, mode 3 (square wave), binary counter.
        super::outb(0x43, 0x36);
        super::outb(0x40, divisor as u8);
        super::outb(0x40, (divisor >> 8) as u8);
    }
}

pub fn initialize() {
    unsafe { core::arch::asm!("cli", options(nomem, nostack)); }
    remap_pic();
    program_pit();
    TICKS.store(0, Ordering::Release);
    super::serial_write("Timer: PIT configured at 100 Hz; PIC IRQ0 enabled\n");
    unsafe { core::arch::asm!("sti", options(nomem, nostack)); }
}

#[inline]
pub fn on_interrupt() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn ticks() -> u64 {
    TICKS.load(Ordering::Acquire)
}

pub fn uptime_millis() -> u64 {
    ticks().saturating_mul(1000) / TICK_HZ
}
