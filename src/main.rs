use std::fs;
use std::io::{self, BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};

const FS_MAGIC: &[u8; 4] = b"PFS3";
const ENC_MAGIC: &[u8; 4] = b"EFS1";
const DEFAULT_PATH: &str = "part.fs";

const BLOCK_SIZE: usize = 512;
const INODE_SIZE: usize = 128;
const INODES_PER_BLOCK: usize = BLOCK_SIZE / INODE_SIZE;
const DIRECT_BLOCKS: usize = 10;
const MAX_NAME: usize = 54;
const NULL_BLOCK: u32 = u32::MAX;
const INITIAL_INODES: u32 = 64;

const SB_BLOCK: u32 = 0;
const INODE_BMP_BLOCK: u32 = 1;
const DATA_BMP_BLOCK: u32 = 2;
const INODE_TABLE_START: u32 = 3;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn format_ts(ts: u64) -> String {
    let secs = ts % 86400;
    let days = (ts / 86400) as i64;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, mo, d, h, m)
}

fn normalize(cwd: &str, path: &str) -> String {
    let full = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{}{}", cwd, path)
    };
    let mut parts: Vec<&str> = Vec::new();
    for p in full.split('/') {
        match p {
            "" | "." => {}
            ".." => { parts.pop(); }
            _ => parts.push(p),
        }
    }
    format!("/{}", parts.join("/"))
}

fn derive_key(salt: &[u8; 16], password: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(password.as_bytes());
    hasher.finalize().into()
}

fn rand_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::getrandom(&mut buf).expect("failed to generate random bytes");
    buf
}

// --- Inode (128 bytes on disk) ---
// Layout:
//   0:   in_use (u8)
//   1:   name_len (u8)
//   2..56:  name (54 bytes max)
//   56..60: size (u32)
//   60..68: created (u64)
//   68..76: modified (u64)
//   76..116: direct[10] (10 × u32)
//   116..120: indirect (u32)
//   120..128: padding

struct Inode {
    in_use: bool,
    name: String,
    size: u32,
    created: u64,
    modified: u64,
    direct: [u32; DIRECT_BLOCKS],
    indirect: u32,
}

impl Inode {
    fn empty() -> Self {
        Inode {
            in_use: false,
            name: String::new(),
            size: 0,
            created: 0,
            modified: 0,
            direct: [NULL_BLOCK; DIRECT_BLOCKS],
            indirect: NULL_BLOCK,
        }
    }

    fn from_bytes(data: &[u8]) -> Self {
        let in_use = data[0] != 0;
        let name_len = (data[1] as usize).min(MAX_NAME);
        let name = String::from_utf8_lossy(&data[2..2 + name_len]).to_string();
        let size = u32::from_le_bytes(data[56..60].try_into().unwrap());
        let created = u64::from_le_bytes(data[60..68].try_into().unwrap());
        let modified = u64::from_le_bytes(data[68..76].try_into().unwrap());
        let mut direct = [NULL_BLOCK; DIRECT_BLOCKS];
        for i in 0..DIRECT_BLOCKS {
            let off = 76 + i * 4;
            direct[i] = u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
        }
        let indirect = u32::from_le_bytes(data[116..120].try_into().unwrap());
        Inode { in_use, name, size, created, modified, direct, indirect }
    }

    fn to_bytes(&self) -> [u8; INODE_SIZE] {
        let mut b = [0u8; INODE_SIZE];
        b[0] = u8::from(self.in_use);
        let name_bytes = self.name.as_bytes();
        let len = name_bytes.len().min(MAX_NAME);
        b[1] = len as u8;
        b[2..2 + len].copy_from_slice(&name_bytes[..len]);
        b[56..60].copy_from_slice(&self.size.to_le_bytes());
        b[60..68].copy_from_slice(&self.created.to_le_bytes());
        b[68..76].copy_from_slice(&self.modified.to_le_bytes());
        for i in 0..DIRECT_BLOCKS {
            let off = 76 + i * 4;
            b[off..off + 4].copy_from_slice(&self.direct[i].to_le_bytes());
        }
        b[116..120].copy_from_slice(&self.indirect.to_le_bytes());
        b
    }
}

// --- Filesystem (block-based, ext2-style) ---

struct Filesystem {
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

    fn data_start(&self) -> u32 {
        let sb = self.read_block(SB_BLOCK);
        u32::from_le_bytes(sb[16..20].try_into().unwrap())
    }

    fn inode_count(&self) -> u32 {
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

    fn read_file_data(&self, ino_idx: u32) -> Vec<u8> {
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

    fn find(&self, path: &str) -> Option<u32> {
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

    fn write_file(&mut self, path: &str, content: &[u8]) {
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

    fn rm(&mut self, path: &str) -> bool {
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

    fn cat(&self, path: &str) {
        match self.find(path) {
            Some(ino) => {
                let data = self.read_file_data(ino);
                io::stdout().write_all(&data).unwrap();
                if !data.ends_with(b"\n") {
                    println!();
                }
            }
            None => eprintln!("cat: {}: file not found", path),
        }
    }

    fn list(&self, cwd: &str) {
        let count = self.inode_count();
        let mut entries: Vec<(String, Option<u64>)> = Vec::new();

        for i in 0..count {
            if !self.bmp_get(INODE_BMP_BLOCK, i) { continue; }
            let inode = self.read_inode(i);
            if !inode.in_use { continue; }

            if let Some(rest) = inode.name.strip_prefix(cwd) {
                if rest.is_empty() { continue; }
                if let Some(slash) = rest.find('/') {
                    let dir_name = format!("{}/", &rest[..slash]);
                    if !entries.iter().any(|(n, _)| n == &dir_name) {
                        let dir_prefix = format!("{}{}", cwd, &rest[..=slash]);
                        let mut latest: Option<u64> = None;
                        for j in 0..count {
                            if !self.bmp_get(INODE_BMP_BLOCK, j) { continue; }
                            let ino2 = self.read_inode(j);
                            if ino2.in_use && ino2.name.starts_with(&dir_prefix) {
                                latest = Some(match latest {
                                    Some(l) => l.max(ino2.modified),
                                    None => ino2.modified,
                                });
                            }
                        }
                        entries.push((dir_name, latest));
                    }
                } else {
                    entries.push((rest.to_string(), Some(inode.modified)));
                }
            }
        }

        for (name, modified) in &entries {
            match modified {
                Some(ts) => println!("{}  {}", format_ts(*ts), name),
                None => println!("{:>16}  {}", "", name),
            }
        }
    }

    // ---- Persistence ----

    fn create() -> Filesystem {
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

    fn load(path: &str, password: &str) -> Result<Filesystem, String> {
        let file_data = match fs::read(path) {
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

    fn save(&self, path: &str, password: &str) {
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

        fs::write(path, buf).expect("failed to write partition file");
    }
}

// ---- Shell ----

fn main() {
    let disk_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| DEFAULT_PATH.to_string());

    eprint!("Password: ");
    io::stderr().flush().unwrap();
    let mut password = String::new();
    io::stdin().read_line(&mut password).unwrap();
    let password = password.trim_end().to_string();

    let mut fs = match Filesystem::load(&disk_path, &password) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Error: {}", e);
            return;
        }
    };

    let mut cwd = String::from("/");
    let stdin = io::stdin();

    print!("{}> ", cwd);
    io::stdout().flush().unwrap();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let cmd = line.trim();

        if cmd.is_empty() {
            // nothing
        } else if cmd == "exit" {
            break;
        } else if cmd == "pwd" {
            println!("{}", cwd);
        } else if cmd == "ls" {
            fs.list(&cwd);
        } else if let Some(rest) = cmd.strip_prefix("cd ") {
            let target = rest.trim();
            let mut new_dir = normalize(&cwd, target);
            if !new_dir.ends_with('/') {
                new_dir.push('/');
            }
            cwd = new_dir;
        } else if let Some(rest) = cmd.strip_prefix("rm ") {
            let path = normalize(&cwd, rest.trim());
            if fs.rm(&path) {
                fs.save(&disk_path, &password);
            }
        } else if let Some(rest) = cmd.strip_prefix("cat ") {
            let path = normalize(&cwd, rest.trim());
            fs.cat(&path);
        } else if let Some(rest) = cmd.strip_prefix("echo ") {
            if let Some(pos) = rest.rfind('>') {
                let filename = rest[pos + 1..].trim();
                if !filename.is_empty() {
                    let text = rest[..pos].trim_end();
                    let path = normalize(&cwd, filename);
                    fs.write_file(&path, text.as_bytes());
                    fs.save(&disk_path, &password);
                } else {
                    println!("{}", rest);
                }
            } else {
                println!("{}", rest);
            }
        } else if cmd == "echo" {
            println!();
        } else {
            eprintln!(
                "{}: command not found",
                cmd.split_whitespace().next().unwrap_or(cmd)
            );
        }

        print!("{}> ", cwd);
        io::stdout().flush().unwrap();
    }
}
