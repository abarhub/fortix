pub mod ast;
pub mod interpreter;
pub mod lexer;
pub mod parser;
pub mod token;
pub mod value;

use crate::filesystem::Filesystem;

pub fn run(
    input: &str,
    interp: &mut interpreter::Interpreter,
    fs: &mut Filesystem,
    cwd: &mut String,
    disk_path: &str,
    password: &str,
) -> Result<(), String> {
    let tokens = lexer::Lexer::new(input).tokenize()?;
    let program = parser::Parser::new(tokens).parse_program()?;
    interp.exec(&program, fs, cwd, disk_path, password);
    Ok(())
}
