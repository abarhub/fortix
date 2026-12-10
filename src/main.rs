use std::fs;
use std::io::{self, BufRead, Write};

const MAGIC: &[u8; 4] = b"PFS\0";
const DEFAULT_PATH: &str = "part.fs";

struct FileEntry {
    name: String,
    content: Vec<u8>,
}

struct Partition {
    files: Vec<FileEntry>,
}

impl Partition {
    fn load(path: &str) -> Partition {
        match fs::read(path) {
            Ok(data) => Self::deserialize(&data),
            Err(_) => Partition { files: Vec::new() },
        }
    }

    fn save(&self, path: &str) {
        fs::write(path, self.serialize()).expect("failed to write partition file");
    }

    fn serialize(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&(self.files.len() as u32).to_le_bytes());
        for f in &self.files {
            let name = f.name.as_bytes();
            buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
            buf.extend_from_slice(name);
            buf.extend_from_slice(&(f.content.len() as u32).to_le_bytes());
            buf.extend_from_slice(&f.content);
        }
        buf
    }

    fn deserialize(data: &[u8]) -> Partition {
        if data.len() < 8 || &data[0..4] != MAGIC {
            return Partition { files: Vec::new() };
        }
        let count = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let mut files = Vec::with_capacity(count);
        let mut pos = 8;
        for _ in 0..count {
            let nlen = u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap()) as usize;
            pos += 2;
            let name = String::from_utf8_lossy(&data[pos..pos + nlen]).to_string();
            pos += nlen;
            let clen = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            let content = data[pos..pos + clen].to_vec();
            pos += clen;
            files.push(FileEntry { name, content });
        }
        Partition { files }
    }

    fn list(&self) {
        for f in &self.files {
            println!("{}", f.name);
        }
    }

    fn cat(&self, name: &str) {
        match self.files.iter().find(|f| f.name == name) {
            Some(f) => {
                io::stdout().write_all(&f.content).unwrap();
                if !f.content.ends_with(b"\n") {
                    println!();
                }
            }
            None => eprintln!("cat: {}: file not found", name),
        }
    }

    fn write_file(&mut self, name: &str, content: &[u8]) {
        if let Some(f) = self.files.iter_mut().find(|f| f.name == name) {
            f.content = content.to_vec();
        } else {
            self.files.push(FileEntry {
                name: name.to_string(),
                content: content.to_vec(),
            });
        }
    }
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| DEFAULT_PATH.to_string());
    let mut part = Partition::load(&path);
    let stdin = io::stdin();

    print!("> ");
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
        } else if cmd == "ls" {
            part.list();
        } else if let Some(rest) = cmd.strip_prefix("cat ") {
            part.cat(rest.trim());
        } else if let Some(rest) = cmd.strip_prefix("echo ") {
            if let Some(pos) = rest.rfind('>') {
                let filename = rest[pos + 1..].trim();
                if !filename.is_empty() {
                    let text = rest[..pos].trim_end();
                    part.write_file(filename, text.as_bytes());
                    part.save(&path);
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

        print!("> ");
        io::stdout().flush().unwrap();
    }
}
