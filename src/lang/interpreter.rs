use std::collections::HashMap;

use crate::filesystem::Filesystem;
use crate::utils::normalize;

use super::ast::*;
use super::value::Value;

pub struct Interpreter {
    pub variables: HashMap<String, Value>,
    pub should_exit: bool,
}

impl Interpreter {
    pub fn new() -> Self {
        Interpreter {
            variables: HashMap::new(),
            should_exit: false,
        }
    }

    pub fn exec(
        &mut self,
        stmts: &[Stmt],
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) {
        for stmt in stmts {
            self.exec_stmt(stmt, fs, cwd, disk_path, password, None);
            if self.should_exit {
                break;
            }
        }
    }

    fn exec_block(
        &mut self,
        block: &[Stmt],
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) {
        for stmt in block {
            self.exec_stmt(stmt, fs, cwd, disk_path, password, None);
            if self.should_exit {
                break;
            }
        }
    }

    fn exec_stmt(
        &mut self,
        stmt: &Stmt,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
        input: Option<&str>,
    ) -> String {
        match stmt {
            Stmt::Assign { name, value } => {
                match self.eval_expr(value) {
                    Ok(val) => {
                        self.variables.insert(name.clone(), val);
                    }
                    Err(e) => eprintln!("erreur: {}", e),
                }
                String::new()
            }
            Stmt::Pipeline(pipeline) => {
                self.exec_pipeline(pipeline, fs, cwd, disk_path, password, input)
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
            } => {
                match self.eval_expr(cond) {
                    Ok(val) => {
                        if val.is_truthy() {
                            self.exec_block(then_block, fs, cwd, disk_path, password);
                        } else if let Some(eb) = else_block {
                            self.exec_block(eb, fs, cwd, disk_path, password);
                        }
                    }
                    Err(e) => eprintln!("erreur: {}", e),
                }
                String::new()
            }
            Stmt::For {
                var,
                from,
                to,
                body,
            } => {
                let from_val = match self.eval_expr(from).and_then(|v| v.as_int()) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("erreur: {}", e);
                        return String::new();
                    }
                };
                let to_val = match self.eval_expr(to).and_then(|v| v.as_int()) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("erreur: {}", e);
                        return String::new();
                    }
                };
                for i in from_val..=to_val {
                    self.variables.insert(var.clone(), Value::Int(i));
                    self.exec_block(body, fs, cwd, disk_path, password);
                    if self.should_exit {
                        break;
                    }
                }
                String::new()
            }
            Stmt::While { cond, body } => {
                loop {
                    match self.eval_expr(cond) {
                        Ok(val) => {
                            if !val.is_truthy() {
                                break;
                            }
                        }
                        Err(e) => {
                            eprintln!("erreur: {}", e);
                            break;
                        }
                    }
                    self.exec_block(body, fs, cwd, disk_path, password);
                    if self.should_exit {
                        break;
                    }
                }
                String::new()
            }
        }
    }

    // --- pipeline execution ---

    fn exec_pipeline(
        &mut self,
        pipeline: &Pipeline,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
        input: Option<&str>,
    ) -> String {
        let mut current_input = input.map(|s| s.to_string());

        for cmd in &pipeline.commands {
            let output = self.exec_command(cmd, fs, cwd, disk_path, password, current_input.as_deref());
            current_input = Some(output);
        }

        let output = current_input.unwrap_or_default();

        if let Some(redirect) = &pipeline.redirect {
            let target = self.resolve_redirect_target(&redirect.target);
            let path = normalize(cwd, &target);
            if redirect.append {
                let mut existing = match fs.find(&path) {
                    Some(ino) => String::from_utf8_lossy(&fs.read_file_data(ino)).to_string(),
                    None => String::new(),
                };
                existing.push_str(&output);
                fs.write_file(&path, existing.as_bytes());
            } else {
                fs.write_file(&path, output.as_bytes());
            }
            fs.save(disk_path, password);
            String::new()
        } else {
            if !output.is_empty() {
                print!("{}", output);
                if !output.ends_with('\n') {
                    println!();
                }
            }
            output
        }
    }

    fn resolve_redirect_target(&self, target: &str) -> String {
        if target.contains('$') {
            self.interpolate(target)
        } else {
            target.to_string()
        }
    }

    // --- command execution ---

    fn exec_command(
        &mut self,
        cmd: &Command,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
        input: Option<&str>,
    ) -> String {
        let args: Vec<String> = cmd.args.iter().map(|a| self.resolve_arg(a)).collect();

        match cmd.name.as_str() {
            "echo" => {
                let text = args.join(" ");
                format!("{}\n", text)
            }
            "cat" => {
                if args.is_empty() {
                    input.unwrap_or("").to_string()
                } else {
                    let path = normalize(cwd, &args[0]);
                    fs.cat_str(&path)
                }
            }
            "ls" => fs.list_str(cwd),
            "cd" => {
                if let Some(target) = args.first() {
                    let mut new_dir = normalize(cwd, target);
                    if !new_dir.ends_with('/') {
                        new_dir.push('/');
                    }
                    *cwd = new_dir;
                }
                String::new()
            }
            "pwd" => format!("{}\n", cwd),
            "rm" => {
                if let Some(target) = args.first() {
                    let path = normalize(cwd, target);
                    if fs.rm(&path) {
                        fs.save(disk_path, password);
                    }
                } else {
                    eprintln!("rm: argument manquant");
                }
                String::new()
            }
            "exit" => {
                self.should_exit = true;
                String::new()
            }
            other => format!("{}: commande introuvable\n", other),
        }
    }

    // --- argument resolution ---

    fn resolve_arg(&self, arg: &Arg) -> String {
        match arg {
            Arg::Word(w) => w.clone(),
            Arg::Str(s) => s.clone(),
            Arg::InterpStr(s) => self.interpolate(s),
            Arg::Var(name) => self.get_var(name).to_string(),
            Arg::Expr(expr) => match self.eval_expr(expr) {
                Ok(val) => val.to_string(),
                Err(e) => {
                    eprintln!("erreur: {}", e);
                    String::new()
                }
            },
        }
    }

    // --- expression evaluation ---

    fn eval_expr(&self, expr: &Expr) -> Result<Value, String> {
        match expr {
            Expr::Int(n) => Ok(Value::Int(*n)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::InterpStr(s) => Ok(Value::Str(self.interpolate(s))),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Var(name) => Ok(self.get_var(name)),
            Expr::BinOp { left, op, right } => {
                let lv = self.eval_expr(left)?;
                // short-circuit for and/or
                match op {
                    BinOp::And => {
                        return if !lv.is_truthy() {
                            Ok(Value::Bool(false))
                        } else {
                            let rv = self.eval_expr(right)?;
                            Ok(Value::Bool(rv.is_truthy()))
                        };
                    }
                    BinOp::Or => {
                        return if lv.is_truthy() {
                            Ok(Value::Bool(true))
                        } else {
                            let rv = self.eval_expr(right)?;
                            Ok(Value::Bool(rv.is_truthy()))
                        };
                    }
                    _ => {}
                }
                let rv = self.eval_expr(right)?;
                match op {
                    BinOp::Add => lv.add(&rv),
                    BinOp::Sub => lv.sub(&rv),
                    BinOp::Mul => lv.mul(&rv),
                    BinOp::Div => lv.div(&rv),
                    BinOp::Mod => lv.modulo(&rv),
                    BinOp::Eq => lv.eq_val(&rv).map(Value::Bool),
                    BinOp::Ne => lv.eq_val(&rv).map(|b| Value::Bool(!b)),
                    BinOp::Gt => lv
                        .compare(&rv)
                        .map(|o| Value::Bool(o == std::cmp::Ordering::Greater)),
                    BinOp::Lt => lv
                        .compare(&rv)
                        .map(|o| Value::Bool(o == std::cmp::Ordering::Less)),
                    BinOp::Ge => lv
                        .compare(&rv)
                        .map(|o| Value::Bool(o != std::cmp::Ordering::Less)),
                    BinOp::Le => lv
                        .compare(&rv)
                        .map(|o| Value::Bool(o != std::cmp::Ordering::Greater)),
                    BinOp::And | BinOp::Or => unreachable!(),
                }
            }
            Expr::UnaryOp { op, operand } => {
                let val = self.eval_expr(operand)?;
                match op {
                    UnaryOp::Neg => val.neg(),
                    UnaryOp::Not => Ok(Value::Bool(!val.is_truthy())),
                }
            }
        }
    }

    // --- helpers ---

    fn get_var(&self, name: &str) -> Value {
        self.variables
            .get(name)
            .cloned()
            .unwrap_or(Value::Str(String::new()))
    }

    fn interpolate(&self, s: &str) -> String {
        let mut result = String::new();
        let chars: Vec<char> = s.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '$' {
                i += 1;
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                if !name.is_empty() {
                    result.push_str(&self.get_var(&name).to_string());
                } else {
                    result.push('$');
                }
            } else {
                result.push(chars[i]);
                i += 1;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::lexer::Lexer;
    use crate::lang::parser::Parser;

    fn run_capture(input: &str) -> (Interpreter, Filesystem, String) {
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        let mut cwd = String::from("/");
        let tokens = Lexer::new(input).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        interp.exec(&stmts, &mut fs, &mut cwd, "", "");
        (interp, fs, cwd)
    }

    #[test]
    fn test_assign_and_read() {
        let (interp, _, _) = run_capture("x = 42");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(42)));
    }

    #[test]
    fn test_assign_expr() {
        let (interp, _, _) = run_capture("x = 10 ; y = ($x + 5)");
        assert_eq!(interp.variables.get("y"), Some(&Value::Int(15)));
    }

    #[test]
    fn test_assign_string() {
        let (interp, _, _) = run_capture(r#"name = "Alice""#);
        assert_eq!(
            interp.variables.get("name"),
            Some(&Value::Str("Alice".into()))
        );
    }

    #[test]
    fn test_for_loop() {
        let (interp, _, _) = run_capture("sum = 0 ; for i in (1..5) { sum = ($sum + $i) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(15)));
    }

    #[test]
    fn test_while_loop() {
        let (interp, _, _) = run_capture("x = 10 ; while ($x > 0) { x = ($x - 1) }");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(0)));
    }

    #[test]
    fn test_if_true() {
        let (interp, _, _) = run_capture("x = 10 ; if ($x > 5) { r = true } else { r = false }");
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_if_false() {
        let (interp, _, _) = run_capture("x = 2 ; if ($x > 5) { r = true } else { r = false }");
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(false)));
    }

    #[test]
    fn test_string_concat() {
        let (interp, _, _) = run_capture(r#"a = "hello" ; b = " world" ; c = ($a + $b)"#);
        assert_eq!(
            interp.variables.get("c"),
            Some(&Value::Str("hello world".into()))
        );
    }

    #[test]
    fn test_int_float_promotion() {
        let (interp, _, _) = run_capture("x = (10 + 0.5)");
        assert_eq!(interp.variables.get("x"), Some(&Value::Float(10.5)));
    }

    #[test]
    fn test_logical_and_or() {
        let (interp, _, _) = run_capture("x = 5 ; r = ($x > 0 and $x < 10)");
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_cd() {
        let (_, _, cwd) = run_capture("cd test");
        assert_eq!(cwd, "/test/");
    }

    #[test]
    fn test_write_and_read_file() {
        let path = std::env::temp_dir().join("pocshell_test_interp.fs");
        let path_str = path.to_str().unwrap();
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        let mut cwd = String::from("/");
        let tokens = Lexer::new(r#"echo "hello world" > test.txt"#).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        interp.exec(&stmts, &mut fs, &mut cwd, path_str, "test");
        let ino = fs.find("/test.txt").expect("file should exist");
        let data = fs.read_file_data(ino);
        assert_eq!(String::from_utf8_lossy(&data), "hello world\n");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_exit() {
        let (interp, _, _) = run_capture("exit");
        assert!(interp.should_exit);
    }

    #[test]
    fn test_interpolation() {
        let (interp, _, _) = run_capture(r#"name = "Alice" ; msg = "Bonjour $name""#);
        assert_eq!(
            interp.variables.get("msg"),
            Some(&Value::Str("Bonjour Alice".into()))
        );
    }

    #[test]
    fn test_nested_arithmetic() {
        let (interp, _, _) = run_capture("x = (((2 + 3) * 4) - 1)");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(19)));
    }

    #[test]
    fn test_unary_neg() {
        let (interp, _, _) = run_capture("x = (-5)");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(-5)));
    }

    #[test]
    fn test_modulo() {
        let (interp, _, _) = run_capture("x = (17 % 5)");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(2)));
    }

    #[test]
    fn test_not() {
        let (interp, _, _) = run_capture("x = (not true)");
        assert_eq!(interp.variables.get("x"), Some(&Value::Bool(false)));
    }
}
