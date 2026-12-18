use super::ast::*;
use super::token::Token;

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    no_brace_primary: bool,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Parser { tokens, pos: 0, no_brace_primary: false }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn at(&self, offset: usize) -> &Token {
        self.tokens.get(self.pos + offset).unwrap_or(&Token::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens.get(self.pos).cloned().unwrap_or(Token::Eof);
        self.pos += 1;
        tok
    }

    fn expect(&mut self, expected: &Token) -> Result<(), String> {
        let tok = self.advance();
        if tok == *expected {
            Ok(())
        } else {
            Err(format!("attendu {:?}, obtenu {:?}", expected, tok))
        }
    }

    fn skip_terminators(&mut self) {
        while matches!(self.peek(), Token::Newline | Token::Semi) {
            self.advance();
        }
    }

    // --- program ---

    pub fn parse_program(&mut self) -> Result<Vec<Stmt>, String> {
        let mut stmts = Vec::new();
        self.skip_terminators();
        while *self.peek() != Token::Eof {
            stmts.push(self.parse_stmt()?);
            self.skip_terminators();
        }
        Ok(stmts)
    }

    // --- statements ---

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        match self.peek() {
            Token::If => self.parse_if(),
            Token::For => self.parse_for(),
            Token::While => self.parse_while(),
            Token::Fn => self.parse_fn_def(),
            Token::Native => self.parse_native_def(),
            Token::Return => self.parse_return(),
            Token::Throw => {
                self.advance();
                let expr = self.parse_value()?;
                Ok(Stmt::Throw(expr))
            }
            Token::With => self.parse_with(),
            Token::Break => { self.advance(); Ok(Stmt::Break) }
            Token::Continue => { self.advance(); Ok(Stmt::Continue) }
            Token::Source => {
                self.advance();
                let path = self.parse_value()?;
                Ok(Stmt::Source(path))
            }
            Token::Match => self.parse_match(),
            Token::Try => self.parse_try_catch(),
            Token::LBracket if self.is_destruct_array() => self.parse_destruct_array(),
            Token::LBrace if self.is_destruct_map() => self.parse_destruct_map(),
            _ => {
                if self.is_compound_assign() {
                    self.parse_compound_assign()
                } else if self.is_assign() {
                    self.parse_assign()
                } else {
                    self.parse_pipeline_stmt()
                }
            }
        }
    }

    fn is_assign(&self) -> bool {
        matches!(self.peek(), Token::Word(_)) && matches!(self.at(1), Token::Assign)
    }

    fn is_compound_assign(&self) -> bool {
        if !matches!(self.peek(), Token::Word(_)) {
            return false;
        }
        if let Token::Word(op) = self.at(1) {
            matches!(op.as_str(), "+" | "-" | "*" | "/" | "%") && matches!(self.at(2), Token::Assign)
        } else {
            false
        }
    }

    fn parse_compound_assign(&mut self) -> Result<Stmt, String> {
        let name = match self.advance() {
            Token::Word(n) => n,
            t => return Err(format!("nom de variable attendu, obtenu {:?}", t)),
        };
        let op_str = match self.advance() {
            Token::Word(op) => op,
            t => return Err(format!("opérateur attendu, obtenu {:?}", t)),
        };
        self.expect(&Token::Assign)?;
        let value = self.parse_expr()?;
        let bin_op = match op_str.as_str() {
            "+" => BinOp::Add,
            "-" => BinOp::Sub,
            "*" => BinOp::Mul,
            "/" => BinOp::Div,
            "%" => BinOp::Mod,
            _ => return Err(format!("opérateur composé inconnu: {}", op_str)),
        };
        Ok(Stmt::Assign {
            name: name.clone(),
            value: Expr::BinOp {
                left: Box::new(Expr::Var(name)),
                op: bin_op,
                right: Box::new(value),
            },
        })
    }

    fn parse_assign(&mut self) -> Result<Stmt, String> {
        let name = match self.advance() {
            Token::Word(n) => n,
            t => return Err(format!("nom de variable attendu, obtenu {:?}", t)),
        };
        self.expect(&Token::Assign)?;
        let value = self.parse_expr()?;
        Ok(Stmt::Assign { name, value })
    }

    fn is_destruct_array(&self) -> bool {
        let mut i = 1;
        loop {
            match &self.tokens.get(self.pos + i) {
                Some(Token::Word(_)) | Some(Token::Ident(_)) | Some(Token::Comma) | Some(Token::DotDotDot) => i += 1,
                Some(Token::RBracket) => return matches!(self.tokens.get(self.pos + i + 1), Some(Token::Assign)),
                _ => return false,
            }
        }
    }

    fn is_destruct_map(&self) -> bool {
        let mut i = 1;
        loop {
            match &self.tokens.get(self.pos + i) {
                Some(Token::Word(_)) | Some(Token::Ident(_)) | Some(Token::Comma) => i += 1,
                Some(Token::RBrace) => return matches!(self.tokens.get(self.pos + i + 1), Some(Token::Assign)),
                _ => return false,
            }
        }
    }

    fn parse_destruct_array(&mut self) -> Result<Stmt, String> {
        self.advance(); // [
        let mut names = Vec::new();
        let mut rest = None;
        while *self.peek() != Token::RBracket {
            if *self.peek() == Token::DotDotDot {
                self.advance();
                match self.advance() {
                    Token::Word(n) | Token::Ident(n) => rest = Some(n),
                    t => return Err(format!("nom de variable attendu après '...', obtenu {:?}", t)),
                }
                break;
            }
            match self.advance() {
                Token::Word(n) | Token::Ident(n) => names.push(n),
                Token::Comma => continue,
                t => return Err(format!("nom de variable attendu dans destructuring, obtenu {:?}", t)),
            }
        }
        // skip trailing comma if any
        while *self.peek() == Token::Comma { self.advance(); }
        self.expect(&Token::RBracket)?;
        self.expect(&Token::Assign)?;
        let value = self.parse_expr()?;
        Ok(Stmt::DestructArray { names, rest, value })
    }

    fn parse_destruct_map(&mut self) -> Result<Stmt, String> {
        self.advance(); // {
        let mut keys = Vec::new();
        while *self.peek() != Token::RBrace {
            match self.advance() {
                Token::Word(n) | Token::Ident(n) => keys.push(n),
                Token::Comma => continue,
                t => return Err(format!("nom de clé attendu dans destructuring, obtenu {:?}", t)),
            }
        }
        self.expect(&Token::RBrace)?;
        self.expect(&Token::Assign)?;
        let value = self.parse_expr()?;
        Ok(Stmt::DestructMap { keys, value })
    }

    fn parse_value(&mut self) -> Result<Expr, String> {
        match self.peek().clone() {
            Token::LParen => {
                self.advance();
                let expr = self.parse_expr()?;
                if *self.peek() == Token::Pipe {
                    let first = PipeStep::Expr(expr);
                    let mut steps = vec![first];
                    while *self.peek() == Token::Pipe {
                        self.advance();
                        steps.push(self.parse_pipe_step(false)?);
                    }
                    self.expect(&Token::RParen)?;
                    Ok(Expr::PipeExpr(Pipeline { steps, redirect: None }))
                } else {
                    self.expect(&Token::RParen)?;
                    Ok(expr)
                }
            }
            Token::Int(n) => {
                self.advance();
                Ok(Expr::Int(n))
            }
            Token::Float(f) => {
                self.advance();
                Ok(Expr::Float(f))
            }
            Token::Str(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            Token::InterpStr(s) => {
                self.advance();
                Ok(Expr::InterpStr(s))
            }
            Token::True => {
                self.advance();
                Ok(Expr::Bool(true))
            }
            Token::False => {
                self.advance();
                Ok(Expr::Bool(false))
            }
            Token::Null => {
                self.advance();
                Ok(Expr::Null)
            }
            Token::Var(name) => {
                self.advance();
                Ok(Expr::Var(name))
            }
            Token::LBracket => {
                self.advance();
                let mut elements = Vec::new();
                if *self.peek() != Token::RBracket {
                    elements.push(self.parse_expr()?);
                    while *self.peek() == Token::Comma {
                        self.advance();
                        if *self.peek() == Token::RBracket {
                            break;
                        }
                        elements.push(self.parse_expr()?);
                    }
                }
                self.expect(&Token::RBracket)?;
                Ok(Expr::Array(elements))
            }
            Token::LBrace => {
                self.advance();
                if *self.peek() == Token::Pipe {
                    return self.parse_short_lambda();
                }
                let mut entries = Vec::new();
                if *self.peek() != Token::RBrace {
                    let key = self.parse_map_key()?;
                    self.expect(&Token::Colon)?;
                    let value = self.parse_expr()?;
                    entries.push((key, value));
                    while *self.peek() == Token::Comma {
                        self.advance();
                        if *self.peek() == Token::RBrace {
                            break;
                        }
                        let key = self.parse_map_key()?;
                        self.expect(&Token::Colon)?;
                        let value = self.parse_expr()?;
                        entries.push((key, value));
                    }
                }
                self.expect(&Token::RBrace)?;
                Ok(Expr::MapLiteral(entries))
            }
            Token::If => {
                self.advance();
                self.expect(&Token::LParen)?;
                let cond = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                self.expect(&Token::LBrace)?;
                let then_expr = self.parse_expr()?;
                self.expect(&Token::RBrace)?;
                self.expect(&Token::Else)?;
                self.expect(&Token::LBrace)?;
                let else_expr = self.parse_expr()?;
                self.expect(&Token::RBrace)?;
                Ok(Expr::IfExpr {
                    cond: Box::new(cond),
                    then_expr: Box::new(then_expr),
                    else_expr: Box::new(else_expr),
                })
            }
            Token::Fn => {
                self.advance(); // consume 'fn'
                let params = self.parse_params()?;
                let body = self.parse_block()?;
                Ok(Expr::Closure { params, body })
            }
            Token::Word(w) => {
                self.advance();
                Ok(Expr::Str(w))
            }
            t => Err(format!("valeur attendue, obtenu {:?}", t)),
        }
    }

    // --- control flow ---

    fn parse_condition(&mut self) -> Result<Expr, String> {
        let prev = self.no_brace_primary;
        self.no_brace_primary = true;
        let expr = self.parse_or()?;
        self.no_brace_primary = prev;
        Ok(expr)
    }

    fn parse_if(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'if'
        let cond = self.parse_condition()?;
        let then_block = self.parse_block()?;

        let else_block = if *self.peek() == Token::Else {
            self.advance();
            if *self.peek() == Token::If {
                Some(vec![self.parse_if()?])
            } else {
                Some(self.parse_block()?)
            }
        } else {
            None
        };

        Ok(Stmt::If {
            cond,
            then_block,
            else_block,
        })
    }

    fn parse_short_lambda(&mut self) -> Result<Expr, String> {
        self.advance(); // consume opening |
        let mut params = Vec::new();
        while *self.peek() != Token::Pipe {
            match self.advance() {
                Token::Ident(name) | Token::Word(name) => params.push((name, None)),
                Token::Comma => continue,
                t => return Err(format!("paramètre attendu dans lambda, obtenu {:?}", t)),
            }
        }
        self.advance(); // consume closing |
        let mut stmts = Vec::new();
        self.skip_terminators();
        while *self.peek() != Token::RBrace {
            stmts.push(self.parse_stmt()?);
            self.skip_terminators();
        }
        self.expect(&Token::RBrace)?;
        Ok(Expr::Closure { params, body: stmts })
    }

    fn parse_match(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'match'
        let expr = self.parse_value()?;
        self.expect(&Token::LBrace)?;
        let mut arms = Vec::new();
        self.skip_terminators();
        while *self.peek() != Token::RBrace {
            let pattern = self.parse_match_pattern()?;
            self.expect(&Token::FatArrow)?;
            let body = self.parse_block()?;
            arms.push(MatchArm { pattern, body });
            self.skip_terminators();
        }
        self.expect(&Token::RBrace)?;
        Ok(Stmt::Match { expr, arms })
    }

    fn parse_match_pattern(&mut self) -> Result<MatchPattern, String> {
        let first = self.parse_single_match_pattern()?;
        if *self.peek() == Token::Pipe {
            let mut patterns = vec![first];
            while *self.peek() == Token::Pipe {
                self.advance();
                patterns.push(self.parse_single_match_pattern()?);
            }
            Ok(MatchPattern::Or(patterns))
        } else {
            Ok(first)
        }
    }

    fn parse_single_match_pattern(&mut self) -> Result<MatchPattern, String> {
        if *self.peek() == Token::Underscore {
            self.advance();
            return Ok(MatchPattern::Wildcard);
        }
        // guard pattern: name if (cond) — name must be a simple ident/word
        if let Token::Ident(ref name) | Token::Word(ref name) = self.peek().clone() {
            if !matches!(name.as_str(), "true" | "false") {
                let saved = self.pos;
                let name = name.clone();
                self.advance();
                if *self.peek() == Token::If {
                    self.advance();
                    let cond = self.parse_value()?;
                    return Ok(MatchPattern::Guard { name, cond });
                }
                self.pos = saved;
            }
        }
        let val = self.parse_or()?;
        // range pattern: expr..expr
        if *self.peek() == Token::DotDot {
            self.advance();
            let to = self.parse_or()?;
            Ok(MatchPattern::Range(val, to))
        } else {
            Ok(MatchPattern::Value(val))
        }
    }

    fn parse_try_catch(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'try'
        let try_block = self.parse_block()?;
        self.expect(&Token::Catch)?;
        let catch_var = match self.advance() {
            Token::Var(v) | Token::Ident(v) | Token::Word(v) => v,
            t => return Err(format!("variable attendue après 'catch', obtenu {:?}", t)),
        };
        let catch_block = self.parse_block()?;
        Ok(Stmt::TryCatch {
            try_block,
            catch_var,
            catch_block,
        })
    }

    fn parse_for(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'for'
        let var = match self.advance() {
            Token::Word(w) | Token::Ident(w) => w,
            t => return Err(format!("nom de variable attendu après 'for', obtenu {:?}", t)),
        };
        let index_var = if *self.peek() == Token::Comma {
            self.advance();
            let val_var = match self.advance() {
                Token::Word(w) | Token::Ident(w) => w,
                t => return Err(format!("nom de variable attendu après ',', obtenu {:?}", t)),
            };
            Some((var.clone(), val_var))
        } else {
            None
        };
        self.expect(&Token::In)?;
        let iter = self.parse_value()?;
        let body = self.parse_block()?;
        if let Some((idx, val)) = index_var {
            Ok(Stmt::For { var: val, index_var: Some(idx), iter, body })
        } else {
            Ok(Stmt::For { var, index_var: None, iter, body })
        }
    }

    fn parse_while(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'while'
        let cond = self.parse_condition()?;
        let body = self.parse_block()?;
        Ok(Stmt::While { cond, body })
    }

    fn parse_with(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'with'
        let expr = self.parse_expr_public()?;
        if *self.peek() != Token::As {
            return Err("'as' attendu après l'expression dans 'with'".to_string());
        }
        self.advance(); // consume 'as'
        let var = match self.advance() {
            Token::Ident(v) | Token::Word(v) | Token::Var(v) => v,
            t => return Err(format!("nom de variable attendu après 'as', obtenu {:?}", t)),
        };
        let body = self.parse_block()?;
        Ok(Stmt::With { var, expr, body })
    }

    fn parse_params(&mut self) -> Result<Vec<(String, Option<Expr>)>, String> {
        self.expect(&Token::LParen)?;
        let mut params = Vec::new();
        let mut had_default = false;
        while *self.peek() != Token::RParen {
            let name = match self.advance() {
                Token::Ident(p) | Token::Word(p) => p,
                Token::Eof => return Err("')' attendu dans la liste des paramètres".to_string()),
                t => return Err(format!("nom de paramètre attendu, obtenu {:?}", t)),
            };
            let default = if *self.peek() == Token::Assign {
                self.advance();
                had_default = true;
                Some(self.parse_value()?)
            } else {
                if had_default {
                    return Err(format!("le paramètre '{}' doit avoir une valeur par défaut (après un paramètre optionnel)", name));
                }
                None
            };
            params.push((name, default));
        }
        self.expect(&Token::RParen)?;
        Ok(params)
    }

    fn parse_fn_def(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'fn'
        let name = match self.advance() {
            Token::Word(w) | Token::Ident(w) => w,
            t => return Err(format!("nom de fonction attendu après 'fn', obtenu {:?}", t)),
        };
        let params = self.parse_params()?;
        let body = self.parse_block()?;
        Ok(Stmt::FnDef { name, params, body })
    }

    fn parse_native_def(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'native'
        let name = match self.advance() {
            Token::Word(w) | Token::Ident(w) => w,
            t => return Err(format!("nom de fonction attendu après 'native', obtenu {:?}", t)),
        };
        let params = self.parse_params()?;
        Ok(Stmt::NativeDef { name, params })
    }

    fn parse_return(&mut self) -> Result<Stmt, String> {
        self.advance(); // consume 'return'
        match self.peek() {
            Token::Newline | Token::Semi | Token::RBrace | Token::Eof => {
                Ok(Stmt::Return(None))
            }
            _ => {
                let value = self.parse_expr()?;
                Ok(Stmt::Return(Some(value)))
            }
        }
    }

    fn parse_block(&mut self) -> Result<Block, String> {
        self.expect(&Token::LBrace)?;
        self.skip_terminators();
        let mut stmts = Vec::new();
        while *self.peek() != Token::RBrace {
            if *self.peek() == Token::Eof {
                return Err("'}' attendu, fin de fichier atteinte".to_string());
            }
            stmts.push(self.parse_stmt()?);
            self.skip_terminators();
        }
        self.expect(&Token::RBrace)?;
        Ok(stmts)
    }

    // --- pipeline ---

    fn parse_pipeline_stmt(&mut self) -> Result<Stmt, String> {
        Ok(Stmt::Pipeline(self.parse_pipeline()?))
    }

    fn parse_pipeline(&mut self) -> Result<Pipeline, String> {
        let first = self.parse_pipe_step(true)?;
        let mut steps = vec![first];

        while *self.peek() == Token::Pipe {
            self.advance();
            steps.push(self.parse_pipe_step(false)?);
        }

        let redirect = match self.peek() {
            Token::Arrow | Token::DArrow => {
                let append = *self.peek() == Token::DArrow;
                self.advance();
                let target = match self.advance() {
                    Token::Word(w) | Token::Str(w) => w,
                    Token::InterpStr(s) => s,
                    Token::Var(v) => format!("${}", v),
                    t => {
                        return Err(format!(
                            "nom de fichier attendu après redirection, obtenu {:?}",
                            t
                        ))
                    }
                };
                Some(Redirect { append, target })
            }
            _ => None,
        };

        Ok(Pipeline { steps, redirect })
    }

    fn parse_pipe_step(&mut self, is_first: bool) -> Result<PipeStep, String> {
        match self.peek() {
            Token::Each => {
                self.advance();
                if *self.peek() == Token::LBrace {
                    let saved = self.pos;
                    self.advance();
                    if *self.peek() == Token::Pipe {
                        let lambda = self.parse_short_lambda()?;
                        return Ok(PipeStep::EachLambda(lambda));
                    }
                    self.pos = saved;
                }
                let body = self.parse_block()?;
                Ok(PipeStep::Each(body))
            }
            Token::Where => {
                self.advance();
                if *self.peek() == Token::LBrace {
                    let saved = self.pos;
                    self.advance();
                    if *self.peek() == Token::Pipe {
                        let lambda = self.parse_short_lambda()?;
                        return Ok(PipeStep::WhereLambda(lambda));
                    }
                    self.pos = saved;
                }
                self.expect(&Token::LParen)?;
                let cond = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                Ok(PipeStep::Where(cond))
            }
            Token::Map => {
                self.advance();
                if *self.peek() == Token::LBrace {
                    let saved = self.pos;
                    self.advance();
                    if *self.peek() == Token::Pipe {
                        let lambda = self.parse_short_lambda()?;
                        return Ok(PipeStep::MapLambda(lambda));
                    }
                    self.pos = saved;
                }
                self.expect(&Token::LParen)?;
                let expr = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                Ok(PipeStep::Map(expr))
            }
            Token::SortBy => {
                self.advance();
                self.expect(&Token::LParen)?;
                let expr = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                Ok(PipeStep::SortBy(expr))
            }
            Token::Count => {
                self.advance();
                Ok(PipeStep::Count)
            }
            Token::LParen if is_first => {
                self.advance();
                let expr = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                Ok(PipeStep::Expr(expr))
            }
            Token::LBracket if is_first => {
                let expr = self.parse_expr()?;
                Ok(PipeStep::Expr(expr))
            }
            Token::Var(_) if is_first => {
                let expr = self.parse_expr()?;
                Ok(PipeStep::Expr(expr))
            }
            _ => Ok(PipeStep::Command(self.parse_command()?)),
        }
    }

    fn parse_command(&mut self) -> Result<Command, String> {
        let name = match self.peek().clone() {
            Token::Word(w) | Token::Ident(w) => {
                self.advance();
                w
            }
            t => return Err(format!("nom de commande attendu, obtenu {:?}", t)),
        };

        let mut args = Vec::new();
        loop {
            match self.peek().clone() {
                Token::Word(w) | Token::Ident(w) => {
                    self.advance();
                    args.push(Arg::Word(w));
                }
                Token::Var(v) => {
                    self.advance();
                    args.push(Arg::Var(v));
                }
                Token::Str(s) => {
                    self.advance();
                    args.push(Arg::Str(s));
                }
                Token::InterpStr(s) => {
                    self.advance();
                    args.push(Arg::InterpStr(s));
                }
                Token::Int(n) => {
                    self.advance();
                    args.push(Arg::Word(n.to_string()));
                }
                Token::Float(f) => {
                    self.advance();
                    args.push(Arg::Word(f.to_string()));
                }
                Token::True => {
                    self.advance();
                    args.push(Arg::Word("true".into()));
                }
                Token::False => {
                    self.advance();
                    args.push(Arg::Word("false".into()));
                }
                Token::Assign => {
                    self.advance();
                    args.push(Arg::Word("=".into()));
                }
                Token::Eq => {
                    self.advance();
                    args.push(Arg::Word("==".into()));
                }
                Token::Ne => {
                    self.advance();
                    args.push(Arg::Word("!=".into()));
                }
                Token::Lt => {
                    self.advance();
                    args.push(Arg::Word("<".into()));
                }
                Token::Le => {
                    self.advance();
                    args.push(Arg::Word("<=".into()));
                }
                Token::Ge => {
                    self.advance();
                    args.push(Arg::Word(">=".into()));
                }
                Token::Else => { self.advance(); args.push(Arg::Word("else".into())); }
                Token::In => { self.advance(); args.push(Arg::Word("in".into())); }
                Token::And => { self.advance(); args.push(Arg::Word("and".into())); }
                Token::Or => { self.advance(); args.push(Arg::Word("or".into())); }
                Token::Not => { self.advance(); args.push(Arg::Word("not".into())); }
                Token::Each => { self.advance(); args.push(Arg::Word("each".into())); }
                Token::Where => { self.advance(); args.push(Arg::Word("where".into())); }
                Token::Map => { self.advance(); args.push(Arg::Word("map".into())); }
                Token::Count => { self.advance(); args.push(Arg::Word("count".into())); }
                Token::Fn => { self.advance(); args.push(Arg::Word("fn".into())); }
                Token::Native => { self.advance(); args.push(Arg::Word("native".into())); }
                Token::Return => { self.advance(); args.push(Arg::Word("return".into())); }
                Token::Break => { self.advance(); args.push(Arg::Word("break".into())); }
                Token::Continue => { self.advance(); args.push(Arg::Word("continue".into())); }
                Token::LParen => {
                    self.advance();
                    let expr = self.parse_expr()?;
                    self.expect(&Token::RParen)?;
                    args.push(Arg::Expr(expr));
                }
                Token::DotDotDot => {
                    self.advance();
                    match self.advance() {
                        Token::Var(v) => args.push(Arg::Spread(v)),
                        t => return Err(format!("variable attendue après '...', obtenu {:?}", t)),
                    }
                }
                _ => break,
            }
        }

        Ok(Command { name, args })
    }

    // --- expressions (recursive descent with precedence) ---

    pub fn parse_expr_public(&mut self) -> Result<Expr, String> {
        self.parse_expr()
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        let left = self.parse_or()?;
        if *self.peek() == Token::DotDot {
            self.advance();
            let right = self.parse_or()?;
            Ok(Expr::Range {
                from: Box::new(left),
                to: Box::new(right),
            })
        } else if *self.peek() == Token::Question {
            self.advance();
            let then_expr = self.parse_expr()?;
            self.expect(&Token::Colon)?;
            let else_expr = self.parse_expr()?;
            Ok(Expr::Ternary {
                cond: Box::new(left),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
            })
        } else if *self.peek() == Token::QuestionQuestion {
            self.advance();
            let right = self.parse_expr()?;
            Ok(Expr::NullCoalesce {
                left: Box::new(left),
                right: Box::new(right),
            })
        } else {
            Ok(left)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_and_expr()?;
        while *self.peek() == Token::Or {
            self.advance();
            let right = self.parse_and_expr()?;
            left = Expr::BinOp {
                left: Box::new(left),
                op: BinOp::Or,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and_expr(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_comparison()?;
        while *self.peek() == Token::And {
            self.advance();
            let right = self.parse_comparison()?;
            left = Expr::BinOp {
                left: Box::new(left),
                op: BinOp::And,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, String> {
        let left = self.parse_additive()?;
        if *self.peek() == Token::Is {
            self.advance();
            let type_name = match self.advance() {
                Token::Str(s) => s,
                Token::Ident(s) | Token::Word(s) => s,
                Token::Null => "null".to_string(),
                t => return Err(format!("nom de type attendu après 'is', obtenu {:?}", t)),
            };
            return Ok(Expr::IsCheck {
                expr: Box::new(left),
                type_name,
            });
        }
        if *self.peek() == Token::In {
            self.advance();
            let collection = self.parse_additive()?;
            return Ok(Expr::InCheck {
                elem: Box::new(left),
                collection: Box::new(collection),
            });
        }
        if *self.peek() == Token::Not {
            if self.tokens.get(self.pos + 1) == Some(&Token::In) {
                self.advance(); // not
                self.advance(); // in
                let collection = self.parse_additive()?;
                return Ok(Expr::UnaryOp {
                    op: UnaryOp::Not,
                    operand: Box::new(Expr::InCheck {
                        elem: Box::new(left),
                        collection: Box::new(collection),
                    }),
                });
            }
        }
        let op = match self.peek() {
            Token::Eq => Some(BinOp::Eq),
            Token::Ne => Some(BinOp::Ne),
            Token::Gt => Some(BinOp::Gt),
            Token::Lt => Some(BinOp::Lt),
            Token::Ge => Some(BinOp::Ge),
            Token::Le => Some(BinOp::Le),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            let right = self.parse_additive()?;
            Ok(Expr::BinOp {
                left: Box::new(left),
                op,
                right: Box::new(right),
            })
        } else {
            Ok(left)
        }
    }

    fn parse_additive(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinOp::Add,
                Token::Minus => BinOp::Sub,
                Token::Word(w) if w == "+" => BinOp::Add,
                Token::Word(w) if w == "-" => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            left = Expr::BinOp {
                left: Box::new(left),
                op,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinOp::Mul,
                Token::Slash => BinOp::Div,
                Token::Percent => BinOp::Mod,
                Token::Word(w) if w == "*" => BinOp::Mul,
                Token::Word(w) if w == "/" => BinOp::Div,
                Token::Word(w) if w == "%" => BinOp::Mod,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::BinOp {
                left: Box::new(left),
                op,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn is_minus(&self) -> bool {
        matches!(self.peek(), Token::Minus) || matches!(self.peek(), Token::Word(w) if w == "-")
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        if self.is_minus() {
            self.advance();
            let operand = self.parse_unary()?;
            return Ok(Expr::UnaryOp {
                op: UnaryOp::Neg,
                operand: Box::new(operand),
            });
        }
        match self.peek() {
            Token::Not => {
                self.advance();
                let operand = self.parse_unary()?;
                Ok(Expr::UnaryOp {
                    op: UnaryOp::Not,
                    operand: Box::new(operand),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Token::LBracket => {
                    self.advance();
                    let index = self.parse_expr()?;
                    self.expect(&Token::RBracket)?;
                    expr = Expr::Index {
                        expr: Box::new(expr),
                        index: Box::new(index),
                    };
                }
                Token::Dot => {
                    self.advance();
                    match self.advance() {
                        Token::Ident(name) | Token::Word(name) => {
                            expr = Expr::Index {
                                expr: Box::new(expr),
                                index: Box::new(Expr::Str(name)),
                            };
                        }
                        other => return Err(format!("nom de champ attendu après '.', obtenu {:?}", other)),
                    }
                }
                Token::QuestionDot => {
                    self.advance();
                    match self.advance() {
                        Token::Ident(name) | Token::Word(name) => {
                            expr = Expr::OptionalChain {
                                expr: Box::new(expr),
                                field: name,
                            };
                        }
                        other => return Err(format!("nom de champ attendu après '?.', obtenu {:?}", other)),
                    }
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_map_key(&mut self) -> Result<String, String> {
        match self.advance() {
            Token::Ident(s) | Token::Word(s) | Token::Str(s) => Ok(s),
            t => Err(format!("clé de map attendue, obtenu {:?}", t)),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.peek().clone() {
            Token::Word(ref w) if !matches!(w.as_str(), "+" | "-" | "*" | "/" | "%") => {
                let w = w.clone();
                self.advance();
                Ok(Expr::Str(w))
            }
            Token::Int(n) => {
                self.advance();
                Ok(Expr::Int(n))
            }
            Token::Float(f) => {
                self.advance();
                Ok(Expr::Float(f))
            }
            Token::Str(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            Token::InterpStr(s) => {
                self.advance();
                Ok(Expr::InterpStr(s))
            }
            Token::True => {
                self.advance();
                Ok(Expr::Bool(true))
            }
            Token::False => {
                self.advance();
                Ok(Expr::Bool(false))
            }
            Token::Null => {
                self.advance();
                Ok(Expr::Null)
            }
            Token::Var(name) => {
                self.advance();
                Ok(Expr::Var(name))
            }
            Token::LParen => {
                self.advance();
                let expr = self.parse_expr()?;
                if *self.peek() == Token::Pipe {
                    let first = PipeStep::Expr(expr);
                    let mut steps = vec![first];
                    while *self.peek() == Token::Pipe {
                        self.advance();
                        steps.push(self.parse_pipe_step(false)?);
                    }
                    self.expect(&Token::RParen)?;
                    Ok(Expr::PipeExpr(Pipeline { steps, redirect: None }))
                } else {
                    self.expect(&Token::RParen)?;
                    Ok(expr)
                }
            }
            Token::LBracket => {
                self.advance();
                let mut elements = Vec::new();
                if *self.peek() != Token::RBracket {
                    elements.push(self.parse_expr()?);
                    while *self.peek() == Token::Comma {
                        self.advance();
                        if *self.peek() == Token::RBracket {
                            break;
                        }
                        elements.push(self.parse_expr()?);
                    }
                }
                self.expect(&Token::RBracket)?;
                Ok(Expr::Array(elements))
            }
            Token::LBrace if self.no_brace_primary => {
                Err(format!("expression attendue, obtenu {:?}", self.peek()))
            }
            Token::LBrace => {
                self.advance();
                if *self.peek() == Token::Pipe {
                    return self.parse_short_lambda();
                }
                let mut entries = Vec::new();
                if *self.peek() != Token::RBrace {
                    let key = self.parse_map_key()?;
                    self.expect(&Token::Colon)?;
                    let value = self.parse_expr()?;
                    entries.push((key, value));
                    while *self.peek() == Token::Comma {
                        self.advance();
                        if *self.peek() == Token::RBrace {
                            break;
                        }
                        let key = self.parse_map_key()?;
                        self.expect(&Token::Colon)?;
                        let value = self.parse_expr()?;
                        entries.push((key, value));
                    }
                }
                self.expect(&Token::RBrace)?;
                Ok(Expr::MapLiteral(entries))
            }
            Token::If => {
                self.advance();
                self.expect(&Token::LParen)?;
                let cond = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                self.expect(&Token::LBrace)?;
                let then_expr = self.parse_expr()?;
                self.expect(&Token::RBrace)?;
                self.expect(&Token::Else)?;
                self.expect(&Token::LBrace)?;
                let else_expr = self.parse_expr()?;
                self.expect(&Token::RBrace)?;
                Ok(Expr::IfExpr {
                    cond: Box::new(cond),
                    then_expr: Box::new(then_expr),
                    else_expr: Box::new(else_expr),
                })
            }
            Token::Fn => {
                self.advance(); // consume 'fn'
                let params = self.parse_params()?;
                let body = self.parse_block()?;
                Ok(Expr::Closure { params, body })
            }
            Token::Ident(name) => {
                self.advance();
                let mut args = Vec::new();
                loop {
                    match self.peek() {
                        Token::Int(_) | Token::Float(_) | Token::Str(_)
                        | Token::InterpStr(_) | Token::Var(_) | Token::True
                        | Token::False | Token::Null | Token::LParen | Token::Ident(_)
                        | Token::Minus | Token::Not | Token::LBracket
                        | Token::LBrace | Token::Fn => {
                            args.push(self.parse_unary()?);
                        }
                        Token::DotDotDot => {
                            self.advance();
                            let expr = self.parse_unary()?;
                            args.push(Expr::Spread(Box::new(expr)));
                        }
                        _ => break,
                    }
                }
                Ok(Expr::Call { name, args })
            }
            t => Err(format!("expression attendue, obtenu {:?}", t)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::lexer::Lexer;

    fn parse(input: &str) -> Vec<Stmt> {
        let tokens = Lexer::new(input).tokenize().unwrap();
        Parser::new(tokens).parse_program().unwrap()
    }

    #[test]
    fn parse_echo() {
        let stmts = parse("echo hello world");
        assert_eq!(stmts.len(), 1);
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                assert_eq!(p.steps.len(), 1);
                match &p.steps[0] {
                    PipeStep::Command(c) => {
                        assert_eq!(c.name, "echo");
                        assert_eq!(c.args.len(), 2);
                    }
                    _ => panic!("expected command"),
                }
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_assign_int() {
        let stmts = parse("x = 42");
        match &stmts[0] {
            Stmt::Assign { name, value } => {
                assert_eq!(name, "x");
                assert!(matches!(value, Expr::Int(42)));
            }
            _ => panic!("expected assign"),
        }
    }

    #[test]
    fn parse_assign_expr() {
        let stmts = parse("x = ($a + 1)");
        match &stmts[0] {
            Stmt::Assign { name, value } => {
                assert_eq!(name, "x");
                assert!(matches!(value, Expr::BinOp { op: BinOp::Add, .. }));
            }
            _ => panic!("expected assign"),
        }
    }

    #[test]
    fn parse_pipe() {
        let stmts = parse("cat file | echo");
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                assert_eq!(p.steps.len(), 2);
                match (&p.steps[0], &p.steps[1]) {
                    (PipeStep::Command(c0), PipeStep::Command(c1)) => {
                        assert_eq!(c0.name, "cat");
                        assert_eq!(c1.name, "echo");
                    }
                    _ => panic!("expected commands"),
                }
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_redirect() {
        let stmts = parse("echo hello -> out.txt");
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                assert_eq!(p.steps.len(), 1);
                assert!(p.redirect.is_some());
                let r = p.redirect.as_ref().unwrap();
                assert!(!r.append);
                assert_eq!(r.target, "out.txt");
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_if_else() {
        let stmts = parse("if ($x > 5) { echo big } else { echo small }");
        match &stmts[0] {
            Stmt::If {
                cond,
                then_block,
                else_block,
            } => {
                assert!(matches!(cond, Expr::BinOp { op: BinOp::Gt, .. }));
                assert_eq!(then_block.len(), 1);
                assert!(else_block.is_some());
            }
            _ => panic!("expected if"),
        }
    }

    #[test]
    fn parse_for() {
        let stmts = parse("for i in (1..10) { echo $i }");
        match &stmts[0] {
            Stmt::For {
                var, index_var, iter, body,
            } => {
                assert_eq!(var, "i");
                assert!(index_var.is_none());
                assert!(matches!(iter, Expr::Range { .. }));
                assert_eq!(body.len(), 1);
            }
            _ => panic!("expected for"),
        }
    }

    #[test]
    fn parse_while() {
        let stmts = parse("while ($x > 0) { x = ($x - 1) }");
        match &stmts[0] {
            Stmt::While { cond, body } => {
                assert!(matches!(cond, Expr::BinOp { op: BinOp::Gt, .. }));
                assert_eq!(body.len(), 1);
            }
            _ => panic!("expected while"),
        }
    }

    #[test]
    fn parse_semicolons() {
        let stmts = parse("echo a ; echo b ; echo c");
        assert_eq!(stmts.len(), 3);
    }

    #[test]
    fn parse_nested_expr() {
        let stmts = parse("x = (($a + $b) * 2)");
        match &stmts[0] {
            Stmt::Assign { value, .. } => {
                assert!(matches!(value, Expr::BinOp { op: BinOp::Mul, .. }));
            }
            _ => panic!("expected assign"),
        }
    }

    #[test]
    fn parse_logical() {
        let stmts = parse("if ($x > 0 and $x < 100) { echo ok }");
        match &stmts[0] {
            Stmt::If { cond, .. } => {
                assert!(matches!(cond, Expr::BinOp { op: BinOp::And, .. }));
            }
            _ => panic!("expected if"),
        }
    }

    #[test]
    fn parse_else_if() {
        let stmts = parse("if ($x > 10) { echo big } else if ($x > 5) { echo mid } else { echo small }");
        match &stmts[0] {
            Stmt::If { else_block, .. } => {
                let eb = else_block.as_ref().unwrap();
                assert_eq!(eb.len(), 1);
                assert!(matches!(eb[0], Stmt::If { .. }));
            }
            _ => panic!("expected if"),
        }
    }

    #[test]
    fn parse_expr_as_arg() {
        let stmts = parse("echo ($x + 1)");
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                match &p.steps[0] {
                    PipeStep::Command(c) => {
                        assert_eq!(c.args.len(), 1);
                        assert!(matches!(c.args[0], Arg::Expr(_)));
                    }
                    _ => panic!("expected command"),
                }
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_string_assign() {
        let stmts = parse(r#"name = "Alice""#);
        match &stmts[0] {
            Stmt::Assign { name, value } => {
                assert_eq!(name, "name");
                assert!(matches!(value, Expr::Str(s) if s == "Alice"));
            }
            _ => panic!("expected assign"),
        }
    }

    #[test]
    fn parse_range_expr() {
        let stmts = parse("x = (1..10)");
        match &stmts[0] {
            Stmt::Assign { value, .. } => {
                assert!(matches!(value, Expr::Range { .. }));
            }
            _ => panic!("expected assign"),
        }
    }

    #[test]
    fn parse_expr_pipe_step() {
        let stmts = parse("(1..5) | each { echo $it }");
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                assert_eq!(p.steps.len(), 2);
                assert!(matches!(p.steps[0], PipeStep::Expr(_)));
                assert!(matches!(p.steps[1], PipeStep::Each(_)));
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_where_map_count() {
        let stmts = parse("(1..10) | where ($it > 5) | map ($it * 2) | count");
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                assert_eq!(p.steps.len(), 4);
                assert!(matches!(p.steps[0], PipeStep::Expr(_)));
                assert!(matches!(p.steps[1], PipeStep::Where(_)));
                assert!(matches!(p.steps[2], PipeStep::Map(_)));
                assert!(matches!(p.steps[3], PipeStep::Count));
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_assign_implicit_add() {
        let stmts = parse("x = $a + 1");
        match &stmts[0] {
            Stmt::Assign { name, value } => {
                assert_eq!(name, "x");
                assert!(matches!(value, Expr::BinOp { op: BinOp::Add, .. }));
            }
            _ => panic!("expected assign"),
        }
    }

    #[test]
    fn parse_if_no_parens() {
        let stmts = parse("if $x > 5 { echo big }");
        match &stmts[0] {
            Stmt::If { cond, then_block, .. } => {
                assert!(matches!(cond, Expr::BinOp { op: BinOp::Gt, .. }));
                assert_eq!(then_block.len(), 1);
            }
            _ => panic!("expected if"),
        }
    }

    #[test]
    fn parse_while_no_parens() {
        let stmts = parse("while $x > 0 { echo $x }");
        match &stmts[0] {
            Stmt::While { cond, body } => {
                assert!(matches!(cond, Expr::BinOp { op: BinOp::Gt, .. }));
                assert_eq!(body.len(), 1);
            }
            _ => panic!("expected while"),
        }
    }

    #[test]
    fn parse_redirect_arrow() {
        let stmts = parse("echo hello -> out.txt");
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                assert!(p.redirect.is_some());
                let r = p.redirect.as_ref().unwrap();
                assert!(!r.append);
                assert_eq!(r.target, "out.txt");
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_redirect_darrow() {
        let stmts = parse("echo hello ->> out.txt");
        match &stmts[0] {
            Stmt::Pipeline(p) => {
                assert!(p.redirect.is_some());
                let r = p.redirect.as_ref().unwrap();
                assert!(r.append);
                assert_eq!(r.target, "out.txt");
            }
            _ => panic!("expected pipeline"),
        }
    }

    #[test]
    fn parse_if_with_fn_call_and_comparison() {
        let stmts = parse("if (len $a) > 0 { echo ok }");
        match &stmts[0] {
            Stmt::If { cond, .. } => {
                assert!(matches!(cond, Expr::BinOp { op: BinOp::Gt, .. }));
            }
            _ => panic!("expected if"),
        }
    }
}
