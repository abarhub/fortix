use std::fs;
use std::io::{self, BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 4] = b"PFS2";
const DEFAULT_PATH: &str = "part.fs";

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

struct FileEntry {
    name: String,
    created: u64,
    modified: u64,
    content: Vec<u8>,
}

struct Partition {
    files: Vec<FileEntry>,
    salt: [u8; 16],
}

impl Partition {
    fn load(path: &str, password: &str) -> Result<Partition, String> {
        let data = match fs::read(path) {
            Ok(d) => d,
            Err(_) => {
                return Ok(Partition { files: Vec::new(), salt: rand_bytes() });
            }
        };
        if data.len() < 48 || &data[0..4] != MAGIC {
            return Err("invalid partition file".to_string());
        }
        let salt: [u8; 16] = data[4..20].try_into().unwrap();
        let nonce = Nonce::from_slice(&data[20..32]);
        let ciphertext = &data[32..];

        let key = derive_key(&salt, password);
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));

        let plaintext = cipher.decrypt(nonce, ciphertext)
            .map_err(|_| "wrong password or corrupted file".to_string())?;

        Ok(Partition { files: Self::deserialize_data(&plaintext), salt })
    }

    fn save(&self, path: &str, password: &str) {
        let plaintext = self.serialize_data();
        let key = derive_key(&self.salt, password);
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));

        let nonce_bytes: [u8; 12] = rand_bytes();
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher.encrypt(nonce, plaintext.as_ref()).expect("encryption failed");

        let mut buf = Vec::with_capacity(4 + 16 + 12 + ciphertext.len());
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&self.salt);
        buf.extend_from_slice(&nonce_bytes);
        buf.extend_from_slice(&ciphertext);

        fs::write(path, buf).expect("failed to write partition file");
    }

    fn serialize_data(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&(self.files.len() as u32).to_le_bytes());
        for f in &self.files {
            let name = f.name.as_bytes();
            buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
            buf.extend_from_slice(name);
            buf.extend_from_slice(&f.created.to_le_bytes());
            buf.extend_from_slice(&f.modified.to_le_bytes());
            buf.extend_from_slice(&(f.content.len() as u32).to_le_bytes());
            buf.extend_from_slice(&f.content);
        }
        buf
    }

    fn deserialize_data(data: &[u8]) -> Vec<FileEntry> {
        if data.len() < 4 {
            return Vec::new();
        }
        let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
        let mut files = Vec::with_capacity(count);
        let mut pos = 4;
        for _ in 0..count {
            let nlen = u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap()) as usize;
            pos += 2;
            let name = String::from_utf8_lossy(&data[pos..pos + nlen]).to_string();
            pos += nlen;
            let created = u64::from_le_bytes(data[pos..pos + 8].try_into().unwrap());
            pos += 8;
            let modified = u64::from_le_bytes(data[pos..pos + 8].try_into().unwrap());
            pos += 8;
            let clen = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            let content = data[pos..pos + clen].to_vec();
            pos += clen;
            files.push(FileEntry { name, created, modified, content });
        }
        files
    }

    fn list(&self, cwd: &str) {
        let mut entries: Vec<(String, Option<u64>)> = Vec::new();
        for f in &self.files {
            if let Some(rest) = f.name.strip_prefix(cwd) {
                if rest.is_empty() {
                    continue;
                }
                if let Some(slash) = rest.find('/') {
                    let dir_name = format!("{}/", &rest[..slash]);
                    if !entries.iter().any(|(n, _)| n == &dir_name) {
                        let dir_prefix = format!("{}{}", cwd, &rest[..=slash]);
                        let latest = self.files.iter()
                            .filter(|f2| f2.name.starts_with(&dir_prefix))
                            .map(|f2| f2.modified)
                            .max();
                        entries.push((dir_name, latest));
                    }
                } else {
                    entries.push((rest.to_string(), Some(f.modified)));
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

    fn cat(&self, path: &str) {
        match self.files.iter().find(|f| f.name == path) {
            Some(f) => {
                io::stdout().write_all(&f.content).unwrap();
                if !f.content.ends_with(b"\n") {
                    println!();
                }
            }
            None => eprintln!("cat: {}: file not found", path),
        }
    }

    fn write_file(&mut self, path: &str, content: &[u8]) {
        let ts = now();
        if let Some(f) = self.files.iter_mut().find(|f| f.name == path) {
            f.content = content.to_vec();
            f.modified = ts;
        } else {
            self.files.push(FileEntry {
                name: path.to_string(),
                created: ts,
                modified: ts,
                content: content.to_vec(),
            });
        }
    }
}

fn main() {
    let disk = std::env::args().nth(1).unwrap_or_else(|| DEFAULT_PATH.to_string());

    eprint!("Password: ");
    io::stderr().flush().unwrap();
    let mut password = String::new();
    io::stdin().read_line(&mut password).unwrap();
    let password = password.trim_end().to_string();

    let mut part = match Partition::load(&disk, &password) {
        Ok(p) => p,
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
            part.list(&cwd);
        } else if let Some(rest) = cmd.strip_prefix("cd ") {
            let target = rest.trim();
            let mut new_dir = normalize(&cwd, target);
            if !new_dir.ends_with('/') {
                new_dir.push('/');
            }
            cwd = new_dir;
        } else if let Some(rest) = cmd.strip_prefix("cat ") {
            let path = normalize(&cwd, rest.trim());
            part.cat(&path);
        } else if let Some(rest) = cmd.strip_prefix("echo ") {
            if let Some(pos) = rest.rfind('>') {
                let filename = rest[pos + 1..].trim();
                if !filename.is_empty() {
                    let text = rest[..pos].trim_end();
                    let path = normalize(&cwd, filename);
                    part.write_file(&path, text.as_bytes());
                    part.save(&disk, &password);
                } else {
                    println!("{}", rest);
                }
            } else {
                println!("{}", rest);
            }
        } else if cmd == "echo" {
            println!();
        } else {
            eprintln!("{}: command not found", cmd.split_whitespace().next().unwrap_or(cmd));
        }

        print!("{}> ", cwd);
        io::stdout().flush().unwrap();
    }
}
