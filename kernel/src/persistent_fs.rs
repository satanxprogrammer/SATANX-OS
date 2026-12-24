//! First persistent SATANX filesystem (SXFS).
//! Fixed-size metadata keeps early-kernel operation allocation-free.
//! Files use contiguous extents; directories are path records in a bounded root catalogue.
const SECTOR: usize = 512;
const BITMAP_SECTORS: u64 = 8;
const DIRECTORY_SECTORS: u64 = 8;
const BITMAP_BYTES: usize = BITMAP_SECTORS as usize * SECTOR;
const ENTRY_COUNT: usize = 64;
const ENTRY_SIZE: usize = 64;
const DIRECTORY_BYTES: usize = DIRECTORY_SECTORS as usize * SECTOR;
const DATA_START: u64 = 1 + BITMAP_SECTORS + DIRECTORY_SECTORS;
const MAX_DATA_BLOCKS: usize = BITMAP_BYTES * 8;
const PATH_BYTES: usize = 48;
const FLAG_DIRECTORY: u32 = 1;

pub trait FsDevice {
    fn block_count(&self) -> u64;
    fn read_block(&mut self, lba: u64, out: &mut [u8; SECTOR]) -> Result<(), &'static str>;
    fn write_block(&mut self, lba: u64, data: &[u8; SECTOR]) -> Result<(), &'static str>;
    fn flush(&mut self) -> Result<(), &'static str>;
}


#[derive(Clone, Copy)]
struct Entry {
    path: [u8; PATH_BYTES],
    start: u32,
    blocks: u32,
    size: u32,
    flags: u32,
}
impl Entry {
    const EMPTY: Self = Self { path: [0; PATH_BYTES], start: 0, blocks: 0, size: 0, flags: 0 };
    fn used(&self) -> bool { self.path[0] != 0 }
    fn directory(&self) -> bool { self.flags & FLAG_DIRECTORY != 0 }
    fn path(&self) -> &str {
        let n = self.path.iter().position(|b| *b == 0).unwrap_or(PATH_BYTES);
        core::str::from_utf8(&self.path[..n]).unwrap_or("")
    }
}

pub struct PersistentFs<'a, D: FsDevice> {
    device: &'a mut D,
    total_blocks: u32,
    bitmap: [u8; BITMAP_BYTES],
    entries: [Entry; ENTRY_COUNT],
}

impl<'a, D: FsDevice> PersistentFs<'a, D> {
    pub fn mount(device: &'a mut D) -> Result<Self, &'static str> {
        if device.block_count() <= DATA_START { return Err("device is too small for SXFS"); }
        let mut superblock = [0u8; SECTOR];
        device.read_block(0, &mut superblock)?;
        if &superblock[..8] != b"SXFS0001" { return Err("SXFS signature is missing"); }
        if get_u32(&superblock, 8) != 1 { return Err("unsupported SXFS version"); }
        let stored_header_crc = get_u32(&superblock, 32);
        let mut check = superblock;
        check[32..36].fill(0);
        if crc32(&check[..36]) != stored_header_crc { return Err("SXFS superblock checksum mismatch"); }
        let total_blocks = get_u32(&superblock, 12);
        let expected = device.block_count().saturating_sub(DATA_START).min(MAX_DATA_BLOCKS as u64) as u32;
        if total_blocks == 0 || total_blocks > expected { return Err("SXFS block count exceeds device bounds"); }
        if get_u32(&superblock, 16) != BITMAP_SECTORS as u32
            || get_u32(&superblock, 20) != DIRECTORY_SECTORS as u32
            || get_u32(&superblock, 24) != DATA_START as u32 {
            return Err("unsupported SXFS metadata geometry");
        }

        let mut bitmap = [0u8; BITMAP_BYTES];
        for sector in 0..BITMAP_SECTORS {
            let mut block = [0u8; SECTOR];
            device.read_block(1 + sector, &mut block)?;
            bitmap[sector as usize * SECTOR..(sector as usize + 1) * SECTOR].copy_from_slice(&block);
        }
        if crc32(&bitmap) != get_u32(&superblock, 28) { return Err("SXFS allocation bitmap checksum mismatch"); }

        let mut raw = [0u8; DIRECTORY_BYTES];
        for sector in 0..DIRECTORY_SECTORS {
            let mut block = [0u8; SECTOR];
            device.read_block(1 + BITMAP_SECTORS + sector, &mut block)?;
            raw[sector as usize * SECTOR..(sector as usize + 1) * SECTOR].copy_from_slice(&block);
        }
        if crc32(&raw) != get_u32(&superblock, 36) { return Err("SXFS directory checksum mismatch"); }
        let mut entries = [Entry::EMPTY; ENTRY_COUNT];
        for (i, entry) in entries.iter_mut().enumerate() {
            let at = i * ENTRY_SIZE;
            entry.path.copy_from_slice(&raw[at..at + PATH_BYTES]);
            entry.start = get_u32(&raw, at + 48);
            entry.blocks = get_u32(&raw, at + 52);
            entry.size = get_u32(&raw, at + 56);
            entry.flags = get_u32(&raw, at + 60);
            if entry.used() {
                Self::validate_path(entry.path()).map_err(|_| "invalid SXFS directory entry")?;
                if entry.flags & !FLAG_DIRECTORY != 0 {
                    return Err("invalid SXFS directory entry");
                }
                if entry.directory() {
                    if entry.blocks != 0 || entry.size != 0 { return Err("invalid SXFS directory record"); }
                } else if entry.blocks == 0 && entry.size != 0 {
                    return Err("invalid SXFS file extent");
                } else if entry.size as u64 > entry.blocks as u64 * SECTOR as u64 {
                    return Err("SXFS file size exceeds allocated extent");
                } else if entry.start.checked_add(entry.blocks).is_none_or(|end| end > total_blocks) {
                    return Err("SXFS file extent exceeds data region");
                }
            }
        }
        let fs = Self { device, total_blocks, bitmap, entries };
        fs.validate_tree()?;
        Ok(fs)
    }

    /// Format only if every sector in the metadata region is zero.
    /// Existing/unknown signatures and non-empty metadata are never overwritten.
    pub fn format(device: &'a mut D) -> Result<Self, &'static str> {
        if device.block_count() <= DATA_START { return Err("device is too small for SXFS"); }
        let total_blocks = device.block_count().saturating_sub(DATA_START).min(MAX_DATA_BLOCKS as u64) as u32;
        if total_blocks == 0 { return Err("device has no addressable SXFS data blocks"); }
        for lba in 0..DATA_START {
            let mut block = [0u8; SECTOR];
            device.read_block(lba, &mut block)?;
            if block.iter().any(|b| *b != 0) { return Err("SXFS format refused: metadata region is not blank"); }
        }
        let bitmap = [0u8; BITMAP_BYTES];
        let entries = [Entry::EMPTY; ENTRY_COUNT];
        let raw = [0u8; DIRECTORY_BYTES];
        let mut superblock = [0u8; SECTOR];
        superblock[..8].copy_from_slice(b"SXFS0001");
        put_u32(&mut superblock, 8, 1);
        put_u32(&mut superblock, 12, total_blocks);
        put_u32(&mut superblock, 16, BITMAP_SECTORS as u32);
        put_u32(&mut superblock, 20, DIRECTORY_SECTORS as u32);
        put_u32(&mut superblock, 24, DATA_START as u32);
        put_u32(&mut superblock, 28, crc32(&bitmap));
        put_u32(&mut superblock, 36, crc32(&raw));
        put_u32(&mut superblock, 32, 0);
        let sum = crc32(&superblock[..36]);
        put_u32(&mut superblock, 32, sum);
        device.write_block(0, &superblock)?;
        for sector in 0..BITMAP_SECTORS {
            let mut block = [0u8; SECTOR];
            block.copy_from_slice(&bitmap[sector as usize * SECTOR..(sector as usize + 1) * SECTOR]);
            device.write_block(1 + sector, &block)?;
        }
        for sector in 0..DIRECTORY_SECTORS {
            let mut block = [0u8; SECTOR];
            block.copy_from_slice(&raw[sector as usize * SECTOR..(sector as usize + 1) * SECTOR]);
            device.write_block(1 + BITMAP_SECTORS + sector, &block)?;
        }
        device.flush()?;
        Self::mount(device)
    }

    pub fn capacity_bytes(&self) -> u64 { self.total_blocks as u64 * SECTOR as u64 }
    pub fn used_blocks(&self) -> u32 {
        (0..self.total_blocks as usize).filter(|i| self.bit(*i)).count() as u32
    }
    fn bit(&self, index: usize) -> bool { self.bitmap[index / 8] & (1 << (index % 8)) != 0 }
    fn set_bit(&mut self, index: usize, value: bool) {
        if value { self.bitmap[index / 8] |= 1 << (index % 8); }
        else { self.bitmap[index / 8] &= !(1 << (index % 8)); }
    }
    fn find(&self, path: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.used() && e.path() == path)
    }
    fn validate_path(path: &str) -> Result<(), &'static str> {
        if path.len() < 2 || path.len() >= PATH_BYTES || !path.starts_with('/') || path.ends_with('/')
            || path.split('/').skip(1).any(|part| part.is_empty() || part == "." || part == "..") {
            return Err("invalid path (use an absolute path under 48 bytes)");
        }
        Ok(())
    }
    fn parent(path: &str) -> &str {
        match path.rfind('/') { Some(0) => "/", Some(i) => &path[..i], _ => "/" }
    }
    fn parent_exists(&self, path: &str) -> Result<(), &'static str> {
        let parent = Self::parent(path);
        if parent == "/" { return Ok(()); }
        let i = self.find(parent).ok_or("parent directory does not exist")?;
        if !self.entries[i].directory() { return Err("parent is not a directory"); }
        Ok(())
    }
    fn persist(&mut self) -> Result<(), &'static str> {
        let mut raw = [0u8; DIRECTORY_BYTES];
        for (i, entry) in self.entries.iter().enumerate() {
            let at = i * ENTRY_SIZE;
            raw[at..at + PATH_BYTES].copy_from_slice(&entry.path);
            put_u32(&mut raw, at + 48, entry.start);
            put_u32(&mut raw, at + 52, entry.blocks);
            put_u32(&mut raw, at + 56, entry.size);
            put_u32(&mut raw, at + 60, entry.flags);
        }
        for sector in 0..BITMAP_SECTORS {
            let mut block = [0u8; SECTOR];
            block.copy_from_slice(&self.bitmap[sector as usize * SECTOR..(sector as usize + 1) * SECTOR]);
            self.device.write_block(1 + sector, &block)?;
        }
        for sector in 0..DIRECTORY_SECTORS {
            let mut block = [0u8; SECTOR];
            block.copy_from_slice(&raw[sector as usize * SECTOR..(sector as usize + 1) * SECTOR]);
            self.device.write_block(1 + BITMAP_SECTORS + sector, &block)?;
        }
        let mut superblock = [0u8; SECTOR];
        superblock[..8].copy_from_slice(b"SXFS0001");
        put_u32(&mut superblock, 8, 1);
        put_u32(&mut superblock, 12, self.total_blocks);
        put_u32(&mut superblock, 16, BITMAP_SECTORS as u32);
        put_u32(&mut superblock, 20, DIRECTORY_SECTORS as u32);
        put_u32(&mut superblock, 24, DATA_START as u32);
        put_u32(&mut superblock, 28, crc32(&self.bitmap));
        put_u32(&mut superblock, 36, crc32(&raw));
        let header_crc = crc32(&superblock[..36]);
        put_u32(&mut superblock, 32, header_crc);
        self.device.write_block(0, &superblock)?;
        self.device.flush()
    }
    fn validate_tree(&self) -> Result<(), &'static str> {
        for entry in self.entries.iter().filter(|e| e.used()) {
            self.parent_exists(entry.path())?;
            if !entry.directory() {
                let end = entry.start.checked_add(entry.blocks).ok_or("SXFS extent overflow")?;
                for b in entry.start..end {
                    if !self.bit(b as usize) { return Err("SXFS file extent is not allocated"); }
                }
            }
        }
        for i in 0..ENTRY_COUNT {
            if !self.entries[i].used() { continue; }
            for j in i + 1..ENTRY_COUNT {
                if !self.entries[j].used() { continue; }
                if self.entries[i].path() == self.entries[j].path() {
                    return Err("duplicate SXFS path");
                }
                let a = self.entries[i];
                let b = self.entries[j];
                if !a.directory() && !b.directory() && a.blocks != 0 && b.blocks != 0 {
                    let a_end = a.start.checked_add(a.blocks).ok_or("SXFS extent overflow")?;
                    let b_end = b.start.checked_add(b.blocks).ok_or("SXFS extent overflow")?;
                    if a.start < b_end && b.start < a_end { return Err("overlapping SXFS file extents"); }
                }
            }
        }
        Ok(())
    }
    fn allocate(&mut self, blocks: u32) -> Result<u32, &'static str> {
        if blocks == 0 { return Ok(0); }
        let need = blocks as usize;
        let mut run = 0usize;
        let mut start = 0usize;
        for i in 0..self.total_blocks as usize {
            if !self.bit(i) {
                if run == 0 { start = i; }
                run += 1;
                if run == need {
                    for b in start..start + need { self.set_bit(b, true); }
                    return Ok(start as u32);
                }
            } else { run = 0; }
        }
        Err("not enough contiguous free space")
    }
    fn free_extent(&mut self, start: u32, blocks: u32) {
        for b in start..start.saturating_add(blocks) {
            if (b as usize) < self.total_blocks as usize { self.set_bit(b as usize, false); }
        }
    }
    fn add_entry(&mut self, path: &str, directory: bool) -> Result<usize, &'static str> {
        Self::validate_path(path)?;
        if self.find(path).is_some() { return Err("already exists"); }
        self.parent_exists(path)?;
        let index = self.entries.iter().position(|e| !e.used()).ok_or("directory catalogue is full")?;
        let mut entry = Entry::EMPTY;
        entry.path[..path.len()].copy_from_slice(path.as_bytes());
        entry.flags = if directory { FLAG_DIRECTORY } else { 0 };
        self.entries[index] = entry;
        Ok(index)
    }
    pub fn mkdir(&mut self, path: &str) -> Result<(), &'static str> {
        self.add_entry(path, true)?;
        self.persist()
    }
    pub fn touch(&mut self, path: &str) -> Result<(), &'static str> {
        if let Some(i) = self.find(path) {
            return if self.entries[i].directory() { Err("is a directory") } else { Ok(()) };
        }
        self.add_entry(path, false)?;
        self.persist()
    }
    pub fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), &'static str> {
        Self::validate_path(path)?;
        let blocks = data.len().div_ceil(SECTOR);
        if blocks > self.total_blocks as usize { return Err("file exceeds filesystem capacity"); }
        let existing = self.find(path);
        if existing.is_some_and(|i| self.entries[i].directory()) { return Err("is a directory"); }
        self.parent_exists(path)?;
        if existing.is_none() && self.entries.iter().all(|e| e.used()) { return Err("directory catalogue is full"); }
        if data.len() > u32::MAX as usize { return Err("file is too large"); }
        let start = self.allocate(blocks as u32)?;
        for (index, chunk) in data.chunks(SECTOR).enumerate() {
            let mut block = [0u8; SECTOR];
            block[..chunk.len()].copy_from_slice(chunk);
            if let Err(error) = self.device.write_block(DATA_START + start as u64 + index as u64, &block) {
                self.free_extent(start, blocks as u32);
                return Err(error);
            }
        }
        if let Some(i) = existing {
            let old = self.entries[i];
            self.free_extent(old.start, old.blocks);
            self.entries[i].start = start;
            self.entries[i].blocks = blocks as u32;
            self.entries[i].size = data.len() as u32;
        } else {
            let i = self.add_entry(path, false)?;
            self.entries[i].start = start;
            self.entries[i].blocks = blocks as u32;
            self.entries[i].size = data.len() as u32;
        }
        self.persist()
    }
    pub fn read_file(&mut self, path: &str, out: &mut [u8]) -> Result<usize, &'static str> {
        let i = self.find(path).ok_or("not found")?;
        let entry = self.entries[i];
        if entry.directory() { return Err("is a directory"); }
        let size = entry.size as usize;
        if out.len() < size { return Err("output buffer is too small"); }
        let mut copied = 0usize;
        for block_index in 0..entry.blocks as u64 {
            let mut block = [0u8; SECTOR];
            self.device.read_block(DATA_START + entry.start as u64 + block_index, &mut block)?;
            let count = (size - copied).min(SECTOR);
            out[copied..copied + count].copy_from_slice(&block[..count]);
            copied += count;
        }
        Ok(size)
    }
    pub fn remove(&mut self, path: &str) -> Result<(), &'static str> {
        let i = self.find(path).ok_or("not found")?;
        if self.entries[i].directory() {
            for entry in self.entries.iter().filter(|e| e.used()) {
                let candidate = entry.path();
                if candidate.len() > path.len() && candidate.starts_with(path)
                    && candidate.as_bytes().get(path.len()) == Some(&b'/') {
                    return Err("directory is not empty");
                }
            }
        } else {
            let entry = self.entries[i];
            self.free_extent(entry.start, entry.blocks);
        }
        self.entries[i] = Entry::EMPTY;
        self.persist()
    }
    pub fn list(&self, path: &str, mut emit: impl FnMut(&str, bool, u32)) -> Result<(), &'static str> {
        if path != "/" {
            let i = self.find(path).ok_or("not found")?;
            if !self.entries[i].directory() { return Err("not a directory"); }
        }
        for entry in self.entries.iter().filter(|e| e.used()) {
            let candidate = entry.path();
            let rest = if path == "/" {
                candidate.strip_prefix('/').unwrap_or("")
            } else {
                match candidate.strip_prefix(path) {
                    Some(s) if s.starts_with('/') => &s[1..],
                    _ => continue,
                }
            };
            if !rest.is_empty() && !rest.contains('/') {
                emit(rest, entry.directory(), entry.size);
            }
        }
        Ok(())
    }
}

fn get_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    struct MemDisk { blocks: Vec<[u8; SECTOR]> }
    impl MemDisk { fn new(n: usize) -> Self { Self { blocks: vec![[0; SECTOR]; n] } } }
    impl FsDevice for MemDisk {
        fn block_count(&self) -> u64 { self.blocks.len() as u64 }
        fn read_block(&mut self, lba: u64, out: &mut [u8; SECTOR]) -> Result<(), &'static str> {
            let b = self.blocks.get(lba as usize).ok_or("out of bounds")?; *out = *b; Ok(())
        }
        fn write_block(&mut self, lba: u64, data: &[u8; SECTOR]) -> Result<(), &'static str> {
            let b = self.blocks.get_mut(lba as usize).ok_or("out of bounds")?; *b = *data; Ok(())
        }
        fn flush(&mut self) -> Result<(), &'static str> { Ok(()) }
    }
    #[test] fn format_create_write_read_and_remount() {
        let mut disk = MemDisk::new(4096);
        {
            let mut fs = PersistentFs::format(&mut disk).unwrap();
            fs.mkdir("/home").unwrap();
            fs.mkdir("/home/user").unwrap();
            fs.write_file("/home/user/hello.txt", b"persistent hello").unwrap();
            let mut out = [0u8; 64];
            let n = fs.read_file("/home/user/hello.txt", &mut out).unwrap();
            assert_eq!(&out[..n], b"persistent hello");
        }
        let mut fs = PersistentFs::mount(&mut disk).unwrap();
        let mut out = [0u8; 64];
        let n = fs.read_file("/home/user/hello.txt", &mut out).unwrap();
        assert_eq!(&out[..n], b"persistent hello");
    }
    #[test] fn directories_list_and_nonempty_directory_guard() {
        let mut disk = MemDisk::new(4096);
        let mut fs = PersistentFs::format(&mut disk).unwrap();
        fs.mkdir("/docs").unwrap();
        fs.touch("/docs/a.txt").unwrap();
        assert_eq!(fs.remove("/docs"), Err("directory is not empty"));
        let mut names = [""; 4]; let mut count = 0;
        fs.list("/docs", |name, dir, _| { names[count] = if dir { "DIR" } else { name }; count += 1; }).unwrap();
        assert_eq!(count, 1);
        fs.remove("/docs/a.txt").unwrap();
        fs.remove("/docs").unwrap();
    }
    #[test] fn overwrite_delete_and_extent_reuse_survive_remount() {
        let mut disk = MemDisk::new(256);
        {
            let mut fs = PersistentFs::format(&mut disk).unwrap();
            fs.write_file("/one", b"first").unwrap();
            fs.write_file("/two", b"second").unwrap();
            fs.write_file("/one", b"replacement data").unwrap();
            assert_eq!(fs.used_blocks(), 2);
            fs.remove("/two").unwrap();
            assert_eq!(fs.used_blocks(), 1);
            fs.write_file("/three", b"third").unwrap();
        }
        let mut fs = PersistentFs::mount(&mut disk).unwrap();
        let mut out = [0u8; 64];
        let n = fs.read_file("/one", &mut out).unwrap();
        assert_eq!(&out[..n], b"replacement data");
        let n = fs.read_file("/three", &mut out).unwrap();
        assert_eq!(&out[..n], b"third");
    }
    #[test] fn refuses_unknown_nonzero_metadata_on_format() {
        let mut disk = MemDisk::new(128);
        disk.blocks[0][0] = 0xaa;
        assert!(PersistentFs::format(&mut disk).is_err());
        assert_eq!(disk.blocks[0][0], 0xaa);
    }
    #[test] fn detects_corrupt_metadata_on_mount() {
        let mut disk = MemDisk::new(128);
        PersistentFs::format(&mut disk).unwrap();
        disk.blocks[2][12] ^= 0xff;
        assert_eq!(PersistentFs::mount(&mut disk).err(), Some("SXFS allocation bitmap checksum mismatch"));
    }
    #[test] fn bounds_checks_file_reads_and_space() {
        let mut disk = MemDisk::new(64);
        let mut fs = PersistentFs::format(&mut disk).unwrap();
        fs.write_file("/a", &[7u8; 1024]).unwrap();
        let mut short = [0u8; 10];
        assert_eq!(fs.read_file("/a", &mut short), Err("output buffer is too small"));
        assert!(fs.write_file("/huge", &[1u8; 128 * 1024]).is_err());
    }
}
