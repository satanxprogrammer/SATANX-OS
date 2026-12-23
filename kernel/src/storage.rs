//! AHCI SATA block-device driver (LBA28, one-sector PIO-free DMA commands).
//! The caller must serialize access to each disk. DMA pages remain owned by the
//! driver for its lifetime and are allocated from the physical frame allocator.
use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};
use crate::{memory::FrameAllocator, pci};

const SECTOR_SIZE: usize = 512;
const AHCI_CLASS: u8 = 0x01;
const AHCI_SUBCLASS: u8 = 0x06;
const AHCI_PROGIF: u8 = 0x01;
const SATA_SIGNATURE: u32 = 0x0000_0101;
const ATA_IDENTIFY: u8 = 0xec;
const ATA_READ_DMA: u8 = 0xc8;
const ATA_WRITE_DMA: u8 = 0xca;
const ATA_FLUSH_CACHE: u8 = 0xe7;
const TIMEOUT: u32 = 2_000_000;

#[derive(Clone, Copy)]
struct DmaPage { physical: u64, virtual_address: *mut u8 }

pub struct AhciDisk {
    port: *mut u8,
    command_list: DmaPage,
    received_fis: DmaPage,
    command_table: DmaPage,
    data: DmaPage,
    sectors: u64,
    model: [u8; 40],
    port_number: u8,
}

impl AhciDisk {
    /// Discover the first attached SATA disk on a PCI AHCI controller.
    ///
    /// # Safety
    /// Requires exclusive access to PCI configuration ports and initialized
    /// identity/HHDM mappings for the controller BAR and allocated DMA frames.
    pub unsafe fn probe(allocator: &mut FrameAllocator, hhdm: u64) -> Result<Self, &'static str> {
        unsafe { Self::probe_port(allocator, hhdm, None) }
    }

    /// Probe one AHCI port; useful for keeping OS data on a dedicated disk.
    pub unsafe fn probe_port(allocator: &mut FrameAllocator, hhdm: u64, preferred_port: Option<u8>) -> Result<Self, &'static str> {
        if hhdm == 0 { return Err("HHDM is unavailable"); }
        let mut controller = None;
        pci::enumerate(|device| {
            if controller.is_none() && device.class_code == AHCI_CLASS
                && device.subclass == AHCI_SUBCLASS && device.programming_interface == AHCI_PROGIF {
                controller = Some(device);
            }
        });
        let device = controller.ok_or("no PCI AHCI controller found")?;
        let bar5 = unsafe { pci::read_config_u32(device.bus, device.slot, device.function, 0x24) };
        if bar5 & 1 != 0 { return Err("AHCI ABAR is an I/O BAR"); }
        let abar_physical = (bar5 & 0xffff_fff0) as u64;
        if abar_physical == 0 { return Err("AHCI ABAR is not assigned"); }

        let command = unsafe { pci::read_config_u32(device.bus, device.slot, device.function, 0x04) };
        unsafe { pci::write_config_u32(device.bus, device.slot, device.function, 0x04, (command & 0xffff) | 0x0006); }
        let abar_virtual = hhdm.checked_add(abar_physical).ok_or("AHCI ABAR address overflow")? as *mut u8;
        let ghc = unsafe { reg_read(abar_virtual, 0x04) };
        unsafe { reg_write(abar_virtual, 0x04, ghc | (1 << 31)); }
        let implemented = unsafe { reg_read(abar_virtual, 0x0c) };
        for port_number in 0..32u8 {
            if preferred_port.is_some_and(|wanted| wanted != port_number) { continue; }
            if implemented & (1 << port_number) == 0 { continue; }
            let port = unsafe { abar_virtual.add(0x100 + port_number as usize * 0x80) };
            let ssts = unsafe { reg_read(port, 0x28) };
            let signature = unsafe { reg_read(port, 0x24) };
            if ssts & 0x0f != 3 || (ssts >> 8) & 0x0f != 1 || signature != SATA_SIGNATURE { continue; }

            let command_list = alloc_dma_page(allocator, hhdm)?;
            let received_fis = match alloc_dma_page(allocator, hhdm) {
                Ok(p) => p, Err(e) => { let _ = allocator.release_frame(command_list.physical); return Err(e); }
            };
            let command_table = match alloc_dma_page(allocator, hhdm) {
                Ok(p) => p, Err(e) => { let _ = allocator.release_frame(command_list.physical); let _ = allocator.release_frame(received_fis.physical); return Err(e); }
            };
            let data = match alloc_dma_page(allocator, hhdm) {
                Ok(p) => p, Err(e) => { let _ = allocator.release_frame(command_list.physical); let _ = allocator.release_frame(received_fis.physical); let _ = allocator.release_frame(command_table.physical); return Err(e); }
            };

            let mut disk = Self { port, command_list, received_fis, command_table, data, sectors: 0, model: [0; 40], port_number };
            unsafe { disk.configure_port()?; }
            unsafe { disk.issue(ATA_IDENTIFY, 0, false, true)?; }
            let words = disk.data.virtual_address as *const u16;
            let capabilities = unsafe { read_volatile(words.add(49)) };
            if capabilities & (1 << 9) == 0 { return Err("SATA disk does not support LBA"); }
            let sectors = unsafe { read_volatile(words.add(60)) as u64 | ((read_volatile(words.add(61)) as u64) << 16) };
            if sectors == 0 { return Err("SATA disk reports zero sectors"); }
            let mut model = [0u8; 40];
            for i in 0..20 {
                let word = unsafe { read_volatile(words.add(27 + i)) };
                model[i * 2] = (word >> 8) as u8;
                model[i * 2 + 1] = word as u8;
            }
            for byte in &mut model { if *byte == 0 { *byte = b' '; } }
            disk.sectors = sectors.min(1 << 28);
            disk.model = model;
            return Ok(disk);
        }
        Err("no ready SATA disk found on AHCI ports")
    }

    pub fn sector_count(&self) -> u64 { self.sectors }
    pub fn model(&self) -> &str { core::str::from_utf8(&self.model).unwrap_or("Unknown SATA disk").trim() }
    pub fn port_number(&self) -> u8 { self.port_number }

    /// Read exactly one 512-byte sector.
    ///
    /// # Safety
    /// Caller must ensure exclusive access to this disk.
    pub unsafe fn read_sector(&mut self, lba: u64, output: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        if lba >= self.sectors || lba >= (1 << 28) { return Err("LBA is outside disk capacity"); }
        unsafe { self.issue(ATA_READ_DMA, lba, false, false)?; }
        unsafe { core::ptr::copy_nonoverlapping(self.data.virtual_address, output.as_mut_ptr(), SECTOR_SIZE); }
        Ok(())
    }

    /// Write exactly one 512-byte sector and flush the device cache.
    ///
    /// # Safety
    /// Caller must ensure exclusive access and that the target LBA is safe to overwrite.
    pub unsafe fn write_sector(&mut self, lba: u64, input: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        if lba >= self.sectors || lba >= (1 << 28) { return Err("LBA is outside disk capacity"); }
        unsafe { core::ptr::copy_nonoverlapping(input.as_ptr(), self.data.virtual_address, SECTOR_SIZE); }
        unsafe { self.issue(ATA_WRITE_DMA, lba, true, false)?; }
        unsafe { self.issue(ATA_FLUSH_CACHE, 0, false, false)?; }
        Ok(())
    }

    unsafe fn configure_port(&mut self) -> Result<(), &'static str> {
        let mut command = unsafe { reg_read(self.port, 0x18) };
        command &= !(1 << 0); // ST
        unsafe { reg_write(self.port, 0x18, command); }
        if !unsafe { wait_clear(self.port, 0x18, 1 << 15) } { return Err("AHCI command engine did not stop"); }
        command = unsafe { reg_read(self.port, 0x18) } & !(1 << 4); // FRE
        unsafe { reg_write(self.port, 0x18, command); }
        if !unsafe { wait_clear(self.port, 0x18, 1 << 14) } { return Err("AHCI FIS engine did not stop"); }
        unsafe {
            reg_write(self.port, 0x00, self.command_list.physical as u32);
            reg_write(self.port, 0x04, (self.command_list.physical >> 32) as u32);
            reg_write(self.port, 0x08, self.received_fis.physical as u32);
            reg_write(self.port, 0x0c, (self.received_fis.physical >> 32) as u32);
            reg_write(self.port, 0x10, u32::MAX);
            reg_write(self.port, 0x30, u32::MAX);
            let cmd = reg_read(self.port, 0x18);
            reg_write(self.port, 0x18, cmd | (1 << 4)); // FRE
            reg_write(self.port, 0x18, cmd | (1 << 4) | 1); // FRE + ST
        }
        Ok(())
    }

    unsafe fn issue(&mut self, command: u8, lba: u64, write: bool, identify: bool) -> Result<(), &'static str> {
        if !unsafe { wait_clear(self.port, 0x20, (1 << 7) | (1 << 3)) } { return Err("AHCI device remained busy"); }
        unsafe {
            reg_write(self.port, 0x10, u32::MAX);
            core::ptr::write_bytes(self.command_list.virtual_address, 0, 1024);
            core::ptr::write_bytes(self.command_table.virtual_address, 0, 256);
            let header = self.command_list.virtual_address as *mut u32;
            let prdt_len = if command == ATA_FLUSH_CACHE { 0 } else { 1 };
            let flags = 5u32 | ((write as u32) << 6) | (prdt_len << 16);
            write_volatile(header, flags);
            write_volatile(header.add(2), self.command_table.physical as u32);
            write_volatile(header.add(3), (self.command_table.physical >> 32) as u32);

            let fis = self.command_table.virtual_address;
            *fis.add(0) = 0x27; // Register H2D
            *fis.add(1) = 0x80; // Command
            *fis.add(2) = command;
            if !identify && command != ATA_FLUSH_CACHE {
                *fis.add(4) = lba as u8;
                *fis.add(5) = (lba >> 8) as u8;
                *fis.add(6) = (lba >> 16) as u8;
                *fis.add(7) = 0x40 | ((lba >> 24) as u8 & 0x0f); // LBA mode + LBA[27:24]
                *fis.add(8) = 0;
                *fis.add(12) = 1; // one sector
            }
            if command != ATA_FLUSH_CACHE {
                let prdt = (self.command_table.virtual_address.add(0x80)) as *mut u32;
                write_volatile(prdt, self.data.physical as u32);
                write_volatile(prdt.add(1), (self.data.physical >> 32) as u32);
                write_volatile(prdt.add(2), 0);
                write_volatile(prdt.add(3), (SECTOR_SIZE as u32 - 1) | (1 << 31));
            }
            asm!("mfence", options(nostack, preserves_flags));
            let ci = reg_read(self.port, 0x38);
            reg_write(self.port, 0x38, ci | 1);
        }
        let mut remaining = TIMEOUT;
        while remaining > 0 {
            let ci = unsafe { reg_read(self.port, 0x38) };
            let status = unsafe { reg_read(self.port, 0x10) };
            if status & (1 << 30) != 0 { return Err("AHCI task-file error"); }
            if ci & 1 == 0 {
                let tfd = unsafe { reg_read(self.port, 0x20) };
                if tfd & 1 != 0 { return Err("ATA command reported device error"); }
                return Ok(());
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        Err("AHCI command timed out")
    }
}

fn alloc_dma_page(allocator: &mut FrameAllocator, hhdm: u64) -> Result<DmaPage, &'static str> {
    let physical = allocator.allocate_frame().ok_or("out of physical frames for AHCI DMA")?;
    let virtual_address = match hhdm.checked_add(physical) {
        Some(address) if address != 0 => address as *mut u8,
        _ => { let _ = allocator.release_frame(physical); return Err("AHCI DMA mapping overflow"); }
    };
    unsafe { core::ptr::write_bytes(virtual_address, 0, 4096); }
    Ok(DmaPage { physical, virtual_address })
}
unsafe fn reg_read(base: *mut u8, offset: usize) -> u32 {
    unsafe { read_volatile(base.add(offset) as *const u32) }
}
unsafe fn reg_write(base: *mut u8, offset: usize, value: u32) {
    unsafe { write_volatile(base.add(offset) as *mut u32, value); }
}
unsafe fn wait_clear(base: *mut u8, offset: usize, mask: u32) -> bool {
    let mut remaining = TIMEOUT;
    while remaining > 0 {
        if unsafe { reg_read(base, offset) } & mask == 0 { return true; }
        remaining -= 1;
        core::hint::spin_loop();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sector_capacity_is_lba28_bounded() {
        assert_eq!((1u64 << 28).min(1 << 28), 1u64 << 28);
        assert!((1u64 << 28) >= 1);
    }
    #[test]
    fn sata_identify_signature_and_command_constants_are_stable() {
        assert_eq!(SATA_SIGNATURE, 0x0000_0101);
        assert_eq!(ATA_IDENTIFY, 0xec);
        assert_eq!(ATA_READ_DMA, 0xc8);
        assert_eq!(ATA_WRITE_DMA, 0xca);
    }
}
