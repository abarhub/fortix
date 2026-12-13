use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

use crate::consts::*;
use crate::crypto::{derive_key, rand_bytes};
use crate::inode::Inode;
use crate::utils::{format_ts, now};

pub struct Filesystem {
    disk: Vec<u8>,
    salt: [u8; 16],
}

impl Filesystem {
    // ---- Block I/O ----

    fn read_block(&self, num: u32) -> [u8; BLOCK_SIZE] {
        let start = num as usize * BLOCK_SIZE;
        let mut block = [0u8; BLOCK_SIZE];
        if start + BLOCK_SIZE <= self.disk.len() {
            block.copy_from_slice(&self.disk[start..start + BLOCK_SIZE]);
        }
        block
    }

    fn write_block(&mut self, num: u32, data: &[u8; BLOCK_SIZE]) {
        let start = num as usize * BLOCK_SIZE;
        if start + BLOCK_SIZE > self.disk.len() {
            self.disk.resize(start + BLOCK_SIZE, 0);
        }
        self.disk[start..start + BLOCK_SIZE].copy_from_slice(data);
    }

    fn ensure_blocks(&mut self, min_blocks: u32) {
        let needed = min_blocks as usize * BLOCK_SIZE;
        if self.disk.len() < needed {
            self.disk.resize(needed, 0);
        }
    }

    // ---- Superblock accessors ----

    pub fn data_start(&self) -> u32 {
        let sb = self.read_block(SB_BLOCK);
        u32::from_le_bytes(sb[16..20].try_into().unwrap())
    }

    pub fn inode_count(&self) -> u32 {
        let sb = self.read_block(SB_BLOCK);
        u32::from_le_bytes(sb[12..16].try_into().unwrap())
    }

    // ---- Bitmap operations ----

    fn bmp_get(&self, bmp_block: u32, idx: u32) -> bool {
        let block = self.read_block(bmp_block);
        let byte = idx as usize / 8;
        let bit = idx as usize % 8;
        byte < BLOCK_SIZE && block[byte] & (1 << bit) != 0
    }

    fn bmp_set(&mut self, bmp_block: u32, idx: u32, val: bool) {
        let mut block = self.read_block(bmp_block);
        let byte = idx as usize / 8;
        let bit = idx as usize % 8;
        if byte < BLOCK_SIZE {
            if val {
                block[byte] |= 1 << bit;
            } else {
                block[byte] &= !(1 << bit);
            }
            self.write_block(bmp_block, &block);
        }
    }

    // ---- Inode I/O ----

    fn read_inode(&self, idx: u32) -> Inode {
        let block_num = INODE_TABLE_START + idx / INODES_PER_BLOCK as u32;
        let off = (idx as usize % INODES_PER_BLOCK) * INODE_SIZE;
        let block = self.read_block(block_num);
        Inode::from_bytes(&block[off..off + INODE_SIZE])
    }

    fn write_inode(&mut self, idx: u32, inode: &Inode) {
        let block_num = INODE_TABLE_START + idx / INODES_PER_BLOCK as u32;
        let off = (idx as usize % INODES_PER_BLOCK) * INODE_SIZE;
        let mut block = self.read_block(block_num);
        block[off..off + INODE_SIZE].copy_from_slice(&inode.to_bytes());
        self.write_block(block_num, &block);
    }

    fn alloc_inode(&mut self) -> Option<u32> {
        let count = self.inode_count();
        for i in 0..count {
            if !self.bmp_get(INODE_BMP_BLOCK, i) {
                self.bmp_set(INODE_BMP_BLOCK, i, true);
                return Some(i);
            }
        }
        None
    }

    fn free_inode(&mut self, idx: u32) {
        self.bmp_set(INODE_BMP_BLOCK, idx, false);
        self.write_inode(idx, &Inode::empty());
    }

    // ---- Data block allocation ----

    fn alloc_data_block(&mut self) -> u32 {
        let ds = self.data_start();
        let max_bits = (BLOCK_SIZE * 8) as u32;
        for i in 0..max_bits {
            if !self.bmp_get(DATA_BMP_BLOCK, i) {
                self.bmp_set(DATA_BMP_BLOCK, i, true);
                let phys = ds + i;
                self.ensure_blocks(phys + 1);
                return phys;
            }
        }
        panic!("filesystem full");
    }

    fn free_data_block(&mut self, phys: u32) {
        let ds = self.data_start();
        if phys >= ds {
            self.bmp_set(DATA_BMP_BLOCK, phys - ds, false);
        }
    }

    fn free_file_blocks(&mut self, ino_idx: u32) {
        let inode = self.read_inode(ino_idx);
        for i in 0..DIRECT_BLOCKS {
            if inode.direct[i] != NULL_BLOCK {
                self.free_data_block(inode.direct[i]);
            }
        }
        if inode.indirect != NULL_BLOCK {
            let ind = self.read_block(inode.indirect);
            for i in 0..(BLOCK_SIZE / 4) {
                let ptr = u32::from_le_bytes(ind[i * 4..(i + 1) * 4].try_into().unwrap());
                if ptr != NULL_BLOCK {
                    self.free_data_block(ptr);
                }
            }
            self.free_data_block(inode.indirect);
        }
    }

    // ---- File data read/write ----

    pub fn read_file_data(&self, ino_idx: u32) -> Vec<u8> {
        let inode = self.read_inode(ino_idx);
        let mut data = Vec::with_capacity(inode.size as usize);
        let mut remaining = inode.size as usize;

        for i in 0..DIRECT_BLOCKS {
            if remaining == 0 { break; }
            if inode.direct[i] == NULL_BLOCK { break; }
            let block = self.read_block(inode.direct[i]);
            let n = remaining.min(BLOCK_SIZE);
            data.extend_from_slice(&block[..n]);
            remaining -= n;
        }

        if remaining > 0 && inode.indirect != NULL_BLOCK {
            let ind = self.read_block(inode.indirect);
            for i in 0..(BLOCK_SIZE / 4) {
                if remaining == 0 { break; }
                let ptr = u32::from_le_bytes(ind[i * 4..(i + 1) * 4].try_into().unwrap());
                if ptr == NULL_BLOCK { break; }
                let block = self.read_block(ptr);
                let n = remaining.min(BLOCK_SIZE);
                data.extend_from_slice(&block[..n]);
                remaining -= n;
            }
        }
        data
    }

    fn write_file_data(&mut self, ino_idx: u32, content: &[u8]) {
        let mut ptrs: Vec<u32> = Vec::new();
        for chunk in content.chunks(BLOCK_SIZE) {
            let blk = self.alloc_data_block();
            let mut block_data = [0u8; BLOCK_SIZE];
            block_data[..chunk.len()].copy_from_slice(chunk);
            self.write_block(blk, &block_data);
            ptrs.push(blk);
        }

        let mut inode = self.read_inode(ino_idx);
        inode.size = content.len() as u32;

        for i in 0..DIRECT_BLOCKS {
            inode.direct[i] = if i < ptrs.len() { ptrs[i] } else { NULL_BLOCK };
        }

        if ptrs.len() > DIRECT_BLOCKS {
            let ind_blk = self.alloc_data_block();
            let mut ind_data = [0u8; BLOCK_SIZE];
            for i in 0..(BLOCK_SIZE / 4) {
                let val = if i < ptrs.len() - DIRECT_BLOCKS {
                    ptrs[DIRECT_BLOCKS + i]
                } else {
                    NULL_BLOCK
                };
                ind_data[i * 4..(i + 1) * 4].copy_from_slice(&val.to_le_bytes());
            }
            self.write_block(ind_blk, &ind_data);
            inode.indirect = ind_blk;
        } else {
            inode.indirect = NULL_BLOCK;
        }

        self.write_inode(ino_idx, &inode);
    }

    // ---- High-level file operations ----

    pub fn find(&self, path: &str) -> Option<u32> {
        let count = self.inode_count();
        for i in 0..count {
            if self.bmp_get(INODE_BMP_BLOCK, i) {
                let inode = self.read_inode(i);
                if inode.in_use && inode.name == path {
                    return Some(i);
                }
            }
        }
        None
    }

    pub fn write_file(&mut self, path: &str, content: &[u8]) {
        let ts = now();

        let ino_idx = if let Some(idx) = self.find(path) {
            self.free_file_blocks(idx);
            idx
        } else {
            let idx = self.alloc_inode().expect("no free inodes");
            let inode = Inode {
                in_use: true,
                name: path.to_string(),
                size: 0,
                created: ts,
                modified: ts,
                direct: [NULL_BLOCK; DIRECT_BLOCKS],
                indirect: NULL_BLOCK,
            };
            self.write_inode(idx, &inode);
            idx
        };

        self.write_file_data(ino_idx, content);

        let mut inode = self.read_inode(ino_idx);
        inode.modified = ts;
        self.write_inode(ino_idx, &inode);
    }

    pub fn rm(&mut self, path: &str) -> bool {
        match self.find(path) {
            Some(ino) => {
                self.free_file_blocks(ino);
                self.free_inode(ino);
                true
            }
            None => {
                eprintln!("rm: {}: file not found", path);
                false
            }
        }
    }

    pub fn cat_str(&self, path: &str) -> String {
        match self.find(path) {
            Some(ino) => {
                let data = self.read_file_data(ino);
                let s = String::from_utf8_lossy(&data).to_string();
                if s.ends_with('\n') { s } else { format!("{}\n", s) }
            }
            None => format!("cat: {}: fichier introuvable\n", path),
        }
    }

    pub fn list_entries(&self, cwd: &str) -> Vec<(String, Option<u64>, Option<u64>)> {
        let count = self.inode_count();
        let mut entries: Vec<(String, Option<u64>, Option<u64>)> = Vec::new();

        for i in 0..count {
            if !self.bmp_get(INODE_BMP_BLOCK, i) { continue; }
            let inode = self.read_inode(i);
            if !inode.in_use { continue; }

            if let Some(rest) = inode.name.strip_prefix(cwd) {
                if rest.is_empty() { continue; }
                if let Some(slash) = rest.find('/') {
                    let dir_name = format!("{}/", &rest[..slash]);
                    if !entries.iter().any(|(n, _, _)| n == &dir_name) {
                        let dir_prefix = format!("{}{}", cwd, &rest[..=slash]);
                        let mut latest: Option<u64> = None;
                        let mut total_size: u64 = 0;
                        for j in 0..count {
                            if !self.bmp_get(INODE_BMP_BLOCK, j) { continue; }
                            let ino2 = self.read_inode(j);
                            if ino2.in_use && ino2.name.starts_with(&dir_prefix) {
                                latest = Some(match latest {
                                    Some(l) => l.max(ino2.modified),
                                    None => ino2.modified,
                                });
                                total_size += ino2.size as u64;
                            }
                        }
                        entries.push((dir_name, latest, Some(total_size)));
                    }
                } else {
                    entries.push((rest.to_string(), Some(inode.modified), Some(inode.size as u64)));
                }
            }
        }
        entries
    }

    pub fn list_str(&self, cwd: &str) -> String {
        let entries = self.list_entries(cwd);
        let mut output = String::new();
        for (name, modified, _) in &entries {
            match modified {
                Some(ts) => output.push_str(&format!("{}  {}\n", format_ts(*ts), name)),
                None => output.push_str(&format!("{:>16}  {}\n", "", name)),
            }
        }
        output
    }

    pub fn list_long(&self, cwd: &str) -> String {
        let entries = self.list_entries(cwd);
        let mut output = String::new();
        for (name, modified, size) in &entries {
            let sz = size.unwrap_or(0);
            let is_dir = name.ends_with('/');
            let kind = if is_dir { "d" } else { "-" };
            match modified {
                Some(ts) => output.push_str(&format!("{} {:>8}  {}  {}\n", kind, sz, format_ts(*ts), name)),
                None => output.push_str(&format!("{} {:>8}  {:>16}  {}\n", kind, sz, "", name)),
            }
        }
        output
    }


    // ---- Persistence ----

    pub fn create() -> Filesystem {
        let inode_table_blocks =
            (INITIAL_INODES as usize + INODES_PER_BLOCK - 1) / INODES_PER_BLOCK;
        let data_start = INODE_TABLE_START as u32 + inode_table_blocks as u32;
        let total_blocks = data_start;

        let mut fs = Filesystem {
            disk: vec![0u8; total_blocks as usize * BLOCK_SIZE],
            salt: rand_bytes(),
        };

        let mut sb = [0u8; BLOCK_SIZE];
        sb[0..4].copy_from_slice(FS_MAGIC);
        sb[4..8].copy_from_slice(&(BLOCK_SIZE as u32).to_le_bytes());
        sb[8..12].copy_from_slice(&total_blocks.to_le_bytes());
        sb[12..16].copy_from_slice(&INITIAL_INODES.to_le_bytes());
        sb[16..20].copy_from_slice(&data_start.to_le_bytes());
        fs.write_block(SB_BLOCK, &sb);

        for i in 0..INITIAL_INODES {
            fs.write_inode(i, &Inode::empty());
        }

        fs
    }

    pub fn load(path: &str, password: &str) -> Result<Filesystem, String> {
        let file_data = match std::fs::read(path) {
            Ok(d) => d,
            Err(_) => return Ok(Self::create()),
        };
        if file_data.len() < 48 || &file_data[0..4] != ENC_MAGIC {
            return Err("invalid partition file".to_string());
        }
        let salt: [u8; 16] = file_data[4..20].try_into().unwrap();
        let nonce = Nonce::from_slice(&file_data[20..32]);
        let ciphertext = &file_data[32..];

        let key = derive_key(&salt, password);
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));

        let disk = cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| "wrong password or corrupted file".to_string())?;

        if disk.len() < BLOCK_SIZE || &disk[0..4] != FS_MAGIC {
            return Err("invalid filesystem data".to_string());
        }

        Ok(Filesystem { disk, salt })
    }

    pub fn save(&self, path: &str, password: &str) {
        let key = derive_key(&self.salt, password);
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));

        let nonce_bytes: [u8; 12] = rand_bytes();
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(nonce, self.disk.as_ref())
            .expect("encryption failed");

        let mut buf = Vec::with_capacity(4 + 16 + 12 + ciphertext.len());
        buf.extend_from_slice(ENC_MAGIC);
        buf.extend_from_slice(&self.salt);
        buf.extend_from_slice(&nonce_bytes);
        buf.extend_from_slice(&ciphertext);

        std::fs::write(path, buf).expect("failed to write partition file");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_filesystem() {
        let fs = Filesystem::create();
        assert_eq!(fs.inode_count(), INITIAL_INODES);
        assert_eq!(fs.data_start(), INODE_TABLE_START + INITIAL_INODES / INODES_PER_BLOCK as u32);
        let sb = fs.read_block(SB_BLOCK);
        assert_eq!(&sb[0..4], FS_MAGIC);
    }

    #[test]
    fn test_write_and_read_file() {
        let mut fs = Filesystem::create();
        fs.write_file("/hello.txt", b"hello world");

        let ino = fs.find("/hello.txt").expect("file not found");
        let data = fs.read_file_data(ino);
        assert_eq!(data, b"hello world");
    }

    #[test]
    fn test_overwrite_file() {
        let mut fs = Filesystem::create();
        fs.write_file("/f.txt", b"first");
        fs.write_file("/f.txt", b"second");

        let ino = fs.find("/f.txt").unwrap();
        let data = fs.read_file_data(ino);
        assert_eq!(data, b"second");
    }

    #[test]
    fn test_rm_file() {
        let mut fs = Filesystem::create();
        fs.write_file("/delete_me.txt", b"gone");
        assert!(fs.find("/delete_me.txt").is_some());

        assert!(fs.rm("/delete_me.txt"));
        assert!(fs.find("/delete_me.txt").is_none());
    }

    #[test]
    fn test_rm_nonexistent() {
        let mut fs = Filesystem::create();
        assert!(!fs.rm("/nope.txt"));
    }

    #[test]
    fn test_find_nonexistent() {
        let fs = Filesystem::create();
        assert!(fs.find("/nope.txt").is_none());
    }

    #[test]
    fn test_multiple_files() {
        let mut fs = Filesystem::create();
        fs.write_file("/a.txt", b"aaa");
        fs.write_file("/b.txt", b"bbb");
        fs.write_file("/dir/c.txt", b"ccc");

        assert_eq!(fs.read_file_data(fs.find("/a.txt").unwrap()), b"aaa");
        assert_eq!(fs.read_file_data(fs.find("/b.txt").unwrap()), b"bbb");
        assert_eq!(fs.read_file_data(fs.find("/dir/c.txt").unwrap()), b"ccc");
    }

    #[test]
    fn test_inode_reuse_after_rm() {
        let mut fs = Filesystem::create();
        fs.write_file("/first.txt", b"data");
        let ino1 = fs.find("/first.txt").unwrap();
        fs.rm("/first.txt");

        fs.write_file("/second.txt", b"data2");
        let ino2 = fs.find("/second.txt").unwrap();
        assert_eq!(ino1, ino2);
    }

    #[test]
    fn test_block_reuse_after_rm() {
        let mut fs = Filesystem::create();
        let initial_disk_len = fs.disk.len();

        fs.write_file("/tmp.txt", b"some content");
        let grown_len = fs.disk.len();
        assert!(grown_len > initial_disk_len);

        fs.rm("/tmp.txt");
        fs.write_file("/new.txt", b"new content");
        assert_eq!(fs.disk.len(), grown_len);
    }

    #[test]
    fn test_large_file_uses_indirect() {
        let mut fs = Filesystem::create();
        let content = vec![0x42u8; BLOCK_SIZE * 12];
        fs.write_file("/big.bin", &content);

        let ino_idx = fs.find("/big.bin").unwrap();
        let inode = fs.read_inode(ino_idx);
        assert_ne!(inode.indirect, NULL_BLOCK);

        let data = fs.read_file_data(ino_idx);
        assert_eq!(data, content);
    }

    #[test]
    fn test_empty_file() {
        let mut fs = Filesystem::create();
        fs.write_file("/empty.txt", b"");

        let ino = fs.find("/empty.txt").unwrap();
        let data = fs.read_file_data(ino);
        assert!(data.is_empty());
    }

    #[test]
    fn test_save_and_load() {
        let path = std::env::temp_dir().join("pocshell_test.fs");
        let path_str = path.to_str().unwrap();
        let password = "testpass";

        let mut fs = Filesystem::create();
        fs.write_file("/persist.txt", b"hello");
        fs.save(path_str, password);

        let fs2 = Filesystem::load(path_str, password).expect("load failed");
        let ino = fs2.find("/persist.txt").expect("file not found after reload");
        assert_eq!(fs2.read_file_data(ino), b"hello");

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_load_wrong_password() {
        let path = std::env::temp_dir().join("pocshell_test_bad.fs");
        let path_str = path.to_str().unwrap();

        let fs = Filesystem::create();
        fs.save(path_str, "correct");

        let result = Filesystem::load(path_str, "wrong");
        assert!(result.is_err());

        std::fs::remove_file(&path).ok();
    }
}
