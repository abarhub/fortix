mod consts;
mod crypto;
mod filesystem;
mod inode;
mod lang;
mod utils;

use std::io::{self, BufRead, Write};

use consts::DEFAULT_PATH;
use filesystem::Filesystem;
use lang::interpreter::Interpreter;
use rustyline::error::ReadlineError;
use rustyline::DefaultEditor;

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

    fs.populate_bin();

    let mut cwd = String::from("/");
    let mut interp = Interpreter::new();

    let history_path = dirs_history_path();

    match DefaultEditor::new() {
        Ok(mut rl) => {
            if let Some(ref path) = history_path {
                let _ = rl.load_history(path);
            }
            run_interactive_rustyline(&mut rl, &mut interp, &mut fs, &mut cwd, &disk_path, &password);
            if let Some(ref path) = history_path {
                let _ = rl.save_history(path);
            }
        }
        Err(_) => {
            run_interactive_fallback(&mut interp, &mut fs, &mut cwd, &disk_path, &password);
        }
    }
}

fn dirs_history_path() -> Option<String> {
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let dir = format!("{}/.pocshell", home);
        let _ = std::fs::create_dir_all(&dir);
        Some(format!("{}/history.txt", dir))
    } else {
        None
    }
}

fn run_interactive_rustyline(
    rl: &mut DefaultEditor,
    interp: &mut Interpreter,
    fs: &mut Filesystem,
    cwd: &mut String,
    disk_path: &str,
    password: &str,
) {
    let mut buffer = String::new();
    let mut brace_depth: i32 = 0;

    loop {
        let prompt = if brace_depth > 0 {
            "... ".to_string()
        } else {
            format!("{}> ", cwd)
        };

        match rl.readline(&prompt) {
            Ok(line) => {
                let trimmed = line.trim();
                if trimmed.is_empty() && brace_depth == 0 {
                    continue;
                }

                brace_depth += count_brace_depth(trimmed);

                if buffer.is_empty() {
                    buffer = trimmed.to_string();
                } else {
                    buffer.push('\n');
                    buffer.push_str(trimmed);
                }

                if brace_depth > 0 {
                    continue;
                }
                brace_depth = 0;

                if !buffer.is_empty() {
                    let _ = rl.add_history_entry(buffer.as_str());
                    if let Err(e) = lang::run(&buffer, interp, fs, cwd, disk_path, password) {
                        eprintln!("erreur: {}", e);
                    }
                }
                buffer.clear();

                if interp.should_exit {
                    break;
                }
            }
            Err(ReadlineError::Interrupted) => {
                buffer.clear();
                brace_depth = 0;
            }
            Err(ReadlineError::Eof) => break,
            Err(_) => break,
        }
    }
}

fn run_interactive_fallback(
    interp: &mut Interpreter,
    fs: &mut Filesystem,
    cwd: &mut String,
    disk_path: &str,
    password: &str,
) {
    let stdin = io::stdin();
    let mut buffer = String::new();
    let mut brace_depth: i32 = 0;

    print!("{}> ", cwd);
    io::stdout().flush().unwrap();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();

        brace_depth += count_brace_depth(trimmed);

        if buffer.is_empty() {
            buffer = trimmed.to_string();
        } else {
            buffer.push('\n');
            buffer.push_str(trimmed);
        }

        if brace_depth > 0 {
            print!("... ");
            io::stdout().flush().unwrap();
            continue;
        }
        brace_depth = 0;

        if !buffer.is_empty() {
            if let Err(e) = lang::run(&buffer, interp, fs, cwd, disk_path, password) {
                eprintln!("erreur: {}", e);
            }
        }
        buffer.clear();

        if interp.should_exit {
            break;
        }

        print!("{}> ", cwd);
        io::stdout().flush().unwrap();
    }
}

fn count_brace_depth(line: &str) -> i32 {
    let mut depth = 0i32;
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;

    for c in line.chars() {
        if escape {
            escape = false;
            continue;
        }
        if c == '\\' && in_double {
            escape = true;
            continue;
        }
        if c == '\'' && !in_double {
            in_single = !in_single;
        } else if c == '"' && !in_single {
            in_double = !in_double;
        } else if !in_single && !in_double {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                '#' => break,
                _ => {}
            }
        }
    }
    depth
}
