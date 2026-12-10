mod consts;
mod crypto;
mod filesystem;
mod inode;
mod utils;

use std::io::{self, BufRead, Write};

use consts::DEFAULT_PATH;
use filesystem::Filesystem;
use utils::normalize;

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
