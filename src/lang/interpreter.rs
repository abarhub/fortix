use std::collections::HashMap;

use crate::filesystem::Filesystem;
use crate::utils::{normalize, format_ts};

use super::ast::*;
use super::lexer::Lexer;
use super::parser::Parser;
use super::value::Value;

enum PipeData {
    None,
    Text(String),
    Stream(Vec<Value>),
    Single(Value),
}

impl PipeData {
    fn to_stream(&self) -> Vec<Value> {
        match self {
            PipeData::Stream(v) => v.clone(),
            PipeData::Single(v) => vec![v.clone()],
            PipeData::Text(s) => s
                .split('\n')
                .filter(|l| !l.is_empty())
                .map(|l| Value::Str(l.to_string()))
                .collect(),
            PipeData::None => vec![],
        }
    }

    fn to_value(&self) -> Option<Value> {
        match self {
            PipeData::Stream(v) => Some(Value::Stream(v.clone())),
            PipeData::Single(v) => Some(v.clone()),
            PipeData::Text(s) if !s.is_empty() => {
                let lines: Vec<Value> = s
                    .split('\n')
                    .filter(|l| !l.is_empty())
                    .map(|l| Value::Str(l.to_string()))
                    .collect();
                Some(Value::Stream(lines))
            }
            _ => None,
        }
    }

    fn to_text(&self) -> String {
        match self {
            PipeData::Text(s) => s.clone(),
            PipeData::Stream(v) if v.is_empty() => String::new(),
            PipeData::Stream(v) => {
                let mut s = String::new();
                for val in v {
                    s.push_str(&val.to_string());
                    s.push('\n');
                }
                s
            }
            PipeData::Single(v) => format!("{}\n", v),
            PipeData::None => String::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct FnDef {
    params: Vec<Param>,
    body: Block,
}

struct FileHandle {
    content: String,
    pos: usize,
    mode: String,
    path: String,
}

pub struct Interpreter {
    pub variables: HashMap<String, Value>,
    functions: HashMap<String, FnDef>,
    pub should_exit: bool,
    returning: bool,
    return_value: Option<Value>,
    break_flag: bool,
    continue_flag: bool,
    capturing: bool,
    captured_output: String,
    last_error: Option<String>,
    try_depth: u32,
    file_handles: HashMap<i64, FileHandle>,
    next_handle_id: i64,
}

const STDLIB_MATH: &str = include_str!("../stdlib/math.psh");
const STDLIB_STR: &str = include_str!("../stdlib/str.psh");
const STDLIB_MAP: &str = include_str!("../stdlib/map.psh");
const STDLIB_LIST: &str = include_str!("../stdlib/list.psh");
const STDLIB_FS: &str = include_str!("../stdlib/fs.psh");

impl Interpreter {
    pub fn new() -> Self {
        let mut interp = Interpreter {
            variables: HashMap::new(),
            functions: HashMap::new(),
            should_exit: false,
            returning: false,
            return_value: None,
            break_flag: false,
            continue_flag: false,
            capturing: false,
            captured_output: String::new(),
            last_error: None,
            try_depth: 0,
            file_handles: HashMap::new(),
            next_handle_id: 1,
        };
        interp.load_stdlib();
        interp
    }

    fn load_stdlib(&mut self) {
        self.load_stdlib_module("math", STDLIB_MATH);
        self.load_stdlib_module("str", STDLIB_STR);
        self.load_stdlib_module("map", STDLIB_MAP);
        self.load_stdlib_module("list", STDLIB_LIST);
        self.load_stdlib_module("fs", STDLIB_FS);
    }

    fn load_stdlib_module(&mut self, namespace: &str, source: &str) {
        use super::lexer::Lexer;
        use super::parser::Parser;

        let tokens = match Lexer::new(source).tokenize() {
            Ok(t) => t,
            Err(e) => { eprintln!("stdlib {}: erreur de lexer: {}", namespace, e); return; }
        };
        let stmts = match Parser::new(tokens).parse_program() {
            Ok(s) => s,
            Err(e) => { eprintln!("stdlib {}: erreur de parser: {}", namespace, e); return; }
        };
        for stmt in &stmts {
            if let Stmt::FnDef { name, params, body } = stmt {
                let namespaced = format!("{}:{}", namespace, name);
                let fndef = FnDef { params: params.clone(), body: body.clone() };
                self.functions.insert(namespaced, fndef);
            }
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
            self.exec_stmt(stmt, fs, cwd, disk_path, password);
            if self.should_exit {
                break;
            }
        }
    }

    fn report_error(&mut self, msg: String) {
        if self.try_depth > 0 && self.last_error.is_none() {
            self.last_error = Some(msg);
        } else {
            eprintln!("{}", msg);
        }
    }

    fn has_error(&self) -> bool {
        self.try_depth > 0 && self.last_error.is_some()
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
            self.exec_stmt(stmt, fs, cwd, disk_path, password);
            if self.should_exit || self.returning || self.break_flag || self.continue_flag || self.has_error() {
                break;
            }
        }
    }

    fn exec_block_capture(
        &mut self,
        block: &[Stmt],
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> String {
        let was_capturing = self.capturing;
        let prev_output = std::mem::take(&mut self.captured_output);
        self.capturing = true;
        self.exec_block(block, fs, cwd, disk_path, password);
        let output = std::mem::take(&mut self.captured_output);
        self.capturing = was_capturing;
        self.captured_output = prev_output;
        output
    }

    fn exec_stmt(
        &mut self,
        stmt: &Stmt,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> String {
        match stmt {
            Stmt::Assign { name, value } => {
                match self.eval_expr(value, fs, cwd, disk_path, password) {
                    Ok(val) => {
                        self.variables.insert(name.clone(), val);
                    }
                    Err(e) => self.report_error(format!("erreur: {}", e)),
                }
                String::new()
            }
            Stmt::Pipeline(pipeline) => {
                self.exec_pipeline(pipeline, fs, cwd, disk_path, password)
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
            } => {
                match self.eval_expr(cond, fs, cwd, disk_path, password) {
                    Ok(val) => {
                        if val.is_truthy() {
                            self.exec_block(then_block, fs, cwd, disk_path, password);
                        } else if let Some(eb) = else_block {
                            self.exec_block(eb, fs, cwd, disk_path, password);
                        }
                    }
                    Err(e) => self.report_error(format!("erreur: {}", e)),
                }
                String::new()
            }
            Stmt::For { var, index_var, iter, body } => {
                let collection = match self.eval_expr(iter, fs, cwd, disk_path, password) {
                    Ok(v) => v,
                    Err(e) => {
                        self.report_error(format!("erreur: {}", e));
                        return String::new();
                    }
                };
                let is_map = matches!(collection, Value::Map(_));
                let map_entries: Vec<(String, Value)> = if let Value::Map(entries) = &collection {
                    entries.clone()
                } else {
                    Vec::new()
                };
                let items: Vec<Value> = match collection {
                    Value::Stream(v) => v,
                    Value::Str(s) => s.chars().map(|c| Value::Str(c.to_string())).collect(),
                    Value::Map(entries) => entries.into_iter().map(|(k, _)| Value::Str(k)).collect(),
                    other => {
                        self.report_error(format!("for: impossible d'itérer sur un {}", other.type_name()));
                        return String::new();
                    }
                };
                for (idx, item) in items.into_iter().enumerate() {
                    if let Some(iv) = index_var {
                        if is_map {
                            self.variables.insert(var.clone(), map_entries[idx].1.clone());
                            self.variables.insert(iv.clone(), item);
                        } else {
                            self.variables.insert(iv.clone(), Value::Int(idx as i64));
                            self.variables.insert(var.clone(), item);
                        }
                    } else {
                        self.variables.insert(var.clone(), item);
                    }
                    self.exec_block(body, fs, cwd, disk_path, password);
                    if self.continue_flag {
                        self.continue_flag = false;
                        continue;
                    }
                    if self.break_flag {
                        self.break_flag = false;
                        break;
                    }
                    if self.should_exit || self.returning {
                        break;
                    }
                }
                String::new()
            }
            Stmt::While { cond, body } => {
                loop {
                    match self.eval_expr(cond, fs, cwd, disk_path, password) {
                        Ok(val) => {
                            if !val.is_truthy() {
                                break;
                            }
                        }
                        Err(e) => {
                            self.report_error(format!("erreur: {}", e));
                            break;
                        }
                    }
                    self.exec_block(body, fs, cwd, disk_path, password);
                    if self.has_error() { break; }
                    if self.continue_flag {
                        self.continue_flag = false;
                        continue;
                    }
                    if self.break_flag {
                        self.break_flag = false;
                        break;
                    }
                    if self.should_exit || self.returning {
                        break;
                    }
                }
                String::new()
            }
            Stmt::FnDef { name, params, body } => {
                self.functions.insert(
                    name.clone(),
                    FnDef {
                        params: params.clone(),
                        body: body.clone(),
                    },
                );
                String::new()
            }
            Stmt::NativeDef { .. } => String::new(),
            Stmt::Break => {
                self.break_flag = true;
                String::new()
            }
            Stmt::Continue => {
                self.continue_flag = true;
                String::new()
            }
            Stmt::Return(expr) => {
                if let Some(e) = expr {
                    match self.eval_expr(e, fs, cwd, disk_path, password) {
                        Ok(val) => self.return_value = Some(val),
                        Err(e) => self.report_error(format!("erreur: {}", e)),
                    }
                }
                self.returning = true;
                String::new()
            }
            Stmt::Source(path_expr) => {
                let path_str = match self.eval_expr(path_expr, fs, cwd, disk_path, password) {
                    Ok(Value::Str(s)) => s,
                    Ok(v) => v.to_string(),
                    Err(e) => { self.report_error(format!("erreur source: {}", e)); return String::new(); }
                };
                let full_path = normalize(cwd, &path_str);
                match fs.find(&full_path) {
                    Some(ino) => {
                        let content = String::from_utf8_lossy(&fs.read_file_data(ino)).to_string();
                        match Lexer::new(&content).tokenize() {
                            Ok(tokens) => match Parser::new(tokens).parse_program() {
                                Ok(stmts) => { self.exec_block(&stmts, fs, cwd, disk_path, password); }
                                Err(e) => self.report_error(format!("erreur source parse: {}", e)),
                            }
                            Err(e) => self.report_error(format!("erreur source lex: {}", e)),
                        }
                    }
                    None => self.report_error(format!("source: fichier introuvable '{}'", full_path)),
                }
                String::new()
            }
            Stmt::Match { expr, arms } => {
                match self.eval_expr(expr, fs, cwd, disk_path, password) {
                    Ok(val) => {
                        for arm in arms {
                            if self.match_pattern(&arm.pattern, &val, fs, cwd, disk_path, password) {
                                self.exec_block(&arm.body, fs, cwd, disk_path, password);
                                break;
                            }
                        }
                    }
                    Err(e) => self.report_error(format!("erreur match: {}", e)),
                }
                String::new()
            }
            Stmt::Throw(expr) => {
                match self.eval_expr(expr, fs, cwd, disk_path, password) {
                    Ok(Value::Str(msg)) => self.report_error(msg),
                    Ok(val) => self.report_error(val.to_string()),
                    Err(e) => self.report_error(e),
                }
                String::new()
            }
            Stmt::With { var, expr, body } => {
                match self.eval_expr(expr, fs, cwd, disk_path, password) {
                    Ok(val) => {
                        let handle_id = match &val {
                            Value::Int(id) => Some(*id),
                            _ => None,
                        };
                        self.variables.insert(var.clone(), val);
                        let mut out = String::new();
                        for s in body {
                            out.push_str(&self.exec_stmt(s, fs, cwd, disk_path, password));
                            if self.break_flag || self.continue_flag || self.returning || self.should_exit {
                                break;
                            }
                        }
                        if let Some(id) = handle_id {
                            if self.file_handles.contains_key(&id) {
                                let _ = self.call_file_builtin("close", vec![Value::Int(id)], fs, cwd, disk_path, password);
                            }
                        }
                        self.variables.remove(var);
                        out
                    }
                    Err(e) => { self.report_error(e); String::new() }
                }
            }
            Stmt::TryCatch { try_block, catch_var, catch_block } => {
                self.try_depth += 1;
                self.last_error = None;
                self.exec_block(try_block, fs, cwd, disk_path, password);
                self.try_depth -= 1;
                if let Some(err_msg) = self.last_error.take() {
                    self.variables.insert(catch_var.clone(), Value::Str(err_msg));
                    self.exec_block(catch_block, fs, cwd, disk_path, password);
                }
                String::new()
            }
            Stmt::DestructArray { names, rest, value } => {
                match self.eval_expr(value, fs, cwd, disk_path, password) {
                    Ok(Value::Stream(items)) => {
                        for (i, name) in names.iter().enumerate() {
                            let val = items.get(i).cloned().unwrap_or(Value::Null);
                            self.variables.insert(name.clone(), val);
                        }
                        if let Some(rest_name) = rest {
                            let rest_items = if items.len() > names.len() {
                                items[names.len()..].to_vec()
                            } else {
                                Vec::new()
                            };
                            self.variables.insert(rest_name.clone(), Value::Stream(rest_items));
                        }
                    }
                    Ok(other) => self.report_error(format!("destructuring: tableau attendu, obtenu {}", other.type_name())),
                    Err(e) => self.report_error(format!("erreur: {}", e)),
                }
                String::new()
            }
            Stmt::DestructMap { keys, value } => {
                match self.eval_expr(value, fs, cwd, disk_path, password) {
                    Ok(Value::Map(entries)) => {
                        for key in keys {
                            let val = entries.iter()
                                .find(|(k, _)| k == key)
                                .map(|(_, v)| v.clone())
                                .unwrap_or(Value::Str(String::new()));
                            self.variables.insert(key.clone(), val);
                        }
                    }
                    Ok(other) => self.report_error(format!("destructuring: map attendue, obtenu {}", other.type_name())),
                    Err(e) => self.report_error(format!("erreur: {}", e)),
                }
                String::new()
            }
        }
    }

    fn match_pattern(
        &mut self,
        pattern: &MatchPattern,
        val: &Value,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> bool {
        match pattern {
            MatchPattern::Wildcard => true,
            MatchPattern::Value(pat_expr) => {
                if let Expr::Range { from, to } = pat_expr {
                    return self.match_pattern(
                        &MatchPattern::Range(*from.clone(), *to.clone()),
                        val, fs, cwd, disk_path, password,
                    );
                }
                match self.eval_expr(pat_expr, fs, cwd, disk_path, password) {
                    Ok(pat_val) => *val == pat_val,
                    Err(e) => { self.report_error(format!("erreur match: {}", e)); false }
                }
            }
            MatchPattern::Or(patterns) => {
                patterns.iter().any(|p| self.match_pattern(p, val, fs, cwd, disk_path, password))
            }
            MatchPattern::Range(from_expr, to_expr) => {
                let from = match self.eval_expr(from_expr, fs, cwd, disk_path, password) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                let to = match self.eval_expr(to_expr, fs, cwd, disk_path, password) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                match (val, &from, &to) {
                    (Value::Int(v), Value::Int(a), Value::Int(b)) => *v >= *a && *v <= *b,
                    (Value::Float(v), Value::Float(a), Value::Float(b)) => *v >= *a && *v <= *b,
                    (Value::Str(v), Value::Str(a), Value::Str(b)) => v >= a && v <= b,
                    _ => false,
                }
            }
            MatchPattern::Guard { name, cond } => {
                self.variables.insert(name.clone(), val.clone());
                match self.eval_expr(cond, fs, cwd, disk_path, password) {
                    Ok(v) => v.is_truthy(),
                    Err(_) => false,
                }
            }
        }
    }

    // --- pipeline execution ---

    fn exec_pipeline_data(
        &mut self,
        pipeline: &Pipeline,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> PipeData {
        let mut data = PipeData::None;
        for step in &pipeline.steps {
            data = self.exec_pipe_step(step, data, fs, cwd, disk_path, password);
            if self.should_exit {
                break;
            }
        }
        data
    }

    fn exec_pipeline(
        &mut self,
        pipeline: &Pipeline,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> String {
        let data = self.exec_pipeline_data(pipeline, fs, cwd, disk_path, password);

        let output = data.to_text();

        if let Some(redirect) = &pipeline.redirect {
            let redirect_target = redirect.target.clone();
            let append = redirect.append;
            let target = self.resolve_redirect_target(&redirect_target, fs, cwd, disk_path, password);
            let path = normalize(cwd, &target);
            if append {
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
        } else if !output.is_empty() {
            if self.capturing {
                self.captured_output.push_str(&output);
            } else {
                print!("{}", output);
                if !output.ends_with('\n') {
                    println!();
                }
            }
            output
        } else {
            String::new()
        }
    }

    fn exec_pipe_step(
        &mut self,
        step: &PipeStep,
        input: PipeData,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> PipeData {
        match step {
            PipeStep::Command(cmd) => {
                let pipe_value = input.to_value();
                if let Some(pv) = &pipe_value {
                    if let Some(result) = self.try_call_fn_pipe(cmd, pv.clone(), fs, cwd, disk_path, password) {
                        return match result {
                            Value::Stream(v) => PipeData::Stream(v),
                            other => PipeData::Single(other),
                        };
                    }
                }
                let text_input = match &input {
                    PipeData::None => None,
                    other => {
                        let t = other.to_text();
                        if t.is_empty() { None } else { Some(t) }
                    }
                };
                let output =
                    self.exec_command(cmd, fs, cwd, disk_path, password, text_input.as_deref());
                PipeData::Text(output)
            }
            PipeStep::Expr(expr) => match self.eval_expr(expr, fs, cwd, disk_path, password) {
                Ok(Value::Stream(v)) => PipeData::Stream(v),
                Ok(v) => PipeData::Single(v),
                Err(e) => {
                    eprintln!("erreur: {}", e);
                    PipeData::None
                }
            },
            PipeStep::Each(block) => {
                let stream = input.to_stream();
                let mut outputs = Vec::new();
                for val in stream {
                    self.variables.insert("it".to_string(), val);
                    let out = self.exec_block_capture(block, fs, cwd, disk_path, password);
                    if !out.is_empty() {
                        for line in out.split('\n').filter(|l| !l.is_empty()) {
                            outputs.push(Value::Str(line.to_string()));
                        }
                    }
                    if self.continue_flag {
                        self.continue_flag = false;
                        continue;
                    }
                    if self.break_flag {
                        self.break_flag = false;
                        break;
                    }
                    if self.should_exit || self.returning {
                        break;
                    }
                }
                PipeData::Stream(outputs)
            }
            PipeStep::Where(expr) => {
                let stream = input.to_stream();
                let mut filtered = Vec::new();
                for val in stream {
                    self.variables.insert("it".to_string(), val.clone());
                    match self.eval_expr(expr, fs, cwd, disk_path, password) {
                        Ok(v) if v.is_truthy() => filtered.push(val),
                        Err(e) => eprintln!("erreur: {}", e),
                        _ => {}
                    }
                }
                PipeData::Stream(filtered)
            }
            PipeStep::EachLambda(closure_expr) => {
                let stream = input.to_stream();
                let mut outputs = Vec::new();
                let closure = self.eval_expr(closure_expr, fs, cwd, disk_path, password).unwrap_or(Value::Str(String::new()));
                for val in stream {
                    if let Value::Fn { ref params, ref body } = closure {
                        let args = vec![val];
                        match self.call_closure(params, body, args, fs, cwd, disk_path, password) {
                            Ok(v) => outputs.push(v),
                            Err(e) => eprintln!("erreur: {}", e),
                        }
                    }
                    if self.should_exit || self.returning { break; }
                }
                PipeData::Stream(outputs)
            }
            PipeStep::WhereLambda(closure_expr) => {
                let stream = input.to_stream();
                let mut filtered = Vec::new();
                let closure = self.eval_expr(closure_expr, fs, cwd, disk_path, password).unwrap_or(Value::Str(String::new()));
                for val in stream {
                    if let Value::Fn { ref params, ref body } = closure {
                        let args = vec![val.clone()];
                        match self.call_closure(params, body, args, fs, cwd, disk_path, password) {
                            Ok(v) if v.is_truthy() => filtered.push(val),
                            Err(e) => eprintln!("erreur: {}", e),
                            _ => {}
                        }
                    }
                }
                PipeData::Stream(filtered)
            }
            PipeStep::Map(expr) => {
                let stream = input.to_stream();
                let mut mapped = Vec::new();
                for val in stream {
                    self.variables.insert("it".to_string(), val);
                    match self.eval_expr(expr, fs, cwd, disk_path, password) {
                        Ok(v) => mapped.push(v),
                        Err(e) => eprintln!("erreur: {}", e),
                    }
                }
                PipeData::Stream(mapped)
            }
            PipeStep::MapLambda(closure_expr) => {
                let stream = input.to_stream();
                let mut mapped = Vec::new();
                let closure = self.eval_expr(closure_expr, fs, cwd, disk_path, password).unwrap_or(Value::Str(String::new()));
                for val in stream {
                    if let Value::Fn { ref params, ref body } = closure {
                        let args = vec![val];
                        match self.call_closure(params, body, args, fs, cwd, disk_path, password) {
                            Ok(v) => mapped.push(v),
                            Err(e) => eprintln!("erreur: {}", e),
                        }
                    }
                }
                PipeData::Stream(mapped)
            }
            PipeStep::SortBy(key_expr) => {
                let stream = input.to_stream();
                let mut keys: Vec<(usize, Value)> = Vec::new();
                for (i, val) in stream.iter().enumerate() {
                    self.variables.insert("it".to_string(), val.clone());
                    match self.eval_expr(key_expr, fs, cwd, disk_path, password) {
                        Ok(k) => keys.push((i, k)),
                        Err(e) => { eprintln!("erreur: {}", e); keys.push((i, Value::Null)); }
                    }
                }
                keys.sort_by(|(_, a), (_, b)| a.compare(b).unwrap_or(std::cmp::Ordering::Equal));
                let sorted: Vec<Value> = keys.into_iter().map(|(i, _)| stream[i].clone()).collect();
                PipeData::Stream(sorted)
            }
            PipeStep::Count => {
                let stream = input.to_stream();
                PipeData::Text(format!("{}\n", stream.len()))
            }
        }
    }

    fn try_call_fn_pipe(
        &mut self,
        cmd: &Command,
        pipe_input: Value,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> Option<Value> {
        let arg_values = self.resolve_args_as_values(&cmd.args, fs, cwd, disk_path, password);
        let mut fn_args = vec![pipe_input];
        fn_args.extend(arg_values);

        let fn_name = if !cmd.name.contains(':') && self.functions.contains_key(&cmd.name) {
            Some(cmd.name.clone())
        } else if self.functions.contains_key(&cmd.name) {
            Some(cmd.name.clone())
        } else if !cmd.name.contains(':') {
            self.find_stdlib_fn(&cmd.name)
        } else {
            None
        };

        if let Some(name) = fn_name {
            let (output, ret) = self.call_fn(&name, fn_args, fs, cwd, disk_path, password);
            return Some(if let Some(val) = ret {
                val
            } else if !output.is_empty() {
                Value::Str(output)
            } else {
                Value::Stream(vec![])
            });
        }

        if !cmd.name.contains(':') {
            if let Some(Value::Fn { params, body }) = self.variables.get(&cmd.name).cloned() {
                return match self.call_closure(&params, &body, fn_args, fs, cwd, disk_path, password) {
                    Ok(val) => Some(val),
                    Err(e) => { eprintln!("erreur: {}", e); Some(Value::Stream(vec![])) }
                };
            }
        }

        if let Some(result) = Self::call_builtin(&cmd.name, fn_args.clone()) {
            return Some(match result {
                Ok(val) => val,
                Err(e) => { eprintln!("erreur: {}", e); Value::Stream(vec![]) }
            });
        }

        if let Some(result) = self.call_fs_builtin(&cmd.name, fn_args.clone(), fs, cwd) {
            return Some(match result {
                Ok(val) => val,
                Err(e) => { eprintln!("erreur: {}", e); Value::Stream(vec![]) }
            });
        }

        if let Some(result) = self.call_file_builtin(&cmd.name, fn_args, fs, cwd, disk_path, password) {
            return Some(match result {
                Ok(val) => val,
                Err(e) => { eprintln!("erreur: {}", e); Value::Stream(vec![]) }
            });
        }

        None
    }

    fn resolve_redirect_target(&mut self, target: &str, fs: &mut Filesystem, cwd: &mut String, disk_path: &str, password: &str) -> String {
        if target.contains('$') {
            self.interpolate(target, fs, cwd, disk_path, password)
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
        let mut args: Vec<String> = Vec::new();
        for a in &cmd.args {
            if let Arg::Spread(name) = a {
                if let Value::Stream(items) = self.get_var(name) {
                    for item in &items {
                        args.push(item.to_string());
                    }
                } else {
                    args.push(self.get_var(name).to_string());
                }
            } else {
                args.push(self.resolve_arg(a, fs, cwd, disk_path, password));
            }
        }

        let arg_values = self.resolve_args_as_values(&cmd.args, fs, cwd, disk_path, password);

        // --- mutation commands (need &mut self.variables) ---
        match cmd.name.as_str() {
            "push" => {
                if arg_values.len() < 2 {
                    eprintln!("push: 2 arguments attendus (tableau, valeur)");
                    return String::new();
                }
                let var_name = &cmd.args[0];
                let var_name = match var_name {
                    Arg::Var(n) => n.clone(),
                    Arg::Word(n) => n.clone(),
                    _ => { eprintln!("push: premier argument doit être une variable"); return String::new(); }
                };
                let val = arg_values[1].clone();
                if let Some(Value::Stream(v)) = self.variables.get_mut(&var_name) {
                    v.push(val);
                } else {
                    eprintln!("push: '{}' n'est pas un tableau", var_name);
                }
                return String::new();
            }
            "pop" => {
                if arg_values.is_empty() {
                    eprintln!("pop: 1 argument attendu (tableau)");
                    return String::new();
                }
                let var_name = &cmd.args[0];
                let var_name = match var_name {
                    Arg::Var(n) => n.clone(),
                    Arg::Word(n) => n.clone(),
                    _ => { eprintln!("pop: premier argument doit être une variable"); return String::new(); }
                };
                if let Some(Value::Stream(v)) = self.variables.get_mut(&var_name) {
                    if let Some(val) = v.pop() {
                        return format!("{}\n", val);
                    }
                } else {
                    eprintln!("pop: '{}' n'est pas un tableau", var_name);
                }
                return String::new();
            }
            "set" => {
                if arg_values.len() < 3 {
                    eprintln!("set: 3 arguments attendus (collection, clé/index, valeur)");
                    return String::new();
                }
                let var_name = &cmd.args[0];
                let var_name = match var_name {
                    Arg::Var(n) => n.clone(),
                    Arg::Word(n) => n.clone(),
                    _ => { eprintln!("set: premier argument doit être une variable"); return String::new(); }
                };
                let key = arg_values[1].clone();
                let val = arg_values[2].clone();
                match self.variables.get_mut(&var_name) {
                    Some(Value::Stream(v)) => {
                        if let Value::Int(i) = key {
                            let idx = i as usize;
                            if idx < v.len() {
                                v[idx] = val;
                            } else {
                                eprintln!("set: index {} hors limites (taille {})", i, v.len());
                            }
                        } else {
                            eprintln!("set: index de tableau doit être un entier");
                        }
                    }
                    Some(Value::Map(entries)) => {
                        let key_str = key.to_string();
                        if let Some(entry) = entries.iter_mut().find(|(k, _)| k == &key_str) {
                            entry.1 = val;
                        } else {
                            entries.push((key_str, val));
                        }
                    }
                    _ => { eprintln!("set: '{}' n'est pas un tableau ni une map", var_name); }
                }
                return String::new();
            }
            "remove" => {
                if arg_values.len() < 2 {
                    eprintln!("remove: 2 arguments attendus (collection, clé/index)");
                    return String::new();
                }
                let var_name = &cmd.args[0];
                let var_name = match var_name {
                    Arg::Var(n) => n.clone(),
                    Arg::Word(n) => n.clone(),
                    _ => { eprintln!("remove: premier argument doit être une variable"); return String::new(); }
                };
                let key = arg_values[1].clone();
                match self.variables.get_mut(&var_name) {
                    Some(Value::Stream(v)) => {
                        if let Value::Int(i) = key {
                            let idx = i as usize;
                            if idx < v.len() {
                                v.remove(idx);
                            } else {
                                eprintln!("remove: index {} hors limites (taille {})", i, v.len());
                            }
                        } else {
                            eprintln!("remove: index de tableau doit être un entier");
                        }
                    }
                    Some(Value::Map(entries)) => {
                        let key_str = key.to_string();
                        entries.retain(|(k, _)| k != &key_str);
                    }
                    _ => { eprintln!("remove: '{}' n'est pas un tableau ni une map", var_name); }
                }
                return String::new();
            }
            _ => {}
        }

        // user functions take priority (only when no namespace)
        if !cmd.name.contains(':') && self.functions.contains_key(&cmd.name) {
            let (output, ret) = self.call_fn(&cmd.name, arg_values, fs, cwd, disk_path, password);
            return if !output.is_empty() {
                output
            } else if let Some(val) = ret {
                format!("{}\n", val)
            } else {
                String::new()
            };
        }

        // closure stored in variable
        if !cmd.name.contains(':') {
            if let Some(Value::Fn { params, body }) = self.variables.get(&cmd.name).cloned() {
                return match self.call_closure(&params, &body, arg_values, fs, cwd, disk_path, password) {
                    Ok(val) => format!("{}\n", val),
                    Err(e) => { eprintln!("erreur: {}", e); String::new() }
                };
            }
        }

        if let Some(result) = Self::call_builtin(&cmd.name, arg_values.clone()) {
            return match result {
                Ok(val) => format!("{}\n", val),
                Err(e) => { eprintln!("erreur: {}", e); String::new() }
            };
        }

        if let Some(result) = self.call_fs_builtin(&cmd.name, arg_values.clone(), fs, cwd) {
            return match result {
                Ok(val) => format!("{}\n", val),
                Err(e) => { eprintln!("erreur: {}", e); String::new() }
            };
        }

        if let Some(result) = self.call_file_builtin(&cmd.name, arg_values.clone(), fs, cwd, disk_path, password) {
            return match result {
                Ok(Value::Null) => String::new(),
                Ok(val) => format!("{}\n", val),
                Err(e) => { eprintln!("erreur: {}", e); String::new() }
            };
        }

        // namespaced functions (stdlib or user-defined with namespace)
        if self.functions.contains_key(&cmd.name) {
            let (output, ret) = self.call_fn(&cmd.name, arg_values, fs, cwd, disk_path, password);
            return if !output.is_empty() {
                output
            } else if let Some(val) = ret {
                format!("{}\n", val)
            } else {
                String::new()
            };
        }

        // stdlib fallback by short name (e.g. "abs" → "math:abs")
        if !cmd.name.contains(':') {
            if let Some(full_name) = self.find_stdlib_fn(&cmd.name) {
                let (output, ret) = self.call_fn(&full_name, arg_values, fs, cwd, disk_path, password);
                return if !output.is_empty() {
                    output
                } else if let Some(val) = ret {
                    format!("{}\n", val)
                } else {
                    String::new()
                };
            }
        }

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
            "mkdir" => {
                if let Some(dir) = args.first() {
                    let mut path = normalize(cwd, dir);
                    if !path.ends_with('/') { path.push('/'); }
                    let marker = format!("{}/.dir", path);
                    fs.write_file(&marker, b"");
                    fs.save(disk_path, password);
                } else {
                    eprintln!("mkdir: argument manquant");
                }
                String::new()
            }
            "touch" => {
                if let Some(target) = args.first() {
                    let path = normalize(cwd, target);
                    if fs.find(&path).is_none() {
                        fs.write_file(&path, b"");
                        fs.save(disk_path, password);
                    }
                } else {
                    eprintln!("touch: argument manquant");
                }
                String::new()
            }
            "cp" => {
                if args.len() < 2 {
                    eprintln!("cp: usage: cp <src> <dst>");
                } else {
                    let src = normalize(cwd, &args[0]);
                    let dst = normalize(cwd, &args[1]);
                    match fs.find(&src) {
                        Some(ino) => {
                            let data = fs.read_file_data(ino);
                            fs.write_file(&dst, &data);
                            fs.save(disk_path, password);
                        }
                        None => eprintln!("cp: {}: fichier introuvable", src),
                    }
                }
                String::new()
            }
            "mv" => {
                if args.len() < 2 {
                    eprintln!("mv: usage: mv <src> <dst>");
                } else {
                    let src = normalize(cwd, &args[0]);
                    let dst = normalize(cwd, &args[1]);
                    match fs.find(&src) {
                        Some(ino) => {
                            let data = fs.read_file_data(ino);
                            fs.write_file(&dst, &data);
                            fs.rm(&src);
                            fs.save(disk_path, password);
                        }
                        None => eprintln!("mv: {}: fichier introuvable", src),
                    }
                }
                String::new()
            }
            "exit" => {
                self.should_exit = true;
                String::new()
            }
            other => {
                if let Some(output) = self.try_run_script(other, arg_values, fs, cwd, disk_path, password) {
                    output
                } else {
                    format!("{}: commande introuvable\n", other)
                }
            }
        }
    }

    fn try_run_script(
        &mut self,
        name: &str,
        args: Vec<Value>,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> Option<String> {
        let script_name = format!("{}.psh", name);
        let search_dirs = vec![
            cwd.clone(),
            "/bin/".to_string(),
        ];
        let mut found_path = None;
        for dir in &search_dirs {
            let candidate = normalize(dir, &script_name);
            if fs.find(&candidate).is_some() {
                found_path = Some(candidate);
                break;
            }
        }
        let full_path = found_path?;
        let ino = fs.find(&full_path)?;
        let content = String::from_utf8_lossy(&fs.read_file_data(ino)).to_string();

        let tokens = match Lexer::new(&content).tokenize() {
            Ok(t) => t,
            Err(e) => { eprintln!("erreur script {}: {}", full_path, e); return Some(String::new()); }
        };
        let stmts = match Parser::new(tokens).parse_program() {
            Ok(s) => s,
            Err(e) => { eprintln!("erreur script {}: {}", full_path, e); return Some(String::new()); }
        };

        let args_val = Value::Stream(args.clone());
        let saved_args = self.variables.get("args").cloned();
        self.variables.insert("args".to_string(), args_val);

        self.exec_block(&stmts, fs, cwd, disk_path, password);

        let output = if self.functions.contains_key(name) {
            let (out, ret) = self.call_fn(name, args, fs, cwd, disk_path, password);
            if !out.is_empty() {
                out
            } else if let Some(val) = ret {
                format!("{}\n", val)
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        match saved_args {
            Some(v) => { self.variables.insert("args".to_string(), v); }
            None => { self.variables.remove("args"); }
        }

        Some(output)
    }

    // --- argument resolution ---

    fn resolve_arg(
        &mut self,
        arg: &Arg,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> String {
        match arg {
            Arg::Word(w) => w.clone(),
            Arg::Str(s) => s.clone(),
            Arg::InterpStr(s) => self.interpolate(s, fs, cwd, disk_path, password),
            Arg::Var(name) => self.get_var(name).to_string(),
            Arg::Expr(expr) => match self.eval_expr(expr, fs, cwd, disk_path, password) {
                Ok(val) => val.to_string(),
                Err(e) => {
                    eprintln!("erreur: {}", e);
                    String::new()
                }
            },
            Arg::Spread(name) => self.get_var(name).to_string(),
        }
    }

    fn resolve_args_as_values(
        &mut self,
        args: &[Arg],
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> Vec<Value> {
        let mut values = Vec::new();
        for a in args {
            match a {
                Arg::Spread(name) => {
                    if let Value::Stream(items) = self.get_var(name) {
                        values.extend(items);
                    } else {
                        values.push(self.get_var(name));
                    }
                }
                Arg::Var(name) => values.push(self.get_var(name)),
                Arg::Expr(expr) => values.push(self.eval_expr(expr, fs, cwd, disk_path, password).unwrap_or(Value::Str(String::new()))),
                other => {
                    let s = self.resolve_arg(other, fs, cwd, disk_path, password);
                    if let Ok(n) = s.parse::<i64>() {
                        values.push(Value::Int(n));
                    } else if let Ok(f) = s.parse::<f64>() {
                        values.push(Value::Float(f));
                    } else if s == "true" {
                        values.push(Value::Bool(true));
                    } else if s == "false" {
                        values.push(Value::Bool(false));
                    } else {
                        values.push(Value::Str(s));
                    }
                }
            }
        }
        values
    }

    fn call_fn(
        &mut self,
        name: &str,
        args: Vec<Value>,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> (String, Option<Value>) {
        let func = match self.functions.get(name) {
            Some(f) => f.clone(),
            None => return (format!("{}: fonction introuvable\n", name), None),
        };

        let saved: Vec<(String, Option<Value>)> = func
            .params
            .iter()
            .map(|(p, _)| (p.clone(), self.variables.get(p).cloned()))
            .collect();

        for (i, (param, default)) in func.params.iter().enumerate() {
            let val = if let Some(v) = args.get(i) {
                v.clone()
            } else if let Some(def_expr) = default {
                match self.eval_expr(def_expr, fs, cwd, disk_path, password) {
                    Ok(v) => v,
                    Err(e) => { eprintln!("erreur valeur par défaut: {}", e); Value::Str(String::new()) }
                }
            } else {
                Value::Str(String::new())
            };
            self.variables.insert(param.clone(), val);
        }

        let output = self.exec_block_capture(&func.body, fs, cwd, disk_path, password);

        let ret = self.return_value.take();
        self.returning = false;

        for (name, val) in saved {
            match val {
                Some(v) => { self.variables.insert(name, v); }
                None => { self.variables.remove(&name); }
            }
        }

        (output, ret)
    }

    fn call_closure(
        &mut self,
        params: &[Param],
        body: &Block,
        args: Vec<Value>,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> Result<Value, String> {
        let saved: Vec<(String, Option<Value>)> = params
            .iter()
            .map(|(p, _)| (p.clone(), self.variables.get(p).cloned()))
            .collect();

        for (i, (param, default)) in params.iter().enumerate() {
            let val = if let Some(v) = args.get(i) {
                v.clone()
            } else if let Some(def_expr) = default {
                self.eval_expr(def_expr, fs, cwd, disk_path, password)?
            } else {
                Value::Str(String::new())
            };
            self.variables.insert(param.clone(), val);
        }

        let output = self.exec_block_capture(body, fs, cwd, disk_path, password);

        let ret = self.return_value.take();
        self.returning = false;

        for (name, val) in saved {
            match val {
                Some(v) => { self.variables.insert(name, v); }
                None => { self.variables.remove(&name); }
            }
        }

        match ret {
            Some(val) => Ok(val),
            None if !output.is_empty() => Ok(Value::Str(output.trim_end_matches('\n').to_string())),
            None => Ok(Value::Str(String::new())),
        }
    }

    // --- expression evaluation ---

    fn eval_expr(
        &mut self,
        expr: &Expr,
        fs: &mut Filesystem,
        cwd: &mut String,
        disk_path: &str,
        password: &str,
    ) -> Result<Value, String> {
        match expr {
            Expr::Int(n) => Ok(Value::Int(*n)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::InterpStr(s) => Ok(Value::Str(self.interpolate(s, fs, cwd, disk_path, password))),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Var(name) => Ok(self.get_var(name)),
            Expr::BinOp { left, op, right } => {
                let lv = self.eval_expr(left, fs, cwd, disk_path, password)?;
                match op {
                    BinOp::And => {
                        return if !lv.is_truthy() {
                            Ok(Value::Bool(false))
                        } else {
                            let rv = self.eval_expr(right, fs, cwd, disk_path, password)?;
                            Ok(Value::Bool(rv.is_truthy()))
                        };
                    }
                    BinOp::Or => {
                        return if lv.is_truthy() {
                            Ok(Value::Bool(true))
                        } else {
                            let rv = self.eval_expr(right, fs, cwd, disk_path, password)?;
                            Ok(Value::Bool(rv.is_truthy()))
                        };
                    }
                    _ => {}
                }
                let rv = self.eval_expr(right, fs, cwd, disk_path, password)?;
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
                let val = self.eval_expr(operand, fs, cwd, disk_path, password)?;
                match op {
                    UnaryOp::Neg => val.neg(),
                    UnaryOp::Not => Ok(Value::Bool(!val.is_truthy())),
                }
            }
            Expr::Range { from, to } => {
                let from_val = self.eval_expr(from, fs, cwd, disk_path, password)?.as_int()?;
                let to_val = self.eval_expr(to, fs, cwd, disk_path, password)?.as_int()?;
                let values: Vec<Value> = (from_val..=to_val).map(Value::Int).collect();
                Ok(Value::Stream(values))
            }
            Expr::Call { name, args } => {
                let mut arg_values = Vec::new();
                for a in args {
                    if let Expr::Spread(inner) = a {
                        let val = self.eval_expr(inner, fs, cwd, disk_path, password)?;
                        if let Value::Stream(items) = val {
                            arg_values.extend(items);
                        } else {
                            arg_values.push(val);
                        }
                    } else {
                        arg_values.push(self.eval_expr(a, fs, cwd, disk_path, password)?);
                    }
                }
                // user function priority (no namespace)
                if !name.contains(':') && self.functions.contains_key(name) {
                    let (output, ret) = self.call_fn(name, arg_values, fs, cwd, disk_path, password);
                    return match ret {
                        Some(val) => Ok(val),
                        None if !output.is_empty() => Ok(Value::Str(output.trim_end_matches('\n').to_string())),
                        None => Ok(Value::Str(String::new())),
                    };
                }
                // closure stored in variable
                if !name.contains(':') {
                    if let Some(Value::Fn { params, body }) = self.variables.get(name).cloned() {
                        return self.call_closure(&params, &body, arg_values, fs, cwd, disk_path, password);
                    }
                }
                if let Some(result) = Self::call_builtin(name, arg_values.clone()) {
                    return result;
                }
                if let Some(result) = self.call_fs_builtin(name, arg_values.clone(), fs, cwd) {
                    return result;
                }
                if let Some(result) = self.call_file_builtin(name, arg_values.clone(), fs, cwd, disk_path, password) {
                    return result;
                }
                // namespaced functions (stdlib)
                if self.functions.contains_key(name) {
                    let (output, ret) = self.call_fn(name, arg_values, fs, cwd, disk_path, password);
                    return match ret {
                        Some(val) => Ok(val),
                        None if !output.is_empty() => Ok(Value::Str(output.trim_end_matches('\n').to_string())),
                        None => Ok(Value::Str(String::new())),
                    };
                }
                // stdlib fallback by short name
                if !name.contains(':') {
                    if let Some(full_name) = self.find_stdlib_fn(name) {
                        let (output, ret) = self.call_fn(&full_name, arg_values, fs, cwd, disk_path, password);
                        return match ret {
                            Some(val) => Ok(val),
                            None if !output.is_empty() => Ok(Value::Str(output.trim_end_matches('\n').to_string())),
                            None => Ok(Value::Str(String::new())),
                        };
                    }
                }
                // script fallback: look for <name>.psh
                if let Some(output) = self.try_run_script(name, arg_values, fs, cwd, disk_path, password) {
                    if self.return_value.is_some() {
                        let val = self.return_value.take().unwrap();
                        self.returning = false;
                        return Ok(val);
                    }
                    return Ok(Value::Str(output.trim_end_matches('\n').to_string()));
                }
                Err(format!("{}: fonction introuvable", name))
            }
            Expr::Array(elements) => {
                let mut values = Vec::new();
                for e in elements {
                    values.push(self.eval_expr(e, fs, cwd, disk_path, password)?);
                }
                Ok(Value::Stream(values))
            }
            Expr::MapLiteral(entries) => {
                let mut result = Vec::new();
                for (key, value_expr) in entries {
                    let val = self.eval_expr(value_expr, fs, cwd, disk_path, password)?;
                    result.push((key.clone(), val));
                }
                Ok(Value::Map(result))
            }
            Expr::Index { expr, index } => {
                let collection = self.eval_expr(expr, fs, cwd, disk_path, password)?;
                let idx = self.eval_expr(index, fs, cwd, disk_path, password)?;
                match (&collection, &idx) {
                    (Value::Stream(v), Value::Int(i)) => {
                        let i = *i as usize;
                        v.get(i).cloned().ok_or_else(|| format!("index {} hors limites (taille {})", i, v.len()))
                    }
                    (Value::Map(entries), Value::Str(key)) => {
                        entries.iter()
                            .find(|(k, _)| k == key)
                            .map(|(_, v)| v.clone())
                            .ok_or_else(|| format!("clé '{}' introuvable", key))
                    }
                    (Value::Str(s), Value::Int(i)) => {
                        let i = *i as usize;
                        s.chars().nth(i)
                            .map(|c| Value::Str(c.to_string()))
                            .ok_or_else(|| format!("index {} hors limites (taille {})", i, s.len()))
                    }
                    _ => Err(format!("indexation non supportée: {}[{}]", collection.type_name(), idx.type_name())),
                }
            }
            Expr::Closure { params, body } => {
                Ok(Value::Fn { params: params.clone(), body: body.clone() })
            }
            Expr::PipeExpr(pipeline) => {
                let data = self.exec_pipeline_data(pipeline, fs, cwd, disk_path, password);
                Ok(data.to_value().unwrap_or(Value::Str(String::new())))
            }
            Expr::Spread(inner) => {
                self.eval_expr(inner, fs, cwd, disk_path, password)
            }
            Expr::IfExpr { cond, then_expr, else_expr } => {
                let c = self.eval_expr(cond, fs, cwd, disk_path, password)?;
                if c.is_truthy() {
                    self.eval_expr(then_expr, fs, cwd, disk_path, password)
                } else {
                    self.eval_expr(else_expr, fs, cwd, disk_path, password)
                }
            }
            Expr::Ternary { cond, then_expr, else_expr } => {
                let c = self.eval_expr(cond, fs, cwd, disk_path, password)?;
                if c.is_truthy() {
                    self.eval_expr(then_expr, fs, cwd, disk_path, password)
                } else {
                    self.eval_expr(else_expr, fs, cwd, disk_path, password)
                }
            }
            Expr::Null => Ok(Value::Null),
            Expr::NullCoalesce { left, right } => {
                let val = self.eval_expr(left, fs, cwd, disk_path, password)?;
                if matches!(val, Value::Null) {
                    self.eval_expr(right, fs, cwd, disk_path, password)
                } else {
                    Ok(val)
                }
            }
            Expr::OptionalChain { expr, field } => {
                let val = self.eval_expr(expr, fs, cwd, disk_path, password)?;
                match val {
                    Value::Null => Ok(Value::Null),
                    Value::Map(ref entries) => {
                        Ok(entries.iter()
                            .find(|(k, _)| k == field)
                            .map(|(_, v)| v.clone())
                            .unwrap_or(Value::Null))
                    }
                    _ => Ok(Value::Null),
                }
            }
            Expr::IsCheck { expr, type_name } => {
                let val = self.eval_expr(expr, fs, cwd, disk_path, password)?;
                Ok(Value::Bool(val.type_tag() == type_name.as_str()))
            }
            Expr::InCheck { elem, collection } => {
                let needle = self.eval_expr(elem, fs, cwd, disk_path, password)?;
                let haystack = self.eval_expr(collection, fs, cwd, disk_path, password)?;
                Ok(Value::Bool(match haystack {
                    Value::Stream(ref v) => v.iter().any(|item| *item == needle),
                    Value::Map(ref entries) => {
                        if let Value::Str(ref key) = needle {
                            entries.iter().any(|(k, _)| k == key)
                        } else {
                            false
                        }
                    }
                    Value::Str(ref s) => {
                        if let Value::Str(ref sub) = needle {
                            s.contains(sub.as_str())
                        } else {
                            false
                        }
                    }
                    _ => false,
                }))
            }
        }
    }

    fn find_stdlib_fn(&self, short_name: &str) -> Option<String> {
        for key in self.functions.keys() {
            if let Some((_ns, name)) = key.split_once(':') {
                if name == short_name {
                    return Some(key.clone());
                }
            }
        }
        None
    }

    // --- built-in functions ---

    fn builtin_ns(name: &str) -> (Option<&str>, &str) {
        if let Some((ns, short)) = name.split_once(':') {
            (Some(ns), short)
        } else {
            (None, name)
        }
    }

    fn call_fs_builtin(
        &self,
        name: &str,
        args: Vec<Value>,
        fs: &Filesystem,
        cwd: &str,
    ) -> Option<Result<Value, String>> {
        let short = if let Some(s) = name.strip_prefix("fs:") { s } else if !name.contains(':') { name } else { return None; };
        match short {
            "entries" => {
                let path = if let Some(Value::Str(p)) = args.first() {
                    let mut resolved = normalize(cwd, p);
                    if !resolved.ends_with('/') { resolved.push('/'); }
                    resolved
                } else {
                    cwd.to_string()
                };
                let raw = fs.list_entries(&path);
                let entries: Vec<Value> = raw.into_iter().map(|(name, modified, size)| {
                    let is_dir = name.ends_with('/');
                    let type_str = if is_dir { "d" } else { "-" };
                    let mod_str = modified.map(|ts| format_ts(ts)).unwrap_or_default();
                    let sz = size.unwrap_or(0) as i64;
                    Value::Map(vec![
                        ("name".to_string(), Value::Str(name)),
                        ("size".to_string(), Value::Int(sz)),
                        ("modified".to_string(), Value::Str(mod_str)),
                        ("type".to_string(), Value::Str(type_str.to_string())),
                    ])
                }).collect();
                Some(Ok(Value::Stream(entries)))
            }
            "exists" => {
                let path = match args.first() {
                    Some(Value::Str(p)) => normalize(cwd, p),
                    _ => return Some(Err("fs:exists: chemin attendu".into())),
                };
                Some(Ok(Value::Bool(fs.find(&path).is_some())))
            }
            "read" => {
                let path = match args.first() {
                    Some(Value::Str(p)) => normalize(cwd, p),
                    _ => return Some(Err("fs:read: chemin attendu".into())),
                };
                match fs.find(&path) {
                    Some(ino) => {
                        let data = fs.read_file_data(ino);
                        Some(Ok(Value::Str(String::from_utf8_lossy(&data).to_string())))
                    }
                    None => Some(Err(format!("fs:read: fichier introuvable: {}", path))),
                }
            }
            _ => None,
        }
    }

    fn call_file_builtin(
        &mut self,
        name: &str,
        args: Vec<Value>,
        fs: &mut Filesystem,
        cwd: &str,
        disk_path: &str,
        password: &str,
    ) -> Option<Result<Value, String>> {
        match name {
            "open" => {
                let mut it = args.into_iter();
                let path = match it.next() {
                    Some(Value::Str(p)) => normalize(cwd, &p),
                    _ => return Some(Err("open: chemin attendu".into())),
                };
                let mode = match it.next() {
                    Some(Value::Str(m)) => m,
                    _ => "r".to_string(),
                };
                let content = match mode.as_str() {
                    "r" => {
                        match fs.find(&path) {
                            Some(ino) => String::from_utf8_lossy(&fs.read_file_data(ino)).to_string(),
                            None => return Some(Err(format!("open: fichier introuvable: {}", path))),
                        }
                    }
                    "w" => String::new(),
                    "a" => {
                        match fs.find(&path) {
                            Some(ino) => String::from_utf8_lossy(&fs.read_file_data(ino)).to_string(),
                            None => String::new(),
                        }
                    }
                    _ => return Some(Err(format!("open: mode invalide: {}", mode))),
                };
                let id = self.next_handle_id;
                self.next_handle_id += 1;
                let pos = if mode == "a" { content.len() } else { 0 };
                self.file_handles.insert(id, FileHandle { content, pos, mode, path });
                Some(Ok(Value::Int(id)))
            }
            "readline" => {
                let handle_id = match args.first() {
                    Some(Value::Int(id)) => *id,
                    _ => return Some(Err("readline: handle attendu".into())),
                };
                let handle = match self.file_handles.get_mut(&handle_id) {
                    Some(h) => h,
                    None => return Some(Err("readline: handle invalide".into())),
                };
                if handle.pos >= handle.content.len() {
                    return Some(Ok(Value::Null));
                }
                let rest = &handle.content[handle.pos..];
                match rest.find('\n') {
                    Some(idx) => {
                        let line = rest[..idx].to_string();
                        handle.pos += idx + 1;
                        Some(Ok(Value::Str(line)))
                    }
                    None => {
                        let line = rest.to_string();
                        handle.pos = handle.content.len();
                        Some(Ok(Value::Str(line)))
                    }
                }
            }
            "read_chunk" => {
                let mut it = args.into_iter();
                let handle_id = match it.next() {
                    Some(Value::Int(id)) => id,
                    _ => return Some(Err("read_chunk: handle attendu".into())),
                };
                let size = match it.next() {
                    Some(Value::Int(n)) => n as usize,
                    _ => return Some(Err("read_chunk: taille attendue".into())),
                };
                let handle = match self.file_handles.get_mut(&handle_id) {
                    Some(h) => h,
                    None => return Some(Err("read_chunk: handle invalide".into())),
                };
                if handle.pos >= handle.content.len() {
                    return Some(Ok(Value::Null));
                }
                let end = (handle.pos + size).min(handle.content.len());
                let chunk = handle.content[handle.pos..end].to_string();
                handle.pos = end;
                Some(Ok(Value::Str(chunk)))
            }
            "writeline" => {
                let mut it = args.into_iter();
                let handle_id = match it.next() {
                    Some(Value::Int(id)) => id,
                    _ => return Some(Err("writeline: handle attendu".into())),
                };
                let text = match it.next() {
                    Some(Value::Str(s)) => s,
                    Some(v) => v.to_string(),
                    None => return Some(Err("writeline: texte attendu".into())),
                };
                let handle = match self.file_handles.get_mut(&handle_id) {
                    Some(h) => h,
                    None => return Some(Err("writeline: handle invalide".into())),
                };
                if handle.mode == "r" {
                    return Some(Err("writeline: fichier ouvert en lecture seule".into()));
                }
                handle.content.push_str(&text);
                handle.content.push('\n');
                Some(Ok(Value::Null))
            }
            "close" => {
                let handle_id = match args.first() {
                    Some(Value::Int(id)) => *id,
                    _ => return Some(Err("close: handle attendu".into())),
                };
                if let Some(handle) = self.file_handles.remove(&handle_id) {
                    if handle.mode == "w" || handle.mode == "a" {
                        fs.write_file(&handle.path, handle.content.as_bytes());
                        fs.save(disk_path, password);
                    }
                }
                Some(Ok(Value::Null))
            }
            "lines" => {
                let path = match args.first() {
                    Some(Value::Str(p)) => normalize(cwd, p),
                    _ => return Some(Err("lines: chemin attendu".into())),
                };
                match fs.find(&path) {
                    Some(ino) => {
                        let data = String::from_utf8_lossy(&fs.read_file_data(ino)).to_string();
                        let lines: Vec<Value> = data.lines().map(|l| Value::Str(l.to_string())).collect();
                        Some(Ok(Value::Stream(lines)))
                    }
                    None => Some(Err(format!("lines: fichier introuvable: {}", path))),
                }
            }
            _ => None,
        }
    }

    fn call_builtin(name: &str, args: Vec<Value>) -> Option<Result<Value, String>> {
        let (ns, short) = Self::builtin_ns(name);

        macro_rules! ns_match {
            ($expected_ns:expr) => {
                ns.is_none() || ns == Some($expected_ns)
            };
        }

        match short {
            "typeof" if ns.is_none() => {
                let val = args.into_iter().next().unwrap_or(Value::Null);
                Some(Ok(Value::Str(val.type_tag().to_string())))
            }
            "read" if ns.is_none() => {
                let prompt = args.into_iter().next().map(|v| v.to_string()).unwrap_or_default();
                if !prompt.is_empty() {
                    eprint!("{}", prompt);
                    let _ = std::io::Write::flush(&mut std::io::stderr());
                }
                let mut line = String::new();
                match std::io::BufRead::read_line(&mut std::io::stdin().lock(), &mut line) {
                    Ok(0) => Some(Ok(Value::Null)),
                    Ok(_) => Some(Ok(Value::Str(line.trim_end_matches('\n').trim_end_matches('\r').to_string()))),
                    Err(e) => Some(Err(format!("read: {}", e))),
                }
            }
            "to_int" if ns.is_none() => {
                let val = args.into_iter().next().unwrap_or(Value::Str(String::new()));
                Some(val.as_int().map(Value::Int))
            }
            "to_float" if ns.is_none() => {
                let val = args.into_iter().next().unwrap_or(Value::Str(String::new()));
                Some(match val {
                    Value::Float(f) => Ok(Value::Float(f)),
                    Value::Int(n) => Ok(Value::Float(n as f64)),
                    Value::Bool(b) => Ok(Value::Float(if b { 1.0 } else { 0.0 })),
                    Value::Str(s) => s.parse::<f64>().map(Value::Float)
                        .map_err(|_| format!("to_float: impossible de convertir '{}'", s)),
                    other => Err(format!("to_float: type non supporté '{}'", other.type_name())),
                })
            }
            "to_str" if ns.is_none() => {
                let val = args.into_iter().next().unwrap_or(Value::Str(String::new()));
                Some(Ok(Value::Str(val.to_string())))
            }
            "len" if ns.is_none() => {
                let val = args.into_iter().next().unwrap_or(Value::Str(String::new()));
                Some(match val {
                    Value::Str(s) => Ok(Value::Int(s.len() as i64)),
                    Value::Stream(v) => Ok(Value::Int(v.len() as i64)),
                    Value::Map(entries) => Ok(Value::Int(entries.len() as i64)),
                    other => Err(format!("len: type non supporté '{}'", other.type_name())),
                })
            }
            "keys" if ns_match!("map") => {
                let val = args.into_iter().next().unwrap_or(Value::Str(String::new()));
                Some(match val {
                    Value::Map(entries) => {
                        let keys: Vec<Value> = entries.into_iter().map(|(k, _)| Value::Str(k)).collect();
                        Ok(Value::Stream(keys))
                    }
                    other => Err(format!("keys: type '{}' n'est pas une map", other.type_name())),
                })
            }
            "values" if ns_match!("map") => {
                let val = args.into_iter().next().unwrap_or(Value::Str(String::new()));
                Some(match val {
                    Value::Map(entries) => {
                        let vals: Vec<Value> = entries.into_iter().map(|(_, v)| v).collect();
                        Ok(Value::Stream(vals))
                    }
                    other => Err(format!("values: type '{}' n'est pas une map", other.type_name())),
                })
            }
            "has_key" if ns_match!("map") => {
                let mut it = args.into_iter();
                let map_val = it.next().unwrap_or(Value::Str(String::new()));
                let key = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(match map_val {
                    Value::Map(entries) => {
                        Ok(Value::Bool(entries.iter().any(|(k, _)| k == &key)))
                    }
                    other => Err(format!("has_key: type '{}' n'est pas une map", other.type_name())),
                })
            }
            "trim" if ns_match!("str") => {
                let s = args.into_iter().next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Str(s.trim().to_string())))
            }
            "upper" if ns_match!("str") => {
                let s = args.into_iter().next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Str(s.to_uppercase())))
            }
            "lower" if ns_match!("str") => {
                let s = args.into_iter().next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Str(s.to_lowercase())))
            }
            "contains" if ns_match!("str") => {
                let mut it = args.into_iter();
                let haystack = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let needle = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Bool(haystack.contains(&needle))))
            }
            "replace" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let old = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let new = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Str(s.replace(&old, &new))))
            }
            "substr" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let start = it.next().unwrap_or(Value::Int(0));
                let start = match start {
                    Value::Int(n) => n.max(0) as usize,
                    _ => 0,
                };
                let len_arg = it.next();
                let result = if let Some(Value::Int(n)) = len_arg {
                    s.chars().skip(start).take(n.max(0) as usize).collect()
                } else {
                    s.chars().skip(start).collect()
                };
                Some(Ok(Value::Str(result)))
            }
            "split" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let delim = it.next().unwrap_or(Value::Str(" ".to_string())).to_string();
                let parts: Vec<Value> = s.split(&delim).map(|p| Value::Str(p.to_string())).collect();
                Some(Ok(Value::Stream(parts)))
            }
            "join" if ns_match!("str") => {
                let mut it = args.into_iter();
                let stream = it.next().unwrap_or(Value::Str(String::new()));
                let delim = it.next().unwrap_or(Value::Str(" ".to_string())).to_string();
                Some(match stream {
                    Value::Stream(v) => {
                        let joined: String = v.iter().map(|val| val.to_string()).collect::<Vec<_>>().join(&delim);
                        Ok(Value::Str(joined))
                    }
                    other => Ok(Value::Str(other.to_string())),
                })
            }
            "min" if ns_match!("math") => {
                let mut it = args.into_iter();
                let a = it.next().unwrap_or(Value::Int(0));
                let b = it.next();
                Some(match b {
                    Some(b_val) => {
                        match a.compare(&b_val) {
                            Ok(std::cmp::Ordering::Less | std::cmp::Ordering::Equal) => Ok(a),
                            Ok(std::cmp::Ordering::Greater) => Ok(b_val),
                            Err(e) => Err(format!("min: {}", e)),
                        }
                    }
                    None => match a {
                        Value::Stream(v) if !v.is_empty() => {
                            let mut m = v[0].clone();
                            for val in &v[1..] {
                                if let Ok(std::cmp::Ordering::Less) = val.compare(&m) {
                                    m = val.clone();
                                }
                            }
                            Ok(m)
                        }
                        Value::Stream(v) if v.is_empty() => Err("min: tableau vide".to_string()),
                        _ => Ok(a),
                    }
                })
            }
            "max" if ns_match!("math") => {
                let mut it = args.into_iter();
                let a = it.next().unwrap_or(Value::Int(0));
                let b = it.next();
                Some(match b {
                    Some(b_val) => {
                        match a.compare(&b_val) {
                            Ok(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal) => Ok(a),
                            Ok(std::cmp::Ordering::Less) => Ok(b_val),
                            Err(e) => Err(format!("max: {}", e)),
                        }
                    }
                    None => match a {
                        Value::Stream(v) if !v.is_empty() => {
                            let mut m = v[0].clone();
                            for val in &v[1..] {
                                if let Ok(std::cmp::Ordering::Greater) = val.compare(&m) {
                                    m = val.clone();
                                }
                            }
                            Ok(m)
                        }
                        Value::Stream(v) if v.is_empty() => Err("max: tableau vide".to_string()),
                        _ => Ok(a),
                    }
                })
            }
            "floor" if ns_match!("math") => {
                let val = args.into_iter().next().unwrap_or(Value::Int(0));
                Some(match val {
                    Value::Float(f) => Ok(Value::Int(f.floor() as i64)),
                    Value::Int(n) => Ok(Value::Int(n)),
                    other => Err(format!("floor: type non supporté '{}'", other.type_name())),
                })
            }
            "ceil" if ns_match!("math") => {
                let val = args.into_iter().next().unwrap_or(Value::Int(0));
                Some(match val {
                    Value::Float(f) => Ok(Value::Int(f.ceil() as i64)),
                    Value::Int(n) => Ok(Value::Int(n)),
                    other => Err(format!("ceil: type non supporté '{}'", other.type_name())),
                })
            }
            "round" if ns_match!("math") => {
                let val = args.into_iter().next().unwrap_or(Value::Int(0));
                Some(match val {
                    Value::Float(f) => Ok(Value::Int(f.round() as i64)),
                    Value::Int(n) => Ok(Value::Int(n)),
                    other => Err(format!("round: type non supporté '{}'", other.type_name())),
                })
            }
            "sqrt" if ns_match!("math") => {
                let val = args.into_iter().next().unwrap_or(Value::Int(0));
                Some(match val {
                    Value::Float(f) => Ok(Value::Float(f.sqrt())),
                    Value::Int(n) => Ok(Value::Float((n as f64).sqrt())),
                    other => Err(format!("sqrt: type non supporté '{}'", other.type_name())),
                })
            }
            "sort" if ns_match!("math") => {
                let val = args.into_iter().next().unwrap_or(Value::Stream(vec![]));
                Some(match val {
                    Value::Stream(mut v) => {
                        v.sort_by(|a, b| a.compare(b).unwrap_or(std::cmp::Ordering::Equal));
                        Ok(Value::Stream(v))
                    }
                    other => Err(format!("sort: type non supporté '{}'", other.type_name())),
                })
            }
            "reverse" if ns_match!("math") => {
                let val = args.into_iter().next().unwrap_or(Value::Stream(vec![]));
                Some(match val {
                    Value::Stream(mut v) => {
                        v.reverse();
                        Ok(Value::Stream(v))
                    }
                    Value::Str(s) => Ok(Value::Str(s.chars().rev().collect())),
                    other => Err(format!("reverse: type non supporté '{}'", other.type_name())),
                })
            }
            "starts_with" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let prefix = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Bool(s.starts_with(&prefix))))
            }
            "ends_with" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let suffix = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Bool(s.ends_with(&suffix))))
            }
            "index_of" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let needle = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(match s.find(&needle) {
                    Some(pos) => Value::Int(pos as i64),
                    None => Value::Int(-1),
                }))
            }
            "repeat" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let n = it.next().unwrap_or(Value::Int(1));
                match n {
                    Value::Int(n) => Some(Ok(Value::Str(s.repeat(n.max(0) as usize)))),
                    _ => Some(Err("repeat: le deuxième argument doit être un entier".to_string())),
                }
            }
            "pad_left" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let width = match it.next().unwrap_or(Value::Int(0)) {
                    Value::Int(n) => n.max(0) as usize,
                    _ => 0,
                };
                let pad_char = it.next().unwrap_or(Value::Str(" ".to_string())).to_string();
                let pad = pad_char.chars().next().unwrap_or(' ');
                let cur_len = s.chars().count();
                Some(Ok(if cur_len >= width {
                    Value::Str(s)
                } else {
                    Value::Str(format!("{}{}", std::iter::repeat(pad).take(width - cur_len).collect::<String>(), s))
                }))
            }
            "pad_right" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let width = match it.next().unwrap_or(Value::Int(0)) {
                    Value::Int(n) => n.max(0) as usize,
                    _ => 0,
                };
                let pad_char = it.next().unwrap_or(Value::Str(" ".to_string())).to_string();
                let pad = pad_char.chars().next().unwrap_or(' ');
                let cur_len = s.chars().count();
                Some(Ok(if cur_len >= width {
                    Value::Str(s)
                } else {
                    Value::Str(format!("{}{}", s, std::iter::repeat(pad).take(width - cur_len).collect::<String>()))
                }))
            }
            "chars" if ns_match!("str") => {
                let s = args.into_iter().next().unwrap_or(Value::Str(String::new())).to_string();
                let chars: Vec<Value> = s.chars().map(|c| Value::Str(c.to_string())).collect();
                Some(Ok(Value::Stream(chars)))
            }
            "trim_start" if ns_match!("str") => {
                let s = args.into_iter().next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Str(s.trim_start().to_string())))
            }
            "trim_end" if ns_match!("str") => {
                let s = args.into_iter().next().unwrap_or(Value::Str(String::new())).to_string();
                Some(Ok(Value::Str(s.trim_end().to_string())))
            }
            // --- regex ---
            "regex_match" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let pattern = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(match regex::Regex::new(&pattern) {
                    Ok(re) => Ok(Value::Bool(re.is_match(&s))),
                    Err(e) => Err(format!("regex_match: pattern invalide: {}", e)),
                })
            }
            "regex_find" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let pattern = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(match regex::Regex::new(&pattern) {
                    Ok(re) => match re.find(&s) {
                        Some(m) => Ok(Value::Str(m.as_str().to_string())),
                        None => Ok(Value::Null),
                    },
                    Err(e) => Err(format!("regex_find: pattern invalide: {}", e)),
                })
            }
            "regex_find_all" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let pattern = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(match regex::Regex::new(&pattern) {
                    Ok(re) => {
                        let matches: Vec<Value> = re.find_iter(&s)
                            .map(|m| Value::Str(m.as_str().to_string()))
                            .collect();
                        Ok(Value::Stream(matches))
                    }
                    Err(e) => Err(format!("regex_find_all: pattern invalide: {}", e)),
                })
            }
            "regex_replace" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let pattern = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let replacement = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(match regex::Regex::new(&pattern) {
                    Ok(re) => Ok(Value::Str(re.replace_all(&s, replacement.as_str()).to_string())),
                    Err(e) => Err(format!("regex_replace: pattern invalide: {}", e)),
                })
            }
            "regex_split" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let pattern = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(match regex::Regex::new(&pattern) {
                    Ok(re) => {
                        let parts: Vec<Value> = re.split(&s)
                            .map(|p| Value::Str(p.to_string()))
                            .collect();
                        Ok(Value::Stream(parts))
                    }
                    Err(e) => Err(format!("regex_split: pattern invalide: {}", e)),
                })
            }
            "regex_captures" if ns_match!("str") => {
                let mut it = args.into_iter();
                let s = it.next().unwrap_or(Value::Str(String::new())).to_string();
                let pattern = it.next().unwrap_or(Value::Str(String::new())).to_string();
                Some(match regex::Regex::new(&pattern) {
                    Ok(re) => match re.captures(&s) {
                        Some(caps) => {
                            let groups: Vec<Value> = caps.iter()
                                .map(|m| match m {
                                    Some(m) => Value::Str(m.as_str().to_string()),
                                    None => Value::Null,
                                })
                                .collect();
                            Ok(Value::Stream(groups))
                        }
                        None => Ok(Value::Null),
                    },
                    Err(e) => Err(format!("regex_captures: pattern invalide: {}", e)),
                })
            }
            // --- sleep ---
            "sleep" if ns.is_none() => {
                let ms = match args.into_iter().next() {
                    Some(Value::Int(n)) => n as u64,
                    Some(Value::Float(f)) => f as u64,
                    _ => return Some(Err("sleep: durée en ms attendue".into())),
                };
                std::thread::sleep(std::time::Duration::from_millis(ms));
                Some(Ok(Value::Null))
            }
            // --- help ---
            "help" if ns.is_none() => {
                let topic = args.into_iter().next().map(|v| v.to_string());
                Some(Ok(Value::Str(Self::builtin_help(topic.as_deref()))))
            }
            // --- JSON ---
            "json_parse" if ns.is_none() => {
                let s = match args.into_iter().next() {
                    Some(Value::Str(s)) => s,
                    _ => return Some(Err("json_parse: chaîne attendue".into())),
                };
                Some(Self::json_parse_value(&s))
            }
            "json_stringify" if ns.is_none() => {
                let val = args.into_iter().next().unwrap_or(Value::Null);
                Some(Ok(Value::Str(Self::json_stringify_value(&val))))
            }
            // --- random ---
            "random" if ns.is_none() => {
                let mut buf = [0u8; 8];
                getrandom::getrandom(&mut buf).unwrap();
                let bits = u64::from_le_bytes(buf) >> 11;
                let f = (bits as f64) / ((1u64 << 53) as f64);
                Some(Ok(Value::Float(f)))
            }
            "random_int" if ns.is_none() => {
                let mut it = args.into_iter();
                let min = match it.next() {
                    Some(Value::Int(n)) => n,
                    _ => return Some(Err("random_int: min entier attendu".into())),
                };
                let max = match it.next() {
                    Some(Value::Int(n)) => n,
                    _ => return Some(Err("random_int: max entier attendu".into())),
                };
                if min > max {
                    return Some(Err("random_int: min > max".into()));
                }
                let range = (max - min + 1) as u64;
                let mut buf = [0u8; 8];
                getrandom::getrandom(&mut buf).unwrap();
                let r = u64::from_le_bytes(buf) % range;
                Some(Ok(Value::Int(min + r as i64)))
            }
            _ => None,
        }
    }

    // --- JSON parser ---

    fn json_parse_value(input: &str) -> Result<Value, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("json_parse: entrée vide".into());
        }
        let (val, rest) = Self::json_parse_inner(trimmed)?;
        if !rest.trim().is_empty() {
            return Err(format!("json_parse: caractères inattendus après la valeur: {}", &rest[..rest.len().min(20)]));
        }
        Ok(val)
    }

    fn json_parse_inner(s: &str) -> Result<(Value, &str), String> {
        let s = s.trim_start();
        if s.is_empty() {
            return Err("json_parse: fin inattendue".into());
        }
        match s.as_bytes()[0] {
            b'"' => Self::json_parse_string(s),
            b'{' => Self::json_parse_object(s),
            b'[' => Self::json_parse_array(s),
            b't' if s.starts_with("true") => Ok((Value::Bool(true), &s[4..])),
            b'f' if s.starts_with("false") => Ok((Value::Bool(false), &s[5..])),
            b'n' if s.starts_with("null") => Ok((Value::Null, &s[4..])),
            _ => Self::json_parse_number(s),
        }
    }

    fn json_parse_string(s: &str) -> Result<(Value, &str), String> {
        let inner = &s[1..]; // skip opening "
        let mut result = String::new();
        let mut idx = 0;
        let bytes = inner.as_bytes();
        while idx < bytes.len() {
            match bytes[idx] {
                b'"' => return Ok((Value::Str(result), &inner[idx + 1..])),
                b'\\' => {
                    idx += 1;
                    if idx >= bytes.len() {
                        return Err("json_parse: échappement incomplet".into());
                    }
                    match bytes[idx] {
                        b'n' => result.push('\n'),
                        b't' => result.push('\t'),
                        b'r' => result.push('\r'),
                        b'"' => result.push('"'),
                        b'\\' => result.push('\\'),
                        b'/' => result.push('/'),
                        c => { result.push('\\'); result.push(c as char); }
                    }
                    idx += 1;
                }
                _ => {
                    let ch = inner[idx..].chars().next().unwrap();
                    result.push(ch);
                    idx += ch.len_utf8();
                }
            }
        }
        Err("json_parse: chaîne non terminée".into())
    }

    fn json_parse_object(s: &str) -> Result<(Value, &str), String> {
        let mut s = s[1..].trim_start(); // skip {
        let mut entries = Vec::new();
        if s.starts_with('}') {
            return Ok((Value::Map(entries), &s[1..]));
        }
        loop {
            let s_trimmed = s.trim_start();
            if !s_trimmed.starts_with('"') {
                return Err("json_parse: clé de chaîne attendue dans l'objet".into());
            }
            let (key_val, rest) = Self::json_parse_string(s_trimmed)?;
            let key = match key_val { Value::Str(k) => k, _ => unreachable!() };
            let rest = rest.trim_start();
            if !rest.starts_with(':') {
                return Err("json_parse: ':' attendu après la clé".into());
            }
            let (val, rest) = Self::json_parse_inner(&rest[1..])?;
            entries.push((key, val));
            let rest = rest.trim_start();
            if rest.starts_with('}') {
                return Ok((Value::Map(entries), &rest[1..]));
            }
            if rest.starts_with(',') {
                s = &rest[1..];
            } else {
                return Err("json_parse: ',' ou '}}' attendu dans l'objet".into());
            }
        }
    }

    fn json_parse_array(s: &str) -> Result<(Value, &str), String> {
        let mut s = s[1..].trim_start(); // skip [
        let mut items = Vec::new();
        if s.starts_with(']') {
            return Ok((Value::Stream(items), &s[1..]));
        }
        loop {
            let (val, rest) = Self::json_parse_inner(s)?;
            items.push(val);
            let rest = rest.trim_start();
            if rest.starts_with(']') {
                return Ok((Value::Stream(items), &rest[1..]));
            }
            if rest.starts_with(',') {
                s = rest[1..].trim_start();
            } else {
                return Err("json_parse: ',' ou ']' attendu dans le tableau".into());
            }
        }
    }

    fn json_parse_number(s: &str) -> Result<(Value, &str), String> {
        let mut end = 0;
        let mut is_float = false;
        let bytes = s.as_bytes();
        if end < bytes.len() && bytes[end] == b'-' {
            end += 1;
        }
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end < bytes.len() && bytes[end] == b'.' {
            is_float = true;
            end += 1;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
        }
        if end < bytes.len() && (bytes[end] == b'e' || bytes[end] == b'E') {
            is_float = true;
            end += 1;
            if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
                end += 1;
            }
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
        }
        if end == 0 || (end == 1 && bytes[0] == b'-') {
            return Err(format!("json_parse: valeur inattendue: {}", &s[..s.len().min(20)]));
        }
        let num_str = &s[..end];
        if is_float {
            match num_str.parse::<f64>() {
                Ok(f) => Ok((Value::Float(f), &s[end..])),
                Err(e) => Err(format!("json_parse: nombre invalide: {}", e)),
            }
        } else {
            match num_str.parse::<i64>() {
                Ok(n) => Ok((Value::Int(n), &s[end..])),
                Err(_) => match num_str.parse::<f64>() {
                    Ok(f) => Ok((Value::Float(f), &s[end..])),
                    Err(e) => Err(format!("json_parse: nombre invalide: {}", e)),
                },
            }
        }
    }

    // --- JSON stringify ---

    fn json_stringify_value(val: &Value) -> String {
        match val {
            Value::Null => "null".into(),
            Value::Bool(b) => if *b { "true" } else { "false" }.into(),
            Value::Int(n) => n.to_string(),
            Value::Float(f) => {
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    format!("{:.1}", f)
                } else {
                    f.to_string()
                }
            }
            Value::Str(s) => {
                let mut out = String::with_capacity(s.len() + 2);
                out.push('"');
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\t' => out.push_str("\\t"),
                        '\r' => out.push_str("\\r"),
                        c => out.push(c),
                    }
                }
                out.push('"');
                out
            }
            Value::Stream(items) => {
                let parts: Vec<String> = items.iter().map(Self::json_stringify_value).collect();
                format!("[{}]", parts.join(","))
            }
            Value::Map(entries) => {
                let parts: Vec<String> = entries.iter().map(|(k, v)| {
                    format!("{}:{}", Self::json_stringify_value(&Value::Str(k.clone())), Self::json_stringify_value(v))
                }).collect();
                format!("{{{}}}", parts.join(","))
            }
            Value::Fn { .. } => "null".into(),
        }
    }

    // --- help ---

    fn builtin_help(topic: Option<&str>) -> String {
        match topic {
            None => {
                let mut h = String::from("Fonctions disponibles :\n\n");
                h.push_str("  Général        : echo, typeof, len, range, read, sleep, help\n");
                h.push_str("  Chaînes        : trim, upper, lower, split, join, replace, substr, contains,\n");
                h.push_str("                   starts_with, ends_with, index_of, repeat, pad_left, pad_right,\n");
                h.push_str("                   chars, trim_start, trim_end\n");
                h.push_str("  Math           : min, max, floor, ceil, round, sqrt, abs, sort, reverse\n");
                h.push_str("  Listes         : head, tail, first, last, sum, flatten, zip, wc, push, pop,\n");
                h.push_str("                   remove, set, len, range\n");
                h.push_str("  Map            : keys, values, has_key\n");
                h.push_str("  Regex          : regex_match, regex_find, regex_find_all, regex_replace,\n");
                h.push_str("                   regex_split, regex_captures\n");
                h.push_str("  JSON           : json_parse, json_stringify\n");
                h.push_str("  Aléatoire      : random, random_int\n");
                h.push_str("  Conversion     : to_int, to_float, to_str\n");
                h.push_str("  Fichiers       : open, readline, read_chunk, writeline, close, lines\n");
                h.push_str("  Pipes          : each, where, map, sort_by, count\n");
                h.push_str("  Contrôle       : if/else, for, while, match, try/catch, throw, with\n");
                h.push_str("  Opérateurs     : in, not in, is, ??, ?., ? :\n");
                h.push_str("\nTapez (help \"nom\") pour l'aide d'une fonction.");
                h
            }
            Some(name) => {
                match name {
                    "echo" => "echo <val>... — Affiche les valeurs séparées par des espaces.".into(),
                    "typeof" => "typeof <val> — Retourne le type : int, float, str, bool, stream, map, fn, null.".into(),
                    "len" => "len <val> — Longueur d'une chaîne, d'un tableau ou d'une map.".into(),
                    "range" => "range <min> <max> — Crée un tableau [min..max[.".into(),
                    "read" => "read [prompt] — Lit une ligne depuis stdin. Retourne null en EOF.".into(),
                    "sleep" => "sleep <ms> — Attend le nombre de millisecondes donné.".into(),
                    "help" => "help [nom] — Affiche l'aide générale ou l'aide d'une fonction.".into(),
                    "trim" => "trim <str> — Supprime les espaces en début et fin.".into(),
                    "upper" => "upper <str> — Convertit en majuscules.".into(),
                    "lower" => "lower <str> — Convertit en minuscules.".into(),
                    "split" => "split <str> <sep> — Découpe une chaîne par le séparateur.".into(),
                    "join" => "join <arr> <sep> — Joint les éléments avec le séparateur.".into(),
                    "replace" => "replace <str> <old> <new> — Remplace les occurrences.".into(),
                    "substr" => "substr <str> <start> [len] — Sous-chaîne depuis start.".into(),
                    "contains" => "contains <str> <sub> — Teste si la chaîne contient sub.".into(),
                    "starts_with" => "starts_with <str> <prefix> — Teste le début.".into(),
                    "ends_with" => "ends_with <str> <suffix> — Teste la fin.".into(),
                    "index_of" => "index_of <str> <sub> — Position de sub (-1 si absent).".into(),
                    "repeat" => "repeat <str> <n> — Répète la chaîne n fois.".into(),
                    "pad_left" => "pad_left <str> <n> <char> — Complète à gauche.".into(),
                    "pad_right" => "pad_right <str> <n> <char> — Complète à droite.".into(),
                    "chars" => "chars <str> — Tableau des caractères.".into(),
                    "trim_start" => "trim_start <str> — Supprime les espaces en début.".into(),
                    "trim_end" => "trim_end <str> — Supprime les espaces en fin.".into(),
                    "min" => "min <a> <b> — Le plus petit des deux.".into(),
                    "max" => "max <a> <b> — Le plus grand des deux.".into(),
                    "floor" => "floor <n> — Arrondi vers le bas.".into(),
                    "ceil" => "ceil <n> — Arrondi vers le haut.".into(),
                    "round" => "round <n> — Arrondi au plus proche.".into(),
                    "sqrt" => "sqrt <n> — Racine carrée.".into(),
                    "abs" => "abs <n> — Valeur absolue.".into(),
                    "sort" => "sort <arr> — Trie un tableau.".into(),
                    "reverse" => "reverse <arr> — Inverse un tableau.".into(),
                    "head" => "head <arr> <n> — Les n premiers éléments.".into(),
                    "tail" => "tail <arr> <n> — Les n derniers éléments.".into(),
                    "first" => "first <arr> — Le premier élément.".into(),
                    "last" => "last <arr> — Le dernier élément.".into(),
                    "sum" => "sum <arr> — Somme des éléments.".into(),
                    "flatten" => "flatten <arr> — Aplatit un tableau imbriqué.".into(),
                    "zip" => "zip <arr1> <arr2> — Fusionne deux tableaux en paires.".into(),
                    "push" => "push <arr> <val> — Ajoute un élément à la fin.".into(),
                    "pop" => "pop <arr> — Retire le dernier élément.".into(),
                    "remove" => "remove <arr> <idx> — Retire l'élément à l'index.".into(),
                    "set" => "set <arr> <idx> <val> — Remplace l'élément à l'index.".into(),
                    "keys" => "keys <map> — Tableau des clés.".into(),
                    "values" => "values <map> — Tableau des valeurs.".into(),
                    "has_key" => "has_key <map> <key> — Teste si la clé existe.".into(),
                    "regex_match" => "regex_match <str> <pattern> — Teste si le pattern correspond.".into(),
                    "regex_find" => "regex_find <str> <pattern> — Première correspondance.".into(),
                    "regex_find_all" => "regex_find_all <str> <pattern> — Toutes les correspondances.".into(),
                    "regex_replace" => "regex_replace <str> <pattern> <repl> — Remplace par regex.".into(),
                    "regex_split" => "regex_split <str> <pattern> — Découpe par regex.".into(),
                    "regex_captures" => "regex_captures <str> <pattern> — Groupes de capture.".into(),
                    "json_parse" => "json_parse <str> — Parse une chaîne JSON en valeur.".into(),
                    "json_stringify" => "json_stringify <val> — Sérialise une valeur en JSON.".into(),
                    "random" => "random — Flottant aléatoire dans [0, 1).".into(),
                    "random_int" => "random_int <min> <max> — Entier aléatoire dans [min, max].".into(),
                    "to_int" => "to_int <val> — Convertit en entier.".into(),
                    "to_float" => "to_float <val> — Convertit en flottant.".into(),
                    "to_str" => "to_str <val> — Convertit en chaîne.".into(),
                    "throw" => "throw <msg> — Lève une erreur (récupérable avec try/catch).".into(),
                    "in" => "expr in collection — Teste l'appartenance (tableau, map, chaîne).".into(),
                    "not in" => "expr not in collection — Teste la non-appartenance.".into(),
                    "is" => "expr is type — Teste le type (int, str, bool, null, ...).".into(),
                    "open" => "open <path> [mode] — Ouvre un fichier (mode: \"r\", \"w\", \"a\"). Retourne un handle.".into(),
                    "readline" => "readline <handle> — Lit la ligne suivante. Retourne null en fin de fichier.".into(),
                    "read_chunk" => "read_chunk <handle> <n> — Lit n caractères. Retourne null en fin de fichier.".into(),
                    "writeline" => "writeline <handle> <text> — Écrit une ligne dans le fichier.".into(),
                    "close" => "close <handle> — Ferme le fichier (écrit sur disque en mode w/a).".into(),
                    "lines" => "lines <path> — Retourne un tableau des lignes du fichier.".into(),
                    "with" => "with (open ...) as f { ... } — Bloc avec fermeture automatique du fichier.".into(),
                    _ => format!("Pas d'aide pour '{}'.", name),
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

    fn interpolate(&mut self, s: &str, fs: &mut Filesystem, cwd: &mut String, disk_path: &str, password: &str) -> String {
        let mut result = String::new();
        let chars: Vec<char> = s.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '$' {
                i += 1;
                if i < chars.len() && chars[i] == '{' {
                    i += 1;
                    let start = i;
                    let mut depth = 1;
                    while i < chars.len() && depth > 0 {
                        match chars[i] {
                            '{' => depth += 1,
                            '}' => depth -= 1,
                            _ => {}
                        }
                        if depth > 0 { i += 1; }
                    }
                    let expr_str: String = chars[start..i].iter().collect();
                    if i < chars.len() { i += 1; }
                    if let Ok(val) = self.eval_interpolation_expr(&expr_str, fs, cwd, disk_path, password) {
                        result.push_str(&val.to_string());
                    }
                } else {
                    let start = i;
                    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                        i += 1;
                    }
                    let name: String = chars[start..i].iter().collect();
                    if !name.is_empty() {
                        let mut val = self.get_var(&name);
                        while i < chars.len() && chars[i] == '.' {
                            let dot_pos = i;
                            i += 1;
                            let field_start = i;
                            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                                i += 1;
                            }
                            if i == field_start {
                                i = dot_pos;
                                break;
                            }
                            let field: String = chars[field_start..i].iter().collect();
                            val = match val {
                                Value::Map(ref entries) => entries
                                    .iter()
                                    .find(|(k, _)| k == &field)
                                    .map(|(_, v)| v.clone())
                                    .unwrap_or(Value::Str(String::new())),
                                _ => Value::Str(String::new()),
                            };
                        }
                        result.push_str(&val.to_string());
                    } else {
                        result.push('$');
                    }
                }
            } else {
                result.push(chars[i]);
                i += 1;
            }
        }
        result
    }

    fn eval_interpolation_expr(&mut self, expr_str: &str, fs: &mut Filesystem, cwd: &mut String, disk_path: &str, password: &str) -> Result<Value, String> {
        use crate::lang::lexer::Lexer;
        use crate::lang::parser::Parser;
        let tokens = Lexer::new(&format!("({})", expr_str)).tokenize()?;
        let mut parser = Parser::new(tokens);
        let expr = parser.parse_expr_public()?;
        self.eval_expr(&expr, fs, cwd, disk_path, password)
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

    fn run_with_output(input: &str) -> (Interpreter, String) {
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        let mut cwd = String::from("/");
        let tokens = Lexer::new(input).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        let output = interp.exec_block_capture(&stmts, &mut fs, &mut cwd, "", "");
        (interp, output)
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
        let tokens = Lexer::new(r#"echo "hello world" -> test.txt"#).tokenize().unwrap();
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

    #[test]
    fn test_range_produces_stream() {
        let (interp, _, _) = run_capture("r = (1..5)");
        match interp.variables.get("r") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 5);
                assert_eq!(v[0], Value::Int(1));
                assert_eq!(v[4], Value::Int(5));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_each_iterates() {
        let (interp, _, _) =
            run_capture("sum = 0 ; (1..5) | each { sum = ($sum + $it) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(15)));
    }

    #[test]
    fn test_where_filters() {
        let (interp, _, _) = run_capture(
            "r = (1..10) ; cnt = 0 ; ($r) | where ($it > 5) | each { cnt = ($cnt + 1) }",
        );
        assert_eq!(interp.variables.get("cnt"), Some(&Value::Int(5)));
    }

    #[test]
    fn test_map_transforms() {
        let (interp, _, _) =
            run_capture("sum = 0 ; (1..3) | map ($it * 10) | each { sum = ($sum + $it) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(60)));
    }

    #[test]
    fn test_count_elements() {
        let path = std::env::temp_dir().join("pocshell_test_count.fs");
        let path_str = path.to_str().unwrap();
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        let mut cwd = String::from("/");
        let tokens = Lexer::new("(1..10) | where ($it % 2 == 0) | count -> /count.txt")
            .tokenize()
            .unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        interp.exec(&stmts, &mut fs, &mut cwd, path_str, "test");
        let ino = fs.find("/count.txt").expect("file should exist");
        let data = fs.read_file_data(ino);
        assert_eq!(String::from_utf8_lossy(&data), "5\n");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_stream_chain() {
        let (interp, _, _) = run_capture(
            "total = 0 ; (1..100) | where ($it % 3 == 0) | map ($it * 2) | each { total = ($total + $it) }",
        );
        let expected: i64 = (1..=100).filter(|x| x % 3 == 0).map(|x| x * 2).sum();
        assert_eq!(interp.variables.get("total"), Some(&Value::Int(expected)));
    }

    #[test]
    fn test_it_variable() {
        let (interp, _, _) = run_capture("(5..5) | each { x = $it }");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(5)));
    }

    #[test]
    fn test_stream_assign_and_reuse() {
        let (interp, _, _) = run_capture("r = (1..3) ; sum = 0 ; ($r) | each { sum = ($sum + $it) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(6)));
    }

    #[test]
    fn test_fn_basic_call() {
        let (_, out) = run_with_output("fn greet(name) { echo hello $name } ; greet Alice");
        assert_eq!(out.trim(), "hello Alice");
    }

    #[test]
    fn test_fn_return_value() {
        let (interp, _, _) = run_capture("fn double(x) { return ($x * 2) } ; r = (double 5)");
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(10)));
    }

    #[test]
    fn test_fn_recursion() {
        let (interp, _, _) = run_capture(
            "fn fact(n) { if ($n <= 1) { return 1 } ; return ($n * (fact ($n - 1))) } ; r = (fact 5)",
        );
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(120)));
    }

    #[test]
    fn test_fn_param_scope() {
        let (interp, _, _) = run_capture("a = 1 ; fn f(a) { a = 99 } ; f 0");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(1)));
    }

    #[test]
    fn test_fn_no_return() {
        let (_, out) = run_with_output("fn say_hi() { echo bonjour } ; say_hi");
        assert_eq!(out.trim(), "bonjour");
    }

    #[test]
    fn test_fn_multiple_params() {
        let (interp, _, _) = run_capture(
            "fn add(a b) { return ($a + $b) } ; r = (add 3 7)",
        );
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(10)));
    }

    #[test]
    fn test_fn_return_in_loop() {
        let (interp, _, _) = run_capture(
            "fn first_even() { for i in (1..10) { if ($i % 2 == 0) { return $i } } } ; r = (first_even)",
        );
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(2)));
    }

    // --- string built-in functions ---

    #[test]
    fn test_len_string() {
        let (interp, _, _) = run_capture(r#"n = (len "hello")"#);
        assert_eq!(interp.variables.get("n"), Some(&Value::Int(5)));
    }

    #[test]
    fn test_len_stream() {
        let (interp, _, _) = run_capture("n = (len (1..10))");
        assert_eq!(interp.variables.get("n"), Some(&Value::Int(10)));
    }

    #[test]
    fn test_trim() {
        let (interp, _, _) = run_capture(r#"s = (trim "  hello  ")"#);
        assert_eq!(interp.variables.get("s"), Some(&Value::Str("hello".into())));
    }

    #[test]
    fn test_upper() {
        let (interp, _, _) = run_capture(r#"s = (upper "hello")"#);
        assert_eq!(interp.variables.get("s"), Some(&Value::Str("HELLO".into())));
    }

    #[test]
    fn test_lower() {
        let (interp, _, _) = run_capture(r#"s = (lower "HELLO")"#);
        assert_eq!(interp.variables.get("s"), Some(&Value::Str("hello".into())));
    }

    #[test]
    fn test_contains() {
        let (interp, _, _) = run_capture(r#"r = (contains "hello world" "world")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_starts_with() {
        let (interp, _, _) = run_capture(r#"r = (starts_with "hello" "hel")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_ends_with() {
        let (interp, _, _) = run_capture(r#"r = (ends_with "hello" "llo")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_replace() {
        let (interp, _, _) = run_capture(r#"s = (replace "hello world" "world" "rust")"#);
        assert_eq!(interp.variables.get("s"), Some(&Value::Str("hello rust".into())));
    }

    #[test]
    fn test_substr() {
        let (interp, _, _) = run_capture(r#"s = (substr "hello" 1 3)"#);
        assert_eq!(interp.variables.get("s"), Some(&Value::Str("ell".into())));
    }

    #[test]
    fn test_substr_no_len() {
        let (interp, _, _) = run_capture(r#"s = (substr "hello" 2)"#);
        assert_eq!(interp.variables.get("s"), Some(&Value::Str("llo".into())));
    }

    #[test]
    fn test_split() {
        let (interp, _, _) = run_capture(r#"r = (split "a,b,c" ",")"#);
        match interp.variables.get("r") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 3);
                assert_eq!(v[0], Value::Str("a".into()));
                assert_eq!(v[2], Value::Str("c".into()));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_join() {
        let (interp, _, _) = run_capture(r#"r = (join (split "a,b,c" ",") "-")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Str("a-b-c".into())));
    }

    #[test]
    fn test_split_join_pipeline() {
        let (interp, _, _) = run_capture(
            r#"words = (split "hello world foo" " ") ; n = (len $words)"#,
        );
        assert_eq!(interp.variables.get("n"), Some(&Value::Int(3)));
    }

    #[test]
    fn test_string_ops_in_command() {
        let (_, out) = run_with_output(r#"upper "hello""#);
        assert_eq!(out.trim(), "HELLO");
    }

    // --- arrays and maps ---

    #[test]
    fn test_array_literal() {
        let (interp, _, _) = run_capture("a = [1, 2, 3]");
        match interp.variables.get("a") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 3);
                assert_eq!(v[0], Value::Int(1));
                assert_eq!(v[2], Value::Int(3));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_array_empty() {
        let (interp, _, _) = run_capture("a = []");
        match interp.variables.get("a") {
            Some(Value::Stream(v)) => assert_eq!(v.len(), 0),
            other => panic!("expected empty stream, got {:?}", other),
        }
    }

    #[test]
    fn test_array_index() {
        let (interp, _, _) = run_capture("a = [10, 20, 30] ; r = ($a[1])");
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(20)));
    }

    #[test]
    fn test_array_with_exprs() {
        let (interp, _, _) = run_capture("x = 5 ; a = [$x, ($x + 1), ($x * 2)]");
        match interp.variables.get("a") {
            Some(Value::Stream(v)) => {
                assert_eq!(v[0], Value::Int(5));
                assert_eq!(v[1], Value::Int(6));
                assert_eq!(v[2], Value::Int(10));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_array_len() {
        let (interp, _, _) = run_capture("a = [1, 2, 3, 4] ; n = (len $a)");
        assert_eq!(interp.variables.get("n"), Some(&Value::Int(4)));
    }

    #[test]
    fn test_array_each() {
        let (interp, _, _) = run_capture(
            r#"a = ["a", "b", "c"] ; r = "" ; ($a) | each { r = ($r + $it) }"#,
        );
        assert_eq!(interp.variables.get("r"), Some(&Value::Str("abc".into())));
    }

    #[test]
    fn test_map_literal() {
        let (interp, _, _) = run_capture(r#"m = {name: "Alice", age: 30}"#);
        match interp.variables.get("m") {
            Some(Value::Map(entries)) => {
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[0], ("name".to_string(), Value::Str("Alice".into())));
                assert_eq!(entries[1], ("age".to_string(), Value::Int(30)));
            }
            other => panic!("expected map, got {:?}", other),
        }
    }

    #[test]
    fn test_map_empty() {
        let (interp, _, _) = run_capture("m = {}");
        match interp.variables.get("m") {
            Some(Value::Map(entries)) => assert_eq!(entries.len(), 0),
            other => panic!("expected empty map, got {:?}", other),
        }
    }

    #[test]
    fn test_map_index() {
        let (interp, _, _) = run_capture(r#"m = {name: "Alice", age: 30} ; r = ($m["name"])"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Str("Alice".into())));
    }

    #[test]
    fn test_map_keys() {
        let (interp, _, _) = run_capture(r#"m = {a: 1, b: 2} ; k = (keys $m)"#);
        match interp.variables.get("k") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[0], Value::Str("a".into()));
                assert_eq!(v[1], Value::Str("b".into()));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_map_values() {
        let (interp, _, _) = run_capture(r#"m = {x: 10, y: 20} ; v = (values $m)"#);
        match interp.variables.get("v") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[0], Value::Int(10));
                assert_eq!(v[1], Value::Int(20));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_map_has_key() {
        let (interp, _, _) = run_capture(r#"m = {name: "Alice"} ; r = (has_key $m "name") ; s = (has_key $m "age")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
        assert_eq!(interp.variables.get("s"), Some(&Value::Bool(false)));
    }

    #[test]
    fn test_map_len() {
        let (interp, _, _) = run_capture(r#"m = {a: 1, b: 2, c: 3} ; n = (len $m)"#);
        assert_eq!(interp.variables.get("n"), Some(&Value::Int(3)));
    }

    #[test]
    fn test_string_index() {
        let (interp, _, _) = run_capture(r#"s = "hello" ; r = ($s[1])"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Str("e".into())));
    }

    #[test]
    fn test_nested_array() {
        let (interp, _, _) = run_capture("a = [[1, 2], [3, 4]] ; r = ($a[1][0])");
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(3)));
    }

    // --- mutation commands ---

    #[test]
    fn test_push() {
        let (interp, _, _) = run_capture("a = [1, 2] ; push $a 3");
        match interp.variables.get("a") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 3);
                assert_eq!(v[2], Value::Int(3));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_pop() {
        let (interp, _, _) = run_capture("a = [1, 2, 3] ; pop $a ; n = (len $a)");
        assert_eq!(interp.variables.get("n"), Some(&Value::Int(2)));
    }

    #[test]
    fn test_pop_returns_value() {
        let (_, out) = run_with_output("a = [10, 20, 30] ; pop $a");
        assert_eq!(out.trim(), "30");
    }

    #[test]
    fn test_set_array() {
        let (interp, _, _) = run_capture("a = [1, 2, 3] ; set $a 1 99");
        match interp.variables.get("a") {
            Some(Value::Stream(v)) => assert_eq!(v[1], Value::Int(99)),
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_set_map() {
        let (interp, _, _) = run_capture(r#"m = {x: 1} ; set $m "x" 42 ; set $m "y" 10"#);
        match interp.variables.get("m") {
            Some(Value::Map(entries)) => {
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[0], ("x".to_string(), Value::Int(42)));
                assert_eq!(entries[1], ("y".to_string(), Value::Int(10)));
            }
            other => panic!("expected map, got {:?}", other),
        }
    }

    #[test]
    fn test_remove_array() {
        let (interp, _, _) = run_capture("a = [1, 2, 3] ; remove $a 1");
        match interp.variables.get("a") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[0], Value::Int(1));
                assert_eq!(v[1], Value::Int(3));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_remove_map() {
        let (interp, _, _) = run_capture(r#"m = {a: 1, b: 2, c: 3} ; remove $m "b""#);
        match interp.variables.get("m") {
            Some(Value::Map(entries)) => {
                assert_eq!(entries.len(), 2);
                assert!(entries.iter().all(|(k, _)| k != "b"));
            }
            other => panic!("expected map, got {:?}", other),
        }
    }

    // --- math builtins ---

    #[test]
    fn test_abs() {
        let (interp, _, _) = run_capture("a = (abs -5) ; b = (abs 3)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(5)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(3)));
    }

    #[test]
    fn test_min_max_two_args() {
        let (interp, _, _) = run_capture("a = (min 3 7) ; b = (max 3 7)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(3)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(7)));
    }

    #[test]
    fn test_min_max_stream() {
        let (interp, _, _) = run_capture("a = (min [5, 1, 3]) ; b = (max [5, 1, 3])");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(1)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(5)));
    }

    #[test]
    fn test_floor_ceil_round() {
        let (interp, _, _) = run_capture("a = (floor 3.7) ; b = (ceil 3.2) ; c = (round 3.5)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(3)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(4)));
        assert_eq!(interp.variables.get("c"), Some(&Value::Int(4)));
    }

    #[test]
    fn test_sqrt() {
        let (interp, _, _) = run_capture("r = (sqrt 16)");
        assert_eq!(interp.variables.get("r"), Some(&Value::Float(4.0)));
    }

    #[test]
    fn test_sort() {
        let (interp, _, _) = run_capture("r = (sort [3, 1, 2])");
        match interp.variables.get("r") {
            Some(Value::Stream(v)) => {
                assert_eq!(v[0], Value::Int(1));
                assert_eq!(v[1], Value::Int(2));
                assert_eq!(v[2], Value::Int(3));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_reverse() {
        let (interp, _, _) = run_capture("r = (reverse [1, 2, 3])");
        match interp.variables.get("r") {
            Some(Value::Stream(v)) => {
                assert_eq!(v[0], Value::Int(3));
                assert_eq!(v[1], Value::Int(2));
                assert_eq!(v[2], Value::Int(1));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_reverse_string() {
        let (interp, _, _) = run_capture(r#"r = (reverse "hello")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Str("olleh".into())));
    }

    #[test]
    fn test_sort_strings() {
        let (interp, _, _) = run_capture(r#"r = (sort ["banana", "apple", "cherry"])"#);
        match interp.variables.get("r") {
            Some(Value::Stream(v)) => {
                assert_eq!(v[0], Value::Str("apple".into()));
                assert_eq!(v[1], Value::Str("banana".into()));
                assert_eq!(v[2], Value::Str("cherry".into()));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    // --- namespacing and stdlib ---

    #[test]
    fn test_typeof() {
        let (interp, _, _) = run_capture(r#"a = (typeof 42) ; b = (typeof "hello") ; c = (typeof [1,2]) ; d = (typeof true)"#);
        assert_eq!(interp.variables.get("a"), Some(&Value::Str("int".into())));
        assert_eq!(interp.variables.get("b"), Some(&Value::Str("str".into())));
        assert_eq!(interp.variables.get("c"), Some(&Value::Str("stream".into())));
        assert_eq!(interp.variables.get("d"), Some(&Value::Str("bool".into())));
    }

    #[test]
    fn test_typeof_map() {
        let (interp, _, _) = run_capture(r#"t = (typeof {a: 1})"#);
        assert_eq!(interp.variables.get("t"), Some(&Value::Str("map".into())));
    }

    #[test]
    fn test_namespace_str_upper() {
        let (interp, _, _) = run_capture(r#"r = (str:upper "hello")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Str("HELLO".into())));
    }

    #[test]
    fn test_namespace_math_sqrt() {
        let (interp, _, _) = run_capture("r = (math:sqrt 16)");
        assert_eq!(interp.variables.get("r"), Some(&Value::Float(4.0)));
    }

    #[test]
    fn test_namespace_map_keys() {
        let (interp, _, _) = run_capture(r#"m = {a: 1, b: 2} ; k = (map:keys $m)"#);
        match interp.variables.get("k") {
            Some(Value::Stream(v)) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[0], Value::Str("a".into()));
            }
            other => panic!("expected stream, got {:?}", other),
        }
    }

    #[test]
    fn test_user_fn_shadows_builtin() {
        let (interp, _, _) = run_capture(r#"fn upper(s) { return "custom" } ; r = (upper "hello") ; r2 = (str:upper "hello")"#);
        assert_eq!(interp.variables.get("r"), Some(&Value::Str("custom".into())));
        assert_eq!(interp.variables.get("r2"), Some(&Value::Str("HELLO".into())));
    }

    #[test]
    fn test_stdlib_abs() {
        let (interp, _, _) = run_capture("a = (abs -5) ; b = (math:abs -3)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(5)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(3)));
    }

    #[test]
    fn test_stdlib_starts_with() {
        let (interp, _, _) = run_capture(r#"a = (starts_with "hello" "hel") ; b = (str:starts_with "hello" "xyz")"#);
        assert_eq!(interp.variables.get("a"), Some(&Value::Bool(true)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Bool(false)));
    }

    #[test]
    fn test_stdlib_ends_with() {
        let (interp, _, _) = run_capture(r#"a = (ends_with "hello" "llo") ; b = (str:ends_with "hello" "xyz")"#);
        assert_eq!(interp.variables.get("a"), Some(&Value::Bool(true)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Bool(false)));
    }

    #[test]
    fn test_namespace_command_mode() {
        let (_, out) = run_with_output(r#"str:upper "hello""#);
        assert_eq!(out.trim(), "HELLO");
    }

    #[test]
    fn test_stdlib_abs_command() {
        let (_, out) = run_with_output("math:abs -5");
        assert_eq!(out.trim(), "5");
    }

    #[test]
    fn test_native_decl_parsed() {
        let (interp, _, _) = run_capture("a = (trim \"  hi  \")");
        assert_eq!(interp.variables.get("a"), Some(&Value::Str("hi".into())));
    }

    #[test]
    fn test_native_decl_map_keys() {
        let (interp, _, _) = run_capture(r#"a = (map:keys {x: 1, y: 2})"#);
        assert_eq!(interp.variables.get("a"), Some(&Value::Stream(vec![Value::Str("x".into()), Value::Str("y".into())])));
    }

    #[test]
    fn test_break_in_for() {
        let (interp, _, _) = run_capture("sum = 0 ; for i in (1..10) { if ($i == 4) { break } ; sum = ($sum + $i) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(6)));
    }

    #[test]
    fn test_continue_in_for() {
        let (interp, _, _) = run_capture("sum = 0 ; for i in (1..5) { if ($i == 3) { continue } ; sum = ($sum + $i) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(12)));
    }

    #[test]
    fn test_break_in_while() {
        let (interp, _, _) = run_capture("i = 0 ; while (true) { i = ($i + 1) ; if ($i == 5) { break } }");
        assert_eq!(interp.variables.get("i"), Some(&Value::Int(5)));
    }

    #[test]
    fn test_continue_in_while() {
        let (interp, _, _) = run_capture("sum = 0 ; i = 0 ; while ($i < 5) { i = ($i + 1) ; if ($i == 3) { continue } ; sum = ($sum + $i) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(12)));
    }

    #[test]
    fn test_closure_basic() {
        let (interp, _, _) = run_capture("double = fn(x) { return ($x * 2) } ; r = (double 5)");
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(10)));
    }

    #[test]
    fn test_closure_no_return() {
        let (_, out) = run_with_output("greet = fn(name) { echo \"hello $name\" } ; greet world");
        assert_eq!(out.trim(), "hello world");
    }

    #[test]
    fn test_closure_as_argument() {
        let (interp, _, _) = run_capture("fn apply(f x) { return (f $x) } ; double = fn(x) { return ($x * 2) } ; r = (apply $double 7)");
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(14)));
    }

    #[test]
    fn test_typeof_closure() {
        let (interp, _, _) = run_capture("f = fn(x) { return $x } ; t = (typeof $f)");
        assert_eq!(interp.variables.get("t"), Some(&Value::Str("fn".into())));
    }

    #[test]
    fn test_comment_inline() {
        let (interp, _, _) = run_capture("x = 42 # this is a comment");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(42)));
    }

    #[test]
    fn test_comment_full_line() {
        let (interp, _, _) = run_capture("# full line comment\nx = 10");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(10)));
    }

    #[test]
    fn test_for_in_array() {
        let (interp, _, _) = run_capture("sum = 0 ; for x in [10, 20, 30] { sum = ($sum + $x) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(60)));
    }

    #[test]
    fn test_for_in_variable() {
        let (interp, _, _) = run_capture("arr = [1, 2, 3] ; sum = 0 ; for x in $arr { sum = ($sum + $x) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(6)));
    }

    #[test]
    fn test_for_in_string() {
        let (_, out) = run_with_output(r#"for c in "abc" { echo $c }"#);
        assert_eq!(out.trim(), "a\nb\nc");
    }

    #[test]
    fn test_for_in_map_keys() {
        let (interp, _, _) = run_capture(r#"result = "" ; for k in {a: 1, b: 2} { result = "$result$k" }"#);
        assert_eq!(interp.variables.get("result"), Some(&Value::Str("ab".into())));
    }

    #[test]
    fn test_for_in_range() {
        let (interp, _, _) = run_capture("sum = 0 ; for i in (1..3) { sum = ($sum + $i) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(6)));
    }

    #[test]
    fn test_for_in_break() {
        let (interp, _, _) = run_capture("sum = 0 ; for x in [1, 2, 3, 4, 5] { if ($x == 4) { break } ; sum = ($sum + $x) }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(6)));
    }

    #[test]
    fn test_compound_add() {
        let (interp, _, _) = run_capture("x = 10 ; x += 5");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(15)));
    }

    #[test]
    fn test_compound_sub() {
        let (interp, _, _) = run_capture("x = 10 ; x -= 3");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(7)));
    }

    #[test]
    fn test_compound_mul() {
        let (interp, _, _) = run_capture("x = 4 ; x *= 3");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(12)));
    }

    #[test]
    fn test_compound_div() {
        let (interp, _, _) = run_capture("x = 20 ; x /= 4");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(5)));
    }

    #[test]
    fn test_compound_mod() {
        let (interp, _, _) = run_capture("x = 10 ; x %= 3");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(1)));
    }

    #[test]
    fn test_compound_in_loop() {
        let (interp, _, _) = run_capture("sum = 0 ; for i in (1..5) { sum += $i }");
        assert_eq!(interp.variables.get("sum"), Some(&Value::Int(15)));
    }

    #[test]
    fn test_to_int() {
        let (interp, _, _) = run_capture(r#"a = (to_int "42") ; b = (to_int 3.7) ; c = (to_int true)"#);
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(42)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(3)));
        assert_eq!(interp.variables.get("c"), Some(&Value::Int(1)));
    }

    #[test]
    fn test_to_float() {
        let (interp, _, _) = run_capture(r#"a = (to_float 42) ; b = (to_float "3.14")"#);
        assert_eq!(interp.variables.get("a"), Some(&Value::Float(42.0)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Float(3.14)));
    }

    #[test]
    fn test_to_str() {
        let (interp, _, _) = run_capture("a = (to_str 42) ; b = (to_str true)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Str("42".into())));
        assert_eq!(interp.variables.get("b"), Some(&Value::Str("true".into())));
    }

    #[test]
    fn test_default_param() {
        let (interp, _, _) = run_capture("fn greet(name salut = \"bonjour\") { return \"$salut $name\" }\na = (greet \"Alice\") ; b = (greet \"Bob\" \"salut\")");
        assert_eq!(interp.variables.get("a"), Some(&Value::Str("bonjour Alice".into())));
        assert_eq!(interp.variables.get("b"), Some(&Value::Str("salut Bob".into())));
    }

    #[test]
    fn test_default_param_int() {
        let (interp, _, _) = run_capture("fn add(a b = 10) { return ($a + $b) }\nx = (add 5) ; y = (add 5 20)");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(15)));
        assert_eq!(interp.variables.get("y"), Some(&Value::Int(25)));
    }

    #[test]
    fn test_list_head() {
        let (interp, _, _) = run_capture("a = (list:head [1, 2, 3, 4, 5] 3)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Stream(vec![Value::Int(1), Value::Int(2), Value::Int(3)])));
    }

    #[test]
    fn test_list_head_default() {
        let (interp, _, _) = run_capture("a = (list:head [1, 2, 3])");
        assert_eq!(interp.variables.get("a"), Some(&Value::Stream(vec![Value::Int(1), Value::Int(2), Value::Int(3)])));
    }

    #[test]
    fn test_list_tail() {
        let (interp, _, _) = run_capture("a = (list:tail [1, 2, 3, 4, 5] 3)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Stream(vec![Value::Int(3), Value::Int(4), Value::Int(5)])));
    }

    #[test]
    fn test_list_wc() {
        let (interp, _, _) = run_capture("a = (list:wc [1, 2, 3, 4])");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(4)));
    }

    #[test]
    fn test_list_first_last() {
        let (interp, _, _) = run_capture("a = (list:first [10, 20, 30]) ; b = (list:last [10, 20, 30])");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(10)));
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(30)));
    }

    #[test]
    fn test_list_sum() {
        let (interp, _, _) = run_capture("a = (list:sum [1, 2, 3, 4, 5])");
        assert_eq!(interp.variables.get("a"), Some(&Value::Int(15)));
    }

    #[test]
    fn test_list_flatten() {
        let (interp, _, _) = run_capture("a = (list:flatten [[1, 2], [3, 4]])");
        assert_eq!(interp.variables.get("a"), Some(&Value::Stream(vec![Value::Int(1), Value::Int(2), Value::Int(3), Value::Int(4)])));
    }

    #[test]
    fn test_list_zip() {
        let (interp, _, _) = run_capture("x = [1, 2] ; y = [3, 4] ; a = (list:zip $x $y)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Stream(vec![
            Value::Stream(vec![Value::Int(1), Value::Int(3)]),
            Value::Stream(vec![Value::Int(2), Value::Int(4)]),
        ])));
    }

    #[test]
    fn test_head_shortname() {
        let (interp, _, _) = run_capture("a = (head [1, 2, 3, 4, 5] 2)");
        assert_eq!(interp.variables.get("a"), Some(&Value::Stream(vec![Value::Int(1), Value::Int(2)])));
    }

    #[test]
    fn test_assign_implicit_expr() {
        let (interp, _, _) = run_capture("a = 3 ; b = $a + 2");
        assert_eq!(interp.variables.get("b"), Some(&Value::Int(5)));
    }

    #[test]
    fn test_assign_implicit_mul() {
        let (interp, _, _) = run_capture("x = 4 ; y = $x * 3 + 1");
        assert_eq!(interp.variables.get("y"), Some(&Value::Int(13)));
    }

    #[test]
    fn test_assign_implicit_comparison() {
        let (interp, _, _) = run_capture("x = 10 ; b = $x > 5");
        assert_eq!(interp.variables.get("b"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_if_no_parens() {
        let (interp, _, _) = run_capture("x = 10 ; if $x > 5 { r = true } else { r = false }");
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_if_no_parens_false() {
        let (interp, _, _) = run_capture("x = 2 ; if $x > 5 { r = true } else { r = false }");
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(false)));
    }

    #[test]
    fn test_while_no_parens() {
        let (interp, _, _) = run_capture("x = 5 ; s = 0 ; while $x > 0 { s = $s + $x ; x = $x - 1 }");
        assert_eq!(interp.variables.get("s"), Some(&Value::Int(15)));
    }

    #[test]
    fn test_return_implicit_expr() {
        let (interp, _, _) = run_capture("fn double(n) { return $n * 2 } ; r = (double 7)");
        assert_eq!(interp.variables.get("r"), Some(&Value::Int(14)));
    }

    #[test]
    fn test_compound_implicit_expr() {
        let (interp, _, _) = run_capture("x = 10 ; x += $x * 2");
        assert_eq!(interp.variables.get("x"), Some(&Value::Int(30)));
    }

    #[test]
    fn test_if_with_fn_call() {
        let (interp, _, _) = run_capture("a = [1, 2, 3] ; if (len $a) > 0 { r = true } else { r = false }");
        assert_eq!(interp.variables.get("r"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_redirect_arrow() {
        let path = std::env::temp_dir().join("pocshell_test_arrow.fs");
        let path_str = path.to_str().unwrap();
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        let mut cwd = String::from("/");
        let tokens = Lexer::new(r#"echo "test" -> out.txt"#).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        interp.exec(&stmts, &mut fs, &mut cwd, path_str, "test");
        let ino = fs.find("/out.txt").expect("file should exist");
        let data = fs.read_file_data(ino);
        assert_eq!(String::from_utf8_lossy(&data), "test\n");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_redirect_darrow() {
        let path = std::env::temp_dir().join("pocshell_test_darrow.fs");
        let path_str = path.to_str().unwrap();
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        let mut cwd = String::from("/");
        let tokens = Lexer::new(r#"echo "a" -> out.txt ; echo "b" ->> out.txt"#).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        interp.exec(&stmts, &mut fs, &mut cwd, path_str, "test");
        let ino = fs.find("/out.txt").expect("file should exist");
        let data = fs.read_file_data(ino);
        assert_eq!(String::from_utf8_lossy(&data), "a\nb\n");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_pipe_head() {
        let (_, out) = run_with_output("[1, 2, 3, 4, 5] | head 3");
        assert_eq!(out.trim(), "1\n2\n3");
    }

    #[test]
    fn test_pipe_tail() {
        let (_, out) = run_with_output("[1, 2, 3, 4, 5] | tail 3");
        assert_eq!(out.trim(), "3\n4\n5");
    }

    #[test]
    fn test_pipe_sum() {
        let (_, out) = run_with_output("[1, 2, 3, 4, 5] | sum");
        assert_eq!(out.trim(), "15");
    }

    #[test]
    fn test_pipe_wc() {
        let (_, out) = run_with_output("[1, 2, 3] | wc");
        assert_eq!(out.trim(), "3");
    }

    #[test]
    fn test_pipe_first_last() {
        let (_, out) = run_with_output("[10, 20, 30] | first");
        assert_eq!(out.trim(), "10");
    }

    #[test]
    fn test_pipe_chain() {
        let (_, out) = run_with_output("(1..10) | where ($it > 5) | sum");
        assert_eq!(out.trim(), "40");
    }

    #[test]
    fn test_pipe_sort_reverse() {
        let (_, out) = run_with_output("[3, 1, 2] | sort | reverse");
        assert_eq!(out.trim(), "3\n2\n1");
    }

    #[test]
    fn test_pipe_flatten() {
        let (_, out) = run_with_output("[[1, 2], [3, 4]] | flatten");
        assert_eq!(out.trim(), "1\n2\n3\n4");
    }

    #[test]
    fn test_pipe_len() {
        let (_, out) = run_with_output("[1, 2, 3, 4] | len");
        assert_eq!(out.trim(), "4");
    }

    #[test]
    fn test_pipe_where_head() {
        let (_, out) = run_with_output("(1..20) | where ($it % 2 == 0) | head 3");
        assert_eq!(out.trim(), "2\n4\n6");
    }

    fn run_with_fs(input: &str, setup: impl FnOnce(&mut Filesystem)) -> (Interpreter, String) {
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        setup(&mut fs);
        let mut cwd = String::from("/");
        let tokens = Lexer::new(input).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        let output = interp.exec_block_capture(&stmts, &mut fs, &mut cwd, "", "");
        (interp, output)
    }

    #[test]
    fn test_ls_basic() {
        let (_, out) = run_with_fs("ls", |fs| { fs.write_file("/test.txt", b"hello"); });
        assert!(out.contains("test.txt"));
    }

    #[test]
    fn test_ls_long() {
        let (_, out) = run_with_fs("ls -l", |fs| { fs.write_file("/test.txt", b"hello"); });
        assert!(out.contains("test.txt"));
        assert!(out.contains("5")); // file size
    }

    #[test]
    fn test_ls_path() {
        let (_, out) = run_with_fs("ls /sub", |fs| { fs.write_file("/sub/file.txt", b"data"); });
        assert!(out.contains("file.txt"));
    }

    #[test]
    fn test_ls_long_dir() {
        let (_, out) = run_with_fs("ls -l", |fs| { fs.write_file("/dir/a.txt", b"abc"); });
        assert!(out.contains("dir/"));
        assert!(out.contains("d")); // directory marker
    }

    #[test]
    fn test_flags_passed_to_function() {
        let (_, out) = run_with_output("fn show(a b) { echo \"$a $b\" } ; show --verbose hello");
        assert_eq!(out.trim(), "--verbose hello");
    }

    #[test]
    fn test_flags_with_equals() {
        let (_, out) = run_with_output("fn show(a) { echo $a } ; show --output=file.txt");
        assert_eq!(out.trim(), "--output=file.txt");
    }

    #[test]
    fn test_fs_entries_expr() {
        let (interp, _) = run_with_fs("items = (fs:entries \"/\")", |fs| {
            fs.write_file("/a.txt", b"hello");
            fs.write_file("/b.txt", b"world");
        });
        match interp.variables.get("items") {
            Some(Value::Stream(v)) => assert_eq!(v.len(), 2),
            other => panic!("expected stream of 2, got {:?}", other),
        }
    }

    #[test]
    fn test_ls_is_stdlib_function() {
        let interp = Interpreter::new();
        assert!(interp.functions.contains_key("fs:ls"));
    }

    #[test]
    fn test_dot_access_map() {
        let (_, out) = run_with_output(r#"m = {name: "alice", age: 30} ; echo (to_str $m.name)"#);
        assert_eq!(out.trim(), "alice");
    }

    #[test]
    fn test_dot_access_nested() {
        let (_, out) = run_with_output(r#"m = {a: {b: "deep"}} ; echo (to_str $m.a.b)"#);
        assert_eq!(out.trim(), "deep");
    }

    #[test]
    fn test_dot_and_bracket_mixed() {
        let (_, out) = run_with_output(r#"m = {items: [10, 20]} ; echo (to_str $m.items[1])"#);
        assert_eq!(out.trim(), "20");
    }

    #[test]
    fn test_dot_access_in_interp_string() {
        let (_, out) = run_with_output(r#"m = {x: 42} ; echo "val=$m.x""#);
        assert_eq!(out.trim(), "val=42");
    }

    #[test]
    fn test_dot_access_nested_interp() {
        let (_, out) = run_with_output(r#"m = {a: {b: "ok"}} ; echo "$m.a.b""#);
        assert_eq!(out.trim(), "ok");
    }

    #[test]
    fn test_pipe_expr_assign() {
        let (_, out) = run_with_output("r = ([3, 1, 2] | sort | first) ; echo (to_str $r)");
        assert_eq!(out.trim(), "1");
    }

    #[test]
    fn test_pipe_expr_head() {
        let (_, out) = run_with_output("r = ([10, 20, 30, 40] | head 2) ; echo (to_str $r)");
        assert_eq!(out.trim(), "[10, 20]");
    }

    #[test]
    fn test_pipe_expr_in_call() {
        let (_, out) = run_with_output("echo (to_str ([5, 3, 1] | sort | sum))");
        assert_eq!(out.trim(), "9");
    }

    #[test]
    fn test_pipe_expr_where() {
        let (_, out) = run_with_output("r = ((1..10) | where ($it > 7)) ; echo (to_str $r)");
        assert_eq!(out.trim(), "[8, 9, 10]");
    }

    #[test]
    fn test_source_basic() {
        let (_, out) = run_with_fs(
            r#"source "/lib.psh" ; greet "world""#,
            |fs| {
                fs.write_file("/lib.psh", b"fn greet(name) { echo \"hello $name\" }");
            },
        );
        assert_eq!(out.trim(), "hello world");
    }

    #[test]
    fn test_source_variables() {
        let (_, out) = run_with_fs(
            r#"source "/config.psh" ; echo $greeting"#,
            |fs| {
                fs.write_file("/config.psh", b"greeting = \"bonjour\"");
            },
        );
        assert_eq!(out.trim(), "bonjour");
    }

    #[test]
    fn test_source_with_var_path() {
        let (_, out) = run_with_fs(
            r#"p = "/lib.psh" ; source $p ; hello"#,
            |fs| {
                fs.write_file("/lib.psh", b"fn hello() { echo \"hi\" }");
            },
        );
        assert_eq!(out.trim(), "hi");
    }

    #[test]
    fn test_match_basic() {
        let (_, out) = run_with_output(r#"x = 2 ; match $x { 1 => { echo "un" } 2 => { echo "deux" } _ => { echo "autre" } }"#);
        assert_eq!(out.trim(), "deux");
    }

    #[test]
    fn test_match_wildcard() {
        let (_, out) = run_with_output(r#"x = 99 ; match $x { 1 => { echo "un" } _ => { echo "autre" } }"#);
        assert_eq!(out.trim(), "autre");
    }

    #[test]
    fn test_match_string() {
        let (_, out) = run_with_output(r#"s = "hello" ; match $s { "hi" => { echo "salut" } "hello" => { echo "bonjour" } _ => { echo "?" } }"#);
        assert_eq!(out.trim(), "bonjour");
    }

    #[test]
    fn test_match_no_match() {
        let (_, out) = run_with_output(r#"x = 5 ; match $x { 1 => { echo "un" } 2 => { echo "deux" } }"#);
        assert_eq!(out.trim(), "");
    }

    #[test]
    fn test_spread_echo() {
        let (_, out) = run_with_output(r#"a = ["hello", "world"] ; echo ...$a"#);
        assert_eq!(out.trim(), "hello world");
    }

    #[test]
    fn test_spread_fn_call() {
        let (_, out) = run_with_output(r#"fn add(a b) { return ($a + $b) } ; args = [3, 4] ; echo (to_str (add ...$args))"#);
        assert_eq!(out.trim(), "7");
    }

    #[test]
    fn test_spread_mixed() {
        let (_, out) = run_with_output(r#"rest = ["b", "c"] ; echo "a" ...$rest "d""#);
        assert_eq!(out.trim(), "a b c d");
    }

    #[test]
    fn test_lambda_basic() {
        let (_, out) = run_with_output(r#"double = {|x| return ($x * 2)} ; echo (to_str (double 5))"#);
        assert_eq!(out.trim(), "10");
    }

    #[test]
    fn test_lambda_in_pipeline() {
        let (_, out) = run_with_output(r#"r = ([1, 2, 3] | each {|x| return ($x + 10)}) ; echo $r"#);
        assert_eq!(out.trim(), "[11, 12, 13]");
    }

    #[test]
    fn test_lambda_two_params() {
        let (_, out) = run_with_output(r#"add = {|a, b| return ($a + $b)} ; echo (to_str (add 3 7))"#);
        assert_eq!(out.trim(), "10");
    }

    #[test]
    fn test_lambda_where() {
        let (_, out) = run_with_output(r#"r = ([1, 2, 3, 4, 5] | where {|x| return ($x > 3)}) ; echo $r"#);
        assert_eq!(out.trim(), "[4, 5]");
    }

    #[test]
    fn test_triple_quote_double() {
        let code = "s = \"\"\"\nhello\nworld\n\"\"\" ; echo $s";
        let (_, out) = run_with_output(code);
        assert_eq!(out.trim(), "hello\nworld");
    }

    #[test]
    fn test_triple_quote_single() {
        let code = "s = '''\nfoo\nbar\n''' ; echo $s";
        let (_, out) = run_with_output(code);
        assert_eq!(out.trim(), "foo\nbar");
    }

    #[test]
    fn test_triple_quote_interp() {
        let code = "name = \"Alice\" ; s = \"\"\"\nbonjour $name\n\"\"\" ; echo $s";
        let (_, out) = run_with_output(code);
        assert_eq!(out.trim(), "bonjour Alice");
    }

    #[test]
    fn test_destruct_array() {
        let (_, out) = run_with_output(r#"[a, b, c] = [10, 20, 30] ; echo (to_str $b)"#);
        assert_eq!(out.trim(), "20");
    }

    #[test]
    fn test_destruct_map() {
        let (_, out) = run_with_output(r#"{name, age} = {name: "Alice", age: 30} ; echo "$name $age""#);
        assert_eq!(out.trim(), "Alice 30");
    }

    #[test]
    fn test_destruct_array_fewer() {
        let (_, out) = run_with_output(r#"[x, y] = [1, 2, 3] ; echo (to_str ($x + $y))"#);
        assert_eq!(out.trim(), "3");
    }

    #[test]
    fn test_for_with_index() {
        let (_, out) = run_with_output(r#"for i, v in ["a", "b", "c"] { echo "$i:$v" }"#);
        assert_eq!(out.trim(), "0:a\n1:b\n2:c");
    }

    #[test]
    fn test_for_index_sum() {
        let (_, out) = run_with_output(r#"total = 0 ; for i, v in [10, 20, 30] { total += $i } ; echo (to_str $total)"#);
        assert_eq!(out.trim(), "3");
    }

    fn run_with_script(script_path: &str, script_content: &str, code: &str) -> String {
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        let mut cwd = String::from("/");
        fs.write_file(script_path, script_content.as_bytes());
        let tokens = Lexer::new(code).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        interp.exec_block_capture(&stmts, &mut fs, &mut cwd, "", "")
    }

    #[test]
    fn test_script_as_command() {
        let script = r#"fn greet(name) { echo "hello $name" }"#;
        let out = run_with_script("/bin/greet.psh", script, r#"greet "world""#);
        assert_eq!(out.trim(), "hello world");
    }

    #[test]
    fn test_script_with_args() {
        let script = r#"
for a in $args {
    echo "arg: $a"
}
"#;
        let out = run_with_script("/bin/show.psh", script, r#"show "x" "y" "z""#);
        assert_eq!(out.trim(), "arg: x\narg: y\narg: z");
    }

    #[test]
    fn test_script_in_cwd() {
        let script = r#"fn hello() { echo "bonjour" }"#;
        let out = run_with_script("/hello.psh", script, "hello");
        assert_eq!(out.trim(), "bonjour");
    }

    #[test]
    fn test_script_expr_call() {
        let script = r#"fn add(a b) { return ($a + $b) }"#;
        let out = run_with_script("/bin/add.psh", script, r#"echo (to_str (add 3 4))"#);
        assert_eq!(out.trim(), "7");
    }

    #[test]
    fn test_script_args_variable() {
        let script = r#"echo (to_str (len $args))"#;
        let out = run_with_script("/bin/count_args.psh", script, r#"count_args "a" "b" "c""#);
        assert_eq!(out.trim(), "3");
    }

    // --- map lambda ---

    #[test]
    fn test_map_lambda() {
        let (_, out) = run_with_output(r#"r = ([1, 2, 3] | map {|x| return ($x * 10)}) ; echo $r"#);
        assert_eq!(out.trim(), "[10, 20, 30]");
    }

    #[test]
    fn test_map_lambda_strings() {
        let (_, out) = run_with_output(r#"r = (["a", "b"] | map {|s| return "[$s]"}) ; echo $r"#);
        assert_eq!(out.trim(), "[[a], [b]]");
    }

    // --- if-expression ---

    #[test]
    fn test_if_expr_true() {
        let (_, out) = run_with_output(r#"x = if (true) { 42 } else { 0 } ; echo (to_str $x)"#);
        assert_eq!(out.trim(), "42");
    }

    #[test]
    fn test_if_expr_false() {
        let (_, out) = run_with_output(r#"x = if (false) { 42 } else { 0 } ; echo (to_str $x)"#);
        assert_eq!(out.trim(), "0");
    }

    #[test]
    fn test_if_expr_condition() {
        let (_, out) = run_with_output(r#"a = 5 ; x = if ($a > 3) { "oui" } else { "non" } ; echo $x"#);
        assert_eq!(out.trim(), "oui");
    }

    // --- ternary ---

    #[test]
    fn test_ternary_true() {
        let (_, out) = run_with_output(r#"x = (true ? 1 : 0) ; echo (to_str $x)"#);
        assert_eq!(out.trim(), "1");
    }

    #[test]
    fn test_ternary_false() {
        let (_, out) = run_with_output(r#"x = (false ? 1 : 0) ; echo (to_str $x)"#);
        assert_eq!(out.trim(), "0");
    }

    #[test]
    fn test_ternary_expr() {
        let (_, out) = run_with_output(r#"a = 10 ; x = (($a > 5) ? "grand" : "petit") ; echo $x"#);
        assert_eq!(out.trim(), "grand");
    }

    // --- try/catch ---

    #[test]
    fn test_try_catch_no_error() {
        let (_, out) = run_with_output(r#"try { echo "ok" } catch $e { echo "err: $e" }"#);
        assert_eq!(out.trim(), "ok");
    }

    #[test]
    fn test_try_catch_division_zero() {
        let (_, out) = run_with_output(r#"try { x = (1 / 0) ; echo "nope" } catch $e { echo "caught: $e" }"#);
        assert_eq!(out.trim(), "caught: erreur: division par zéro");
    }

    #[test]
    fn test_try_catch_bad_conversion() {
        let (_, out) = run_with_output(r#"try { x = (to_int "abc") } catch $e { echo "caught" }"#);
        assert_eq!(out.trim(), "caught");
    }

    #[test]
    fn test_try_catch_fn_not_found() {
        let (_, out) = run_with_output(r#"try { x = (inexistante 1 2) } catch $e { echo "ok: $e" }"#);
        assert!(out.trim().starts_with("ok:"));
    }

    // --- match patterns enrichis ---

    #[test]
    fn test_match_or_pattern() {
        let (_, out) = run_with_output(r#"x = 2 ; match $x { 1 | 2 | 3 => { echo "petit" } _ => { echo "autre" } }"#);
        assert_eq!(out.trim(), "petit");
    }

    #[test]
    fn test_match_or_pattern_no_match() {
        let (_, out) = run_with_output(r#"x = 5 ; match $x { 1 | 2 | 3 => { echo "petit" } _ => { echo "autre" } }"#);
        assert_eq!(out.trim(), "autre");
    }

    #[test]
    fn test_match_range_pattern() {
        let (_, out) = run_with_output(r#"x = 7 ; match $x { (1..5) => { echo "bas" } (6..10) => { echo "moyen" } _ => { echo "haut" } }"#);
        assert_eq!(out.trim(), "moyen");
    }

    #[test]
    fn test_match_guard_pattern() {
        let (_, out) = run_with_output(r#"x = 42 ; match $x { n if ($n > 100) => { echo "grand" } n if ($n > 10) => { echo "moyen" } _ => { echo "petit" } }"#);
        assert_eq!(out.trim(), "moyen");
    }

    // --- null et null coalescing ---

    #[test]
    fn test_null_literal() {
        let (_, out) = run_with_output(r#"x = null ; echo (typeof $x)"#);
        assert_eq!(out.trim(), "null");
    }

    #[test]
    fn test_null_coalesce_non_null() {
        let (_, out) = run_with_output(r#"x = 42 ; y = ($x ?? 0) ; echo $y"#);
        assert_eq!(out.trim(), "42");
    }

    #[test]
    fn test_null_coalesce_null() {
        let (_, out) = run_with_output(r#"x = null ; y = ($x ?? "default") ; echo $y"#);
        assert_eq!(out.trim(), "default");
    }

    // --- optional chaining ---

    #[test]
    fn test_optional_chain_exists() {
        let (_, out) = run_with_output(r#"m = {name: "alice", age: 30} ; echo ($m?.name)"#);
        assert_eq!(out.trim(), "alice");
    }

    #[test]
    fn test_optional_chain_null() {
        let (_, out) = run_with_output(r#"m = null ; echo ($m?.name ?? "none")"#);
        assert_eq!(out.trim(), "none");
    }

    #[test]
    fn test_optional_chain_missing_field() {
        let (_, out) = run_with_output(r#"m = {name: "alice"} ; echo ($m?.age ?? "inconnu")"#);
        assert_eq!(out.trim(), "inconnu");
    }

    // --- typeof et is ---

    #[test]
    fn test_typeof_int() {
        let (_, out) = run_with_output(r#"echo (typeof 42)"#);
        assert_eq!(out.trim(), "int");
    }

    #[test]
    fn test_typeof_str() {
        let (_, out) = run_with_output(r#"echo (typeof "hello")"#);
        assert_eq!(out.trim(), "str");
    }

    #[test]
    fn test_typeof_null() {
        let (_, out) = run_with_output(r#"echo (typeof null)"#);
        assert_eq!(out.trim(), "null");
    }

    #[test]
    fn test_is_check_int() {
        let (_, out) = run_with_output(r#"x = 42 ; echo ($x is int)"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_is_check_str() {
        let (_, out) = run_with_output(r#"x = "hello" ; echo ($x is str)"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_is_check_false() {
        let (_, out) = run_with_output(r#"x = 42 ; echo ($x is str)"#);
        assert_eq!(out.trim(), "false");
    }

    // --- string functions ---

    #[test]
    fn test_starts_with_true() {
        let (_, out) = run_with_output(r#"echo (starts_with "hello world" "hello")"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_starts_with_no() {
        let (_, out) = run_with_output(r#"echo (starts_with "hello world" "world")"#);
        assert_eq!(out.trim(), "false");
    }

    #[test]
    fn test_ends_with_true() {
        let (_, out) = run_with_output(r#"echo (ends_with "hello world" "world")"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_ends_with_no() {
        let (_, out) = run_with_output(r#"echo (ends_with "hello world" "hello")"#);
        assert_eq!(out.trim(), "false");
    }

    // --- sort_by ---

    #[test]
    fn test_sort_by_field() {
        let (_, out) = run_with_output(r#"items = [{name: "b", val: 2}, {name: "a", val: 1}, {name: "c", val: 3}] ; $items | sort_by ($it.val) | each { echo ($it.name) }"#);
        assert_eq!(out.trim(), "a\nb\nc");
    }

    #[test]
    fn test_sort_by_string() {
        let (_, out) = run_with_output(r#"items = [{name: "charlie"}, {name: "alice"}, {name: "bob"}] ; $items | sort_by ($it.name) | each { echo ($it.name) }"#);
        assert_eq!(out.trim(), "alice\nbob\ncharlie");
    }

    // --- string functions supplémentaires ---

    #[test]
    fn test_index_of_found() {
        let (_, out) = run_with_output(r#"echo (index_of "hello world" "world")"#);
        assert_eq!(out.trim(), "6");
    }

    #[test]
    fn test_index_of_not_found() {
        let (_, out) = run_with_output(r#"echo (index_of "hello" "xyz")"#);
        assert_eq!(out.trim(), "-1");
    }

    #[test]
    fn test_repeat_string() {
        let (_, out) = run_with_output(r#"echo (repeat "ab" 3)"#);
        assert_eq!(out.trim(), "ababab");
    }

    #[test]
    fn test_pad_left() {
        let (_, out) = run_with_output(r#"echo (pad_left "42" 5 "0")"#);
        assert_eq!(out.trim(), "00042");
    }

    #[test]
    fn test_pad_right() {
        let (_, out) = run_with_output(r#"echo (pad_right "hi" 5 ".")"#);
        assert_eq!(out.trim(), "hi...");
    }

    #[test]
    fn test_chars() {
        let (_, out) = run_with_output(r#"(chars "abc") | each { echo $it }"#);
        assert_eq!(out.trim(), "a\nb\nc");
    }

    #[test]
    fn test_trim_start() {
        let (_, out) = run_with_output(r#"echo (trim_start "  hello  ")"#);
        assert_eq!(out.trim(), "hello");
    }

    #[test]
    fn test_trim_end() {
        let (_, out) = run_with_output(r#"echo (trim_end "  hello  ")"#);
        assert_eq!(out.trim(), "hello");
    }

    // --- regex ---

    #[test]
    fn test_regex_match_true() {
        let (_, out) = run_with_output(r#"echo (regex_match "hello123" "\d+")"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_regex_match_false() {
        let (_, out) = run_with_output(r#"echo (regex_match "hello" "\d+")"#);
        assert_eq!(out.trim(), "false");
    }

    #[test]
    fn test_regex_find() {
        let (_, out) = run_with_output(r#"echo (regex_find "prix: 42€" "\d+")"#);
        assert_eq!(out.trim(), "42");
    }

    #[test]
    fn test_regex_find_none() {
        let (_, out) = run_with_output(r#"echo ((regex_find "hello" "\d+") ?? "rien")"#);
        assert_eq!(out.trim(), "rien");
    }

    #[test]
    fn test_regex_find_all() {
        let (_, out) = run_with_output(r#"(regex_find_all "a1 b2 c3" "\d+") | each { echo $it }"#);
        assert_eq!(out.trim(), "1\n2\n3");
    }

    #[test]
    fn test_regex_replace() {
        let (_, out) = run_with_output(r#"echo (regex_replace "hello 123 world 456" "\d+" "X")"#);
        assert_eq!(out.trim(), "hello X world X");
    }

    #[test]
    fn test_regex_split() {
        let (_, out) = run_with_output(r#"(regex_split "un,,deux,,,trois" ",+") | each { echo $it }"#);
        assert_eq!(out.trim(), "un\ndeux\ntrois");
    }

    #[test]
    fn test_regex_captures() {
        let (_, out) = run_with_output(r#"caps = (regex_captures "2024-01-15" "(\d{4})-(\d{2})-(\d{2})") ; echo ($caps[1]) ; echo ($caps[2]) ; echo ($caps[3])"#);
        assert_eq!(out.trim(), "2024\n01\n15");
    }

    // --- opérateur in ---

    #[test]
    fn test_in_array() {
        let (_, out) = run_with_output(r#"arr = [1, 2, 3] ; echo (2 in $arr)"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_in_array_false() {
        let (_, out) = run_with_output(r#"arr = [1, 2, 3] ; echo (5 in $arr)"#);
        assert_eq!(out.trim(), "false");
    }

    #[test]
    fn test_in_map() {
        let (_, out) = run_with_output(r#"m = {name: "alice", age: 30} ; echo ("name" in $m)"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_in_map_false() {
        let (_, out) = run_with_output(r#"m = {name: "alice"} ; echo ("email" in $m)"#);
        assert_eq!(out.trim(), "false");
    }

    #[test]
    fn test_in_string() {
        let (_, out) = run_with_output(r#"echo ("world" in "hello world")"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_in_string_false() {
        let (_, out) = run_with_output(r#"echo ("xyz" in "hello")"#);
        assert_eq!(out.trim(), "false");
    }

    // --- interpolation avancée ${expr} ---

    #[test]
    fn test_interp_expr_basic() {
        let (_, out) = run_with_output(r#"a = 5 ; b = 3 ; echo "result: ${$a + $b}""#);
        assert_eq!(out.trim(), "result: 8");
    }

    #[test]
    fn test_interp_expr_call() {
        let (_, out) = run_with_output(r#"name = "alice" ; echo "upper: ${upper $name}""#);
        assert_eq!(out.trim(), "upper: ALICE");
    }

    #[test]
    fn test_interp_expr_mixed() {
        let (_, out) = run_with_output(r#"x = 10 ; echo "val=$x double=${$x * 2}""#);
        assert_eq!(out.trim(), "val=10 double=20");
    }

    #[test]
    fn test_interp_expr_nested_map() {
        let (_, out) = run_with_output(r#"user = {name: "bob"} ; echo "hello ${upper $user.name}""#);
        assert_eq!(out.trim(), "hello BOB");
    }

    // --- json_parse ---

    #[test]
    fn test_json_parse_object() {
        let (_, out) = run_with_output(r#"json = '{"name":"alice","age":30}' ; obj = (json_parse $json) ; echo ($obj.name) ; echo ($obj.age)"#);
        assert_eq!(out.trim(), "alice\n30");
    }

    #[test]
    fn test_json_parse_array() {
        let (_, out) = run_with_output(r#"arr = (json_parse "[1,2,3]") ; echo (len $arr)"#);
        assert_eq!(out.trim(), "3");
    }

    #[test]
    fn test_json_parse_nested() {
        let (_, out) = run_with_output(r#"json = '{"items":[10,20]}' ; data = (json_parse $json) ; echo ($data.items[1])"#);
        assert_eq!(out.trim(), "20");
    }

    #[test]
    fn test_json_parse_null_bool() {
        let (_, out) = run_with_output(r#"val = (json_parse 'null') ; echo ($val is null)"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_json_parse_bool() {
        let (_, out) = run_with_output(r#"val = (json_parse "true") ; echo $val"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_json_parse_float() {
        let (_, out) = run_with_output(r#"val = (json_parse "3.14") ; echo $val"#);
        assert_eq!(out.trim(), "3.14");
    }

    // --- json_stringify ---

    #[test]
    fn test_json_stringify_map() {
        let (_, out) = run_with_output(r#"obj = {name: "alice", age: 30} ; echo (json_stringify $obj)"#);
        assert_eq!(out.trim(), r#"{"name":"alice","age":30}"#);
    }

    #[test]
    fn test_json_stringify_array() {
        let (_, out) = run_with_output(r#"arr = [1, "two", true, null] ; echo (json_stringify $arr)"#);
        assert_eq!(out.trim(), r#"[1,"two",true,null]"#);
    }

    #[test]
    fn test_json_roundtrip() {
        let (_, out) = run_with_output(r#"original = "{\"x\":42,\"y\":[1,2]}" ; parsed = (json_parse $original) ; echo (json_stringify $parsed)"#);
        assert_eq!(out.trim(), r#"{"x":42,"y":[1,2]}"#);
    }

    // --- random ---

    #[test]
    fn test_random_range() {
        let (_, out) = run_with_output(r#"r = (random) ; echo ($r >= 0.0) ; echo ($r < 1.0)"#);
        assert_eq!(out.trim(), "true\ntrue");
    }

    #[test]
    fn test_random_int_range() {
        let (_, out) = run_with_output(r#"r = (random_int 1 10) ; echo ($r >= 1) ; echo ($r <= 10)"#);
        assert_eq!(out.trim(), "true\ntrue");
    }

    // --- for key, val in map ---

    #[test]
    fn test_for_key_val_map() {
        let (_, out) = run_with_output(r#"m = {a: 1, b: 2} ; for k, v in $m { echo "$k=$v" }"#);
        assert_eq!(out.trim(), "a=1\nb=2");
    }

    // --- not in ---

    #[test]
    fn test_not_in_array() {
        let (_, out) = run_with_output(r#"arr = [1, 2, 3] ; echo (5 not in $arr)"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_not_in_array_false() {
        let (_, out) = run_with_output(r#"arr = [1, 2, 3] ; echo (2 not in $arr)"#);
        assert_eq!(out.trim(), "false");
    }

    #[test]
    fn test_not_in_string() {
        let (_, out) = run_with_output(r#"echo ("xyz" not in "hello")"#);
        assert_eq!(out.trim(), "true");
    }

    // --- throw ---

    #[test]
    fn test_throw_catch() {
        let (_, out) = run_with_output(r#"try { throw "boom" } catch e { echo $e }"#);
        assert_eq!(out.trim(), "boom");
    }

    #[test]
    fn test_throw_expr() {
        let (_, out) = run_with_output(r#"try { throw ("erreur: " + "test") } catch e { echo $e }"#);
        assert_eq!(out.trim(), "erreur: test");
    }

    // --- sleep ---

    #[test]
    fn test_sleep() {
        let (_, out) = run_with_output(r#"x = (sleep 1) ; echo "ok""#);
        assert_eq!(out.trim(), "ok");
    }

    // --- destructuring étendu ---

    #[test]
    fn test_destruct_rest() {
        let (_, out) = run_with_output(r#"[a, ...rest] = [1, 2, 3, 4] ; echo $a ; echo (len $rest)"#);
        assert_eq!(out.trim(), "1\n3");
    }

    #[test]
    fn test_destruct_rest_values() {
        let (_, out) = run_with_output(r#"[x, y, ...tail] = [10, 20, 30, 40, 50] ; echo $x ; echo $y ; echo (json_stringify $tail)"#);
        assert_eq!(out.trim(), "10\n20\n[30,40,50]");
    }

    #[test]
    fn test_destruct_rest_empty() {
        let (_, out) = run_with_output(r#"[a, b, ...rest] = [1, 2] ; echo $a ; echo $b ; echo (len $rest)"#);
        assert_eq!(out.trim(), "1\n2\n0");
    }

    // --- help ---

    #[test]
    fn test_help_general() {
        let (_, out) = run_with_output(r#"h = (help) ; echo (contains $h "Fonctions")"#);
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_help_specific() {
        let (_, out) = run_with_output(r#"echo (help "echo")"#);
        assert_eq!(out.trim(), "echo <val>... — Affiche les valeurs séparées par des espaces.");
    }

    // --- commandes mkdir, touch, cp, mv ---

    #[test]
    fn test_mkdir() {
        let (_, out) = run_with_fs(r#"mkdir "test" ; ls"#, |_fs| {});
        assert!(out.contains("test"));
    }

    #[test]
    fn test_touch() {
        let (_, out) = run_with_fs(r#"touch "file.txt" ; ls"#, |_fs| {});
        assert!(out.contains("file.txt"));
    }

    #[test]
    fn test_cp() {
        let (_, out) = run_with_fs(r#"cp "a.txt" "b.txt" ; cat "b.txt""#, |fs| {
            fs.write_file("/a.txt", b"hello");
        });
        assert_eq!(out.trim(), "hello");
    }

    #[test]
    fn test_mv() {
        let (_, out) = run_with_fs(r#"mv "a.txt" "b.txt" ; cat "b.txt""#, |fs| {
            fs.write_file("/a.txt", b"content");
        });
        assert_eq!(out.trim(), "content");
    }

    #[test]
    fn test_mv_removes_src() {
        let (_, out) = run_with_fs(r#"mv "a.txt" "b.txt" ; echo (fs:exists "a.txt")"#, |fs| {
            fs.write_file("/a.txt", b"data");
        });
        assert_eq!(out.trim(), "false");
    }

    // --- fs:exists et fs:read ---

    #[test]
    fn test_fs_exists_true() {
        let (_, out) = run_with_fs(r#"echo (fs:exists "test.txt")"#, |fs| {
            fs.write_file("/test.txt", b"hi");
        });
        assert_eq!(out.trim(), "true");
    }

    #[test]
    fn test_fs_exists_false() {
        let (_, out) = run_with_fs(r#"echo (fs:exists "nope.txt")"#, |_fs| {});
        assert_eq!(out.trim(), "false");
    }

    #[test]
    fn test_fs_read() {
        let (_, out) = run_with_fs(r#"echo (fs:read "data.txt")"#, |fs| {
            fs.write_file("/data.txt", b"bonjour");
        });
        assert_eq!(out.trim(), "bonjour");
    }

    // --- scripts /bin/ ---

    fn run_with_bin(input: &str, setup: impl FnOnce(&mut Filesystem)) -> (Interpreter, String) {
        let mut interp = Interpreter::new();
        let mut fs = Filesystem::create();
        fs.populate_bin();
        setup(&mut fs);
        let mut cwd = String::from("/");
        let tokens = Lexer::new(input).tokenize().unwrap();
        let stmts = Parser::new(tokens).parse_program().unwrap();
        let output = interp.exec_block_capture(&stmts, &mut fs, &mut cwd, "", "");
        (interp, output)
    }

    #[test]
    fn test_bin_grep() {
        let (_, out) = run_with_bin(r#"grep "hello" "test.txt""#, |fs| {
            fs.write_file("/test.txt", b"hello world\nfoo bar\nhello again");
        });
        assert_eq!(out.trim(), "hello world\nhello again");
    }

    #[test]
    fn test_bin_tree() {
        let (_, out) = run_with_bin(r#"tree"#, |fs| {
            fs.write_file("/hello.txt", b"hi");
            fs.write_file("/data.csv", b"a,b");
        });
        assert!(out.contains("hello.txt"));
        assert!(out.contains("data.csv"));
    }

    #[test]
    fn test_lines() {
        let (_, out) = run_with_bin(r#"for line in (lines "data.txt") { echo $line }"#, |fs| {
            fs.write_file("/data.txt", b"alpha\nbeta\ngamma");
        });
        assert_eq!(out.trim(), "alpha\nbeta\ngamma");
    }

    #[test]
    fn test_open_readline_close() {
        let (_, out) = run_with_bin(r#"
f = (open "data.txt")
a = (readline $f)
b = (readline $f)
close $f
echo $a
echo $b
"#, |fs| {
            fs.write_file("/data.txt", b"first\nsecond\nthird");
        });
        assert_eq!(out.trim(), "first\nsecond");
    }

    #[test]
    fn test_read_chunk() {
        let (_, out) = run_with_bin(r#"
f = (open "data.txt")
chunk = (read_chunk $f 5)
close $f
echo $chunk
"#, |fs| {
            fs.write_file("/data.txt", b"hello world");
        });
        assert_eq!(out.trim(), "hello");
    }

    #[test]
    fn test_open_write() {
        let (interp, _) = run_with_bin(r#"
f = (open "out.txt" "w")
writeline $f "line1"
writeline $f "line2"
close $f
result = (fs:read "out.txt")
echo $result
"#, |_fs| {});
        let val = interp.variables.get("result");
        assert!(val.is_some());
        let s = val.unwrap().to_string();
        assert!(s.contains("line1"));
        assert!(s.contains("line2"));
    }

    #[test]
    fn test_with_auto_close() {
        let (_, out) = run_with_bin(r#"
with (open "data.txt") as f {
    a = (readline $f)
    b = (readline $f)
    echo $a
    echo $b
}
"#, |fs| {
            fs.write_file("/data.txt", b"hello\nworld\n!");
        });
        assert_eq!(out.trim(), "hello\nworld");
    }

    #[test]
    fn test_with_write_auto_close() {
        let (_, out) = run_with_bin(r#"
with (open "out.txt" "w") as f {
    writeline $f "auto1"
    writeline $f "auto2"
}
content = (fs:read "out.txt")
echo $content
"#, |_fs| {});
        assert!(out.contains("auto1"));
        assert!(out.contains("auto2"));
    }

    #[test]
    fn test_readline_eof_null() {
        let (interp, out) = run_with_bin(r#"
f = (open "tiny.txt")
a = (readline $f)
b = (readline $f)
close $f
echo $a
"#, |fs| {
            fs.write_file("/tiny.txt", b"only");
        });
        assert!(out.contains("only"));
        assert_eq!(interp.variables.get("b"), Some(&Value::Null));
    }
}
