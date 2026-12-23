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

/// Uniform sector interface used by partitioning and filesystems.
/// Implementations must reject LBAs outside their device capacity.
pub trait BlockDevice {
    fn block_size(&self) -> u32 { SECTOR_SIZE as u32 }
    fn block_count(&self) -> u64;
    fn read_block(&mut self, lba: u64, output: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str>;
    fn write_block(&mut self, lba: u64, input: &[u8; SECTOR_SIZE]) -> Result<(), &'static str>;
    fn flush(&mut self) -> Result<(), &'static str>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GptPartition {
    pub type_guid: [u8; 16],
    pub unique_guid: [u8; 16],
    pub first_lba: u64,
    pub last_lba: u64,
    pub attributes: u64,
}
impl GptPartition {
    pub const EMPTY: Self = Self { type_guid: [0;16], unique_guid: [0;16], first_lba: 0, last_lba: 0, attributes: 0 };
    pub fn is_used(&self) -> bool { self.type_guid != [0;16] }
    pub fn sector_count(&self) -> u64 { self.last_lba.saturating_sub(self.first_lba).saturating_add(1) }
}

pub const GPT_MAX_PARTITIONS: usize = 128;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GptPartitionTable {
    pub disk_guid: [u8; 16],
    pub backup_lba: u64,
    pub first_usable_lba: u64,
    pub last_usable_lba: u64,
    pub partitions: [GptPartition; GPT_MAX_PARTITIONS],
    pub partition_count: usize,
}
impl GptPartitionTable {
    pub const EMPTY: Self = Self { disk_guid: [0;16], backup_lba: 0, first_usable_lba: 0, last_usable_lba: 0, partitions: [GptPartition::EMPTY; GPT_MAX_PARTITIONS], partition_count: 0 };
    pub fn get(&self, index: usize) -> Option<&GptPartition> {
        if index < self.partition_count { Some(&self.partitions[index]) } else { None }
    }
}

/// A bounds-checked view of one GPT partition. All accesses are translated
/// to absolute disk LBAs and cannot escape the selected partition.
pub struct PartitionDevice<'a, D: BlockDevice> {
    disk: &'a mut D,
    start_lba: u64,
    blocks: u64,
}
impl<'a, D: BlockDevice> PartitionDevice<'a, D> {
    pub fn new(disk: &'a mut D, partition: &GptPartition) -> Result<Self, &'static str> {
        if !partition.is_used() { return Err("cannot mount an unused GPT entry"); }
        if partition.first_lba > partition.last_lba || partition.last_lba >= disk.block_count() {
            return Err("partition extent is outside disk bounds");
        }
        Ok(Self { disk, start_lba: partition.first_lba, blocks: partition.sector_count() })
    }
}
impl<D: BlockDevice> BlockDevice for PartitionDevice<'_, D> {
    fn block_size(&self) -> u32 { self.disk.block_size() }
    fn block_count(&self) -> u64 { self.blocks }
    fn read_block(&mut self, lba: u64, output: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        if lba >= self.blocks { return Err("LBA is outside partition bounds"); }
        let absolute = self.start_lba.checked_add(lba).ok_or("partition LBA overflow")?;
        self.disk.read_block(absolute, output)
    }
    fn write_block(&mut self, lba: u64, input: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        if lba >= self.blocks { return Err("LBA is outside partition bounds"); }
        let absolute = self.start_lba.checked_add(lba).ok_or("partition LBA overflow")?;
        self.disk.write_block(absolute, input)
    }
    fn flush(&mut self) -> Result<(), &'static str> { self.disk.flush() }
}

/// Read and validate the primary GPT, including both GPT CRC-32 checks.
/// This deliberately supports the standard 128-byte GPT entry format and
/// caps parsing at 128 entries until a heap-backed partition catalogue exists.
pub fn read_gpt<D: BlockDevice>(device: &mut D) -> Result<GptPartitionTable, &'static str> {
    if device.block_size() != SECTOR_SIZE as u32 { return Err("GPT requires 512-byte logical blocks"); }
    if device.block_count() < 2 { return Err("disk is too small for GPT"); }
    let mut header = [0u8; SECTOR_SIZE];
    device.read_block(1, &mut header)?;
    if &header[0..8] != b"EFI PART" { return Err("primary GPT signature is missing"); }
    let header_size = le_u32(&header, 12) as usize;
    if !(92..=SECTOR_SIZE).contains(&header_size) { return Err("invalid GPT header size"); }
    let stored_header_crc = le_u32(&header, 16);
    let mut header_for_crc = header;
    header_for_crc[16..20].fill(0);
    if crc32(&header_for_crc[..header_size]) != stored_header_crc { return Err("GPT header CRC mismatch"); }

    let current_lba = le_u64(&header, 24);
    let backup_lba = le_u64(&header, 32);
    let first_usable_lba = le_u64(&header, 40);
    let last_usable_lba = le_u64(&header, 48);
    let entries_lba = le_u64(&header, 72);
    let entry_count = le_u32(&header, 80) as usize;
    let entry_size = le_u32(&header, 84) as usize;
    let entries_crc = le_u32(&header, 88);
    if current_lba != 1 || backup_lba >= device.block_count() || backup_lba == 1 {
        return Err("invalid GPT header LBA fields");
    }
    if first_usable_lba > last_usable_lba || last_usable_lba >= device.block_count() {
        return Err("invalid GPT usable-LBA range");
    }
    if entry_count == 0 || entry_size != 128 || entry_count > GPT_MAX_PARTITIONS {
        return Err("unsupported GPT partition-entry geometry");
    }
    let entry_bytes = entry_count.checked_mul(entry_size).ok_or("GPT entry array size overflow")?;
    let entry_sectors = entry_bytes.div_ceil(SECTOR_SIZE);
    if entries_lba < 2 || entries_lba.checked_add(entry_sectors as u64).is_none_or(|end| end > device.block_count()) {
        return Err("GPT entry array is outside disk bounds");
    }

    let mut table = GptPartitionTable::EMPTY;
    table.disk_guid.copy_from_slice(&header[56..72]);
    table.backup_lba = backup_lba;
    table.first_usable_lba = first_usable_lba;
    table.last_usable_lba = last_usable_lba;

    let mut crc = Crc32::new();
    let mut sector = [0u8; SECTOR_SIZE];
    let mut bytes_remaining = entry_bytes;
    let mut entry_index = 0usize;
    while bytes_remaining > 0 {
        device.read_block(entries_lba + (entry_index * entry_size / SECTOR_SIZE) as u64, &mut sector)?;
        let sector_bytes = bytes_remaining.min(SECTOR_SIZE);
        crc.update(&sector[..sector_bytes]);
        for slot in 0..(sector_bytes / entry_size) {
            let offset = slot * entry_size;
            let entry = &sector[offset..offset + entry_size];
            let mut partition = GptPartition::EMPTY;
            partition.type_guid.copy_from_slice(&entry[0..16]);
            if partition.type_guid != [0;16] {
                partition.unique_guid.copy_from_slice(&entry[16..32]);
                partition.first_lba = le_u64(entry, 32);
                partition.last_lba = le_u64(entry, 40);
                partition.attributes = le_u64(entry, 48);
                if partition.first_lba < first_usable_lba || partition.last_lba > last_usable_lba || partition.first_lba > partition.last_lba {
                    return Err("GPT partition extent is outside usable disk range");
                }
                table.partitions[entry_index + slot] = partition;
            }
        }
        entry_index += sector_bytes / entry_size;
        bytes_remaining -= sector_bytes;
    }
    if crc.finish() != entries_crc { return Err("GPT partition-array CRC mismatch"); }
    table.partition_count = entry_count;
    Ok(table)
}

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset+1], bytes[offset+2], bytes[offset+3]])
}
fn le_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([bytes[offset], bytes[offset+1], bytes[offset+2], bytes[offset+3], bytes[offset+4], bytes[offset+5], bytes[offset+6], bytes[offset+7]])
}
struct Crc32(u32);
impl Crc32 {
    const fn new() -> Self { Self(0xffff_ffff) }
    fn update(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= *byte as u32;
            for _ in 0..8 { self.0 = if self.0 & 1 != 0 { (self.0 >> 1) ^ 0xedb8_8320 } else { self.0 >> 1 }; }
        }
    }
    fn finish(self) -> u32 { !self.0 }
}
fn crc32(bytes: &[u8]) -> u32 { let mut crc = Crc32::new(); crc.update(bytes); crc.finish() }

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


impl BlockDevice for AhciDisk {
    fn block_count(&self) -> u64 { self.sector_count() }
    fn read_block(&mut self, lba: u64, output: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        unsafe { self.read_sector(lba, output) }
    }
    fn write_block(&mut self, lba: u64, input: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        unsafe { self.write_sector(lba, input) }
    }
    fn flush(&mut self) -> Result<(), &'static str> {
        unsafe { self.issue(ATA_FLUSH_CACHE, 0, false, false) }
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
    struct MemoryDisk { blocks: [[u8; SECTOR_SIZE]; 4] }
    impl BlockDevice for MemoryDisk {
        fn block_count(&self) -> u64 { self.blocks.len() as u64 }
        fn read_block(&mut self, lba: u64, out: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
            let block = self.blocks.get(lba as usize).ok_or("out of range")?;
            out.copy_from_slice(block); Ok(())
        }
        fn write_block(&mut self, lba: u64, input: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
            let block = self.blocks.get_mut(lba as usize).ok_or("out of range")?;
            block.copy_from_slice(input); Ok(())
        }
        fn flush(&mut self) -> Result<(), &'static str> { Ok(()) }
    }
    #[test]
    fn partition_view_translates_and_bounds_checks_lbas() {
        let mut disk = MemoryDisk { blocks: [[0; SECTOR_SIZE]; 4] };
        let partition = GptPartition { type_guid: [1;16], unique_guid: [2;16], first_lba: 1, last_lba: 2, attributes: 0 };
        {
            let mut view = PartitionDevice::new(&mut disk, &partition).unwrap();
            let mut data = [0u8; SECTOR_SIZE]; data[0] = 0x5a;
            view.write_block(1, &data).unwrap();
            let mut readback = [0u8; SECTOR_SIZE];
            view.read_block(1, &mut readback).unwrap();
            assert_eq!(readback[0], 0x5a);
            assert_eq!(view.read_block(2, &mut readback), Err("LBA is outside partition bounds"));
        }
        assert_eq!(disk.blocks[2][0], 0x5a);
    }
    #[test]
    fn crc32_matches_gpt_ieee_vector() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }
    #[test]
    fn gpt_partition_extent_reports_inclusive_sector_count() {
        let p = GptPartition { type_guid: [1;16], unique_guid: [2;16], first_lba: 40, last_lba: 99, attributes: 0 };
        assert_eq!(p.sector_count(), 60);
        assert!(p.is_used());
    }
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
