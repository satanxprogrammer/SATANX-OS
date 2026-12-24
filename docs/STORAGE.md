# SATANX-OS storage foundation

## Current implementation

The kernel has an initial AHCI SATA block driver in `kernel/src/storage.rs`.

- Discovers PCI AHCI controllers and implemented SATA ports.
- Configures a DMA command list, received-FIS area, command table, and data page.
- Identifies SATA disks and reads their model and LBA28 sector capacity.
- Reads and writes one 512-byte sector using AHCI DMA commands.
- Flushes the device cache after writes.
- Rejects out-of-range sector requests.
- Exposes a read-only `disk` / `diskread LBA` diagnostic in the serial shell.

This is an early block-device driver, not a complete storage stack. It currently supports SATA disks that expose the legacy LBA28 command set through AHCI. NVMe, USB mass storage, ATAPI, and LBA48-only devices are not implemented yet. GPT primary-table discovery and bounds-checked partition devices are available.

## Desktop settings persistence

Desktop preferences are stored in sector 0 of a **dedicated blank SATA disk on AHCI port 1**. The first SATA disk (normally the boot disk on the QEMU test machine) is not used for settings writes.

Before writing, SATANX-OS reads sector 0 and only permits the write if the sector is entirely zero or already carries the SATANX `SXDS` settings signature. A non-empty sector with an unknown signature is left untouched. The settings record is versioned and checksummed; the remaining bytes in the sector are zeroed when the record is written.

The CI creates a separate blank data disk, writes settings to it, flushes and reads them back, then boots the VM again with the same disk image and verifies that the saved configuration is loaded. This verifies persistence across a QEMU reboot.

**Hardware caveat:** do not attach a disk containing valuable data as the dedicated settings disk. The blank-sector guard prevents overwriting an existing partition table or other non-empty sector 0, but the current implementation is intentionally an early bring-up path, not a substitute for a partition-aware filesystem. The long-term design is to store settings as a normal file on SATANX's persistent filesystem.

## Initial persistent filesystem (SXFS)

`kernel/src/persistent_fs.rs` now contains the first allocation-free persistent filesystem layer over a block device. It uses a checksummed superblock, allocation bitmap, fixed directory catalogue, and contiguous file extents. It supports nested directories, empty-file creation, file read/write, listing, and removal. Paths are absolute and limited to 47 bytes; the catalogue holds 64 entries; the bitmap addresses up to 32,768 data blocks (16 MiB at 512 bytes per block). File extents must be contiguous, so free space can become fragmented.

Formatting is deliberately explicit and refuses to proceed unless every sector in the metadata region is zero. Mount validates superblock, bitmap, directory checksums, path hierarchy, and data extents. Host-side CI tests cover format/mount, nested directories, file round-trips across remount, directory deletion guards, corrupt metadata, and bounds/capacity checks.

This is an initial filesystem milestone, not yet a boot-mounted user filesystem. The existing dedicated settings disk still uses its guarded `SXDS` sector record; it is not automatically reformatted or migrated. Do not format a disk with existing data. Next steps are a QEMU reboot-persistence test on a dedicated blank filesystem image, shell/files-app integration, crash-consistent metadata updates, fragmentation handling, and migration of desktop preferences into a normal configuration file.

## Next storage work

1. Exercise SXFS on a dedicated blank QEMU disk and verify files after reboot.
2. Mount the filesystem during boot and expose it to the terminal and Files app.
3. Move desktop preferences from the reserved raw sector into a user configuration file.
4. Add crash-consistent metadata journaling, fragmentation handling, and larger directory/catalogue support.
5. Add AHCI error recovery, multiple command slots, queued I/O, LBA48, and support for additional storage controllers.
