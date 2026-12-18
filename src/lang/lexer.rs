use super::token::Token;

pub struct Lexer {
    input: Vec<char>,
    pos: usize,
    paren_depth: usize,
}

impl Lexer {
    pub fn new(input: &str) -> Self {
        Lexer {
            input: input.chars().collect(),
            pos: 0,
            paren_depth: 0,
        }
    }

    pub fn tokenize(&mut self) -> Result<Vec<Token>, String> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            let done = tok == Token::Eof;
            tokens.push(tok);
            if done {
                break;
            }
        }
        Ok(tokens)
    }

    fn ch(&self) -> char {
        self.input.get(self.pos).copied().unwrap_or('\0')
    }

    fn peek_ch(&self) -> char {
        self.input.get(self.pos + 1).copied().unwrap_or('\0')
    }

    fn advance(&mut self) -> char {
        let c = self.ch();
        self.pos += 1;
        c
    }

    fn skip_whitespace(&mut self) {
        while self.pos < self.input.len() && matches!(self.ch(), ' ' | '\t' | '\r') {
            self.advance();
        }
    }

    fn is_break_char(c: char) -> bool {
        matches!(
            c,
            ' ' | '\t'
                | '\r'
                | '\n'
                | '('
                | ')'
                | '{'
                | '}'
                | '|'
                | ';'
                | '='
                | '!'
                | '>'
                | '<'
                | '#'
                | '"'
                | '\''
                | '$'
                | '['
                | ']'
                | ','
                | ':'
        )
    }

    fn next_token(&mut self) -> Result<Token, String> {
        self.skip_whitespace();

        if self.pos >= self.input.len() {
            return Ok(Token::Eof);
        }

        let c = self.ch();

        match c {
            '\n' => {
                self.advance();
                Ok(Token::Newline)
            }
            '#' => {
                while self.pos < self.input.len() && self.ch() != '\n' {
                    self.advance();
                }
                self.next_token()
            }
            '"' => self.lex_double_string(),
            '\'' => self.lex_single_string(),
            '$' => self.lex_variable(),
            '(' => {
                self.advance();
                self.paren_depth += 1;
                Ok(Token::LParen)
            }
            ')' => {
                self.advance();
                self.paren_depth = self.paren_depth.saturating_sub(1);
                Ok(Token::RParen)
            }
            '{' => {
                self.advance();
                Ok(Token::LBrace)
            }
            '}' => {
                self.advance();
                Ok(Token::RBrace)
            }
            '[' => {
                self.advance();
                Ok(Token::LBracket)
            }
            ']' => {
                self.advance();
                Ok(Token::RBracket)
            }
            ',' => {
                self.advance();
                Ok(Token::Comma)
            }
            ':' => {
                self.advance();
                Ok(Token::Colon)
            }
            '|' => {
                self.advance();
                Ok(Token::Pipe)
            }
            ';' => {
                self.advance();
                Ok(Token::Semi)
            }
            '=' => {
                self.advance();
                if self.ch() == '=' {
                    self.advance();
                    Ok(Token::Eq)
                } else if self.ch() == '>' {
                    self.advance();
                    Ok(Token::FatArrow)
                } else {
                    Ok(Token::Assign)
                }
            }
            '!' => {
                self.advance();
                if self.ch() == '=' {
                    self.advance();
                    Ok(Token::Ne)
                } else {
                    Err("caractère inattendu '!'".to_string())
                }
            }
            '>' => {
                self.advance();
                if self.ch() == '=' {
                    self.advance();
                    Ok(Token::Ge)
                } else {
                    Ok(Token::Gt)
                }
            }
            '<' => {
                self.advance();
                if self.ch() == '=' {
                    self.advance();
                    Ok(Token::Le)
                } else {
                    Ok(Token::Lt)
                }
            }
            '-' if self.peek_ch() == '>' => {
                self.advance(); // consume '-'
                self.advance(); // consume '>'
                if self.ch() == '>' {
                    self.advance();
                    Ok(Token::DArrow)
                } else {
                    Ok(Token::Arrow)
                }
            }
            c if c.is_ascii_digit() => self.lex_number(),
            '.' if self.paren_depth == 0
                && self.pos + 2 < self.input.len()
                && self.input[self.pos + 1] == '.'
                && self.input[self.pos + 2] == '.' => {
                self.advance();
                self.advance();
                self.advance();
                Ok(Token::DotDotDot)
            }
            _ if self.paren_depth > 0 => self.lex_expr_token(),
            _ => self.lex_word(),
        }
    }

    // --- expression-mode tokens (inside parens) ---

    fn lex_expr_token(&mut self) -> Result<Token, String> {
        match self.ch() {
            '+' => {
                self.advance();
                Ok(Token::Plus)
            }
            '-' => {
                self.advance();
                Ok(Token::Minus)
            }
            '*' => {
                self.advance();
                Ok(Token::Star)
            }
            '/' => {
                self.advance();
                Ok(Token::Slash)
            }
            '%' => {
                self.advance();
                Ok(Token::Percent)
            }
            '.' if self.peek_ch() == '.' => {
                self.advance();
                self.advance();
                if self.ch() == '.' {
                    self.advance();
                    Ok(Token::DotDotDot)
                } else {
                    Ok(Token::DotDot)
                }
            }
            '.' => {
                self.advance();
                Ok(Token::Dot)
            }
            '?' => {
                self.advance();
                if self.pos < self.input.len() && self.ch() == '?' {
                    self.advance();
                    Ok(Token::QuestionQuestion)
                } else if self.pos < self.input.len() && self.ch() == '.' {
                    self.advance();
                    Ok(Token::QuestionDot)
                } else {
                    Ok(Token::Question)
                }
            }
            c if c.is_alphabetic() || c == '_' => self.lex_ident(),
            c => Err(format!("caractère inattendu '{}'", c)),
        }
    }

    fn lex_ident(&mut self) -> Result<Token, String> {
        let start = self.pos;
        while self.pos < self.input.len()
            && (self.ch().is_alphanumeric() || self.ch() == '_')
        {
            self.advance();
        }
        if self.ch() == ':' && self.peek_ch().is_alphanumeric() {
            self.advance(); // consume ':'
            while self.pos < self.input.len()
                && (self.ch().is_alphanumeric() || self.ch() == '_')
            {
                self.advance();
            }
        }
        let word: String = self.input[start..self.pos].iter().collect();
        Ok(Self::keyword_or(&word, |w| Token::Ident(w)))
    }

    // --- command-mode tokens (outside parens) ---

    fn lex_word(&mut self) -> Result<Token, String> {
        let start = self.pos;
        while self.pos < self.input.len() && !Self::is_break_char(self.ch()) {
            self.advance();
        }
        // --flag=value : consume '=' and value as part of the word
        if self.ch() == '=' && self.pos >= start + 3 && self.input[start] == '-' && self.input[start + 1] == '-' {
            self.advance(); // consume '='
            while self.pos < self.input.len() && !Self::is_break_char(self.ch()) {
                self.advance();
            }
        }
        if self.ch() == ':' && self.peek_ch().is_alphanumeric() {
            self.advance(); // consume ':'
            while self.pos < self.input.len() && !Self::is_break_char(self.ch()) {
                self.advance();
            }
        }
        if self.pos == start {
            let c = self.advance();
            return Err(format!("caractère inattendu '{}'", c));
        }
        let word: String = self.input[start..self.pos].iter().collect();
        Ok(Self::keyword_or(&word, |w| Token::Word(w)))
    }

    // --- shared helpers ---

    fn keyword_or(word: &str, fallback: impl FnOnce(String) -> Token) -> Token {
        match word {
            "if" => Token::If,
            "else" => Token::Else,
            "for" => Token::For,
            "in" => Token::In,
            "while" => Token::While,
            "and" => Token::And,
            "or" => Token::Or,
            "not" => Token::Not,
            "true" => Token::True,
            "false" => Token::False,
            "each" => Token::Each,
            "where" => Token::Where,
            "map" => Token::Map,
            "count" => Token::Count,
            "fn" => Token::Fn,
            "return" => Token::Return,
            "native" => Token::Native,
            "break" => Token::Break,
            "continue" => Token::Continue,
            "source" => Token::Source,
            "match" => Token::Match,
            "try" => Token::Try,
            "catch" => Token::Catch,
            "is" => Token::Is,
            "null" => Token::Null,
            "sort_by" => Token::SortBy,
            "throw" => Token::Throw,
            "with" => Token::With,
            "as" => Token::As,
            "_" => Token::Underscore,
            _ => fallback(word.to_string()),
        }
    }

    fn lex_number(&mut self) -> Result<Token, String> {
        let start = self.pos;
        while self.pos < self.input.len() && self.ch().is_ascii_digit() {
            self.advance();
        }
        if self.ch() == '.' && self.peek_ch() != '.' && self.peek_ch().is_ascii_digit() {
            self.advance(); // consume '.'
            while self.pos < self.input.len() && self.ch().is_ascii_digit() {
                self.advance();
            }
            let s: String = self.input[start..self.pos].iter().collect();
            let f: f64 = s.parse().map_err(|e| format!("float invalide: {}", e))?;
            return Ok(Token::Float(f));
        }
        let s: String = self.input[start..self.pos].iter().collect();
        let n: i64 = s.parse().map_err(|e| format!("entier invalide: {}", e))?;
        Ok(Token::Int(n))
    }

    fn lex_double_string(&mut self) -> Result<Token, String> {
        self.advance(); // opening "
        let triple = self.ch() == '"' && self.peek_ch() == '"';
        if triple {
            self.advance();
            self.advance();
            if self.ch() == '\n' { self.advance(); }
        }
        let mut s = String::new();
        let mut has_var = false;
        loop {
            if self.pos >= self.input.len() {
                return Err("chaîne non terminée".to_string());
            }
            if triple {
                if self.ch() == '"'
                    && self.pos + 2 < self.input.len()
                    && self.input[self.pos + 1] == '"'
                    && self.input[self.pos + 2] == '"'
                {
                    self.advance(); self.advance(); self.advance();
                    break;
                }
            } else if self.ch() == '"' {
                self.advance();
                break;
            }
            if self.ch() == '\\' {
                self.advance();
                match self.ch() {
                    'n' => { s.push('\n'); self.advance(); }
                    't' => { s.push('\t'); self.advance(); }
                    '\\' => { s.push('\\'); self.advance(); }
                    '"' => { s.push('"'); self.advance(); }
                    '$' => { s.push('$'); self.advance(); }
                    c => { s.push('\\'); s.push(c); self.advance(); }
                }
            } else {
                if self.ch() == '$' { has_var = true; }
                s.push(self.advance());
            }
        }
        Ok(if has_var { Token::InterpStr(s) } else { Token::Str(s) })
    }

    fn lex_single_string(&mut self) -> Result<Token, String> {
        self.advance(); // opening '
        let triple = self.ch() == '\'' && self.peek_ch() == '\'';
        if triple {
            self.advance();
            self.advance();
            if self.ch() == '\n' { self.advance(); }
        }
        let mut s = String::new();
        loop {
            if self.pos >= self.input.len() {
                return Err("chaîne non terminée".to_string());
            }
            if triple {
                if self.ch() == '\''
                    && self.pos + 2 < self.input.len()
                    && self.input[self.pos + 1] == '\''
                    && self.input[self.pos + 2] == '\''
                {
                    self.advance(); self.advance(); self.advance();
                    break;
                }
            } else if self.ch() == '\'' {
                self.advance();
                break;
            }
            s.push(self.advance());
        }
        Ok(Token::Str(s))
    }

    fn lex_variable(&mut self) -> Result<Token, String> {
        self.advance(); // consume $
        let start = self.pos;
        while self.pos < self.input.len()
            && (self.ch().is_alphanumeric() || self.ch() == '_')
        {
            self.advance();
        }
        if self.pos == start {
            return Err("nom de variable attendu après '$'".to_string());
        }
        let name: String = self.input[start..self.pos].iter().collect();
        Ok(Token::Var(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex(input: &str) -> Vec<Token> {
        Lexer::new(input).tokenize().unwrap()
    }

    #[test]
    fn simple_command() {
        let tokens = lex("echo hello");
        assert_eq!(
            tokens,
            vec![Token::Word("echo".into()), Token::Word("hello".into()), Token::Eof]
        );
    }

    #[test]
    fn assignment() {
        let tokens = lex("x = 42");
        assert_eq!(
            tokens,
            vec![Token::Word("x".into()), Token::Assign, Token::Int(42), Token::Eof]
        );
    }

    #[test]
    fn expression_in_parens() {
        let tokens = lex("($x + 3.14)");
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Var("x".into()),
                Token::Plus,
                Token::Float(3.14),
                Token::RParen,
                Token::Eof
            ]
        );
    }

    #[test]
    fn comparison_in_parens() {
        let tokens = lex("($x >= 10)");
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Var("x".into()),
                Token::Ge,
                Token::Int(10),
                Token::RParen,
                Token::Eof
            ]
        );
    }

    #[test]
    fn gt_outside_parens() {
        let tokens = lex("echo hello > file.txt");
        assert_eq!(
            tokens,
            vec![
                Token::Word("echo".into()),
                Token::Word("hello".into()),
                Token::Gt,
                Token::Word("file.txt".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn append_redirect() {
        let tokens = lex("echo data ->> log.txt");
        assert_eq!(
            tokens,
            vec![
                Token::Word("echo".into()),
                Token::Word("data".into()),
                Token::DArrow,
                Token::Word("log.txt".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn simple_redirect() {
        let tokens = lex("echo data -> log.txt");
        assert_eq!(
            tokens,
            vec![
                Token::Word("echo".into()),
                Token::Word("data".into()),
                Token::Arrow,
                Token::Word("log.txt".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn pipe() {
        let tokens = lex("cat file | echo");
        assert_eq!(
            tokens,
            vec![
                Token::Word("cat".into()),
                Token::Word("file".into()),
                Token::Pipe,
                Token::Word("echo".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn keywords() {
        let tokens = lex("if else for in while true false and or not");
        assert_eq!(
            tokens,
            vec![
                Token::If,
                Token::Else,
                Token::For,
                Token::In,
                Token::While,
                Token::True,
                Token::False,
                Token::And,
                Token::Or,
                Token::Not,
                Token::Eof
            ]
        );
    }

    #[test]
    fn path_as_word() {
        let tokens = lex("cat /home/user/file.txt");
        assert_eq!(
            tokens,
            vec![
                Token::Word("cat".into()),
                Token::Word("/home/user/file.txt".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn dotdot_path() {
        let tokens = lex("cd ..");
        assert_eq!(
            tokens,
            vec![Token::Word("cd".into()), Token::Word("..".into()), Token::Eof]
        );
    }

    #[test]
    fn dotdot_in_expr() {
        let tokens = lex("(1..10)");
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Int(1),
                Token::DotDot,
                Token::Int(10),
                Token::RParen,
                Token::Eof
            ]
        );
    }

    #[test]
    fn string_interpolation() {
        let tokens = lex(r#""hello $name""#);
        assert_eq!(
            tokens,
            vec![Token::InterpStr("hello $name".into()), Token::Eof]
        );
    }

    #[test]
    fn single_quote_no_interp() {
        let tokens = lex("'hello $name'");
        assert_eq!(
            tokens,
            vec![Token::Str("hello $name".into()), Token::Eof]
        );
    }

    #[test]
    fn semicolons() {
        let tokens = lex("echo a ; echo b");
        assert_eq!(
            tokens,
            vec![
                Token::Word("echo".into()),
                Token::Word("a".into()),
                Token::Semi,
                Token::Word("echo".into()),
                Token::Word("b".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn float_vs_range() {
        let tokens = lex("(3.14)");
        assert_eq!(
            tokens,
            vec![Token::LParen, Token::Float(3.14), Token::RParen, Token::Eof]
        );
        let tokens = lex("(3..14)");
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Int(3),
                Token::DotDot,
                Token::Int(14),
                Token::RParen,
                Token::Eof
            ]
        );
    }

    #[test]
    fn comment() {
        let tokens = lex("echo hello # this is a comment");
        assert_eq!(
            tokens,
            vec![Token::Word("echo".into()), Token::Word("hello".into()), Token::Eof]
        );
    }

    #[test]
    fn escape_in_string() {
        let tokens = lex(r#""line1\nline2""#);
        assert_eq!(
            tokens,
            vec![Token::Str("line1\nline2".into()), Token::Eof]
        );
    }

    #[test]
    fn negative_in_expr() {
        let tokens = lex("(-5)");
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Minus,
                Token::Int(5),
                Token::RParen,
                Token::Eof
            ]
        );
    }

    #[test]
    fn stream_keywords() {
        let tokens = lex("each where map count");
        assert_eq!(
            tokens,
            vec![Token::Each, Token::Where, Token::Map, Token::Count, Token::Eof]
        );
    }

    #[test]
    fn flags_short_and_long() {
        let tokens = lex("ls -l -a");
        assert_eq!(
            tokens,
            vec![
                Token::Word("ls".into()),
                Token::Word("-l".into()),
                Token::Word("-a".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn flags_double_dash() {
        let tokens = lex("cmd --verbose --output=file.txt");
        assert_eq!(
            tokens,
            vec![
                Token::Word("cmd".into()),
                Token::Word("--verbose".into()),
                Token::Word("--output=file.txt".into()),
                Token::Eof
            ]
        );
    }

    #[test]
    fn stream_pipeline() {
        let tokens = lex("(1..5) | each { echo $it }");
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Int(1),
                Token::DotDot,
                Token::Int(5),
                Token::RParen,
                Token::Pipe,
                Token::Each,
                Token::LBrace,
                Token::Word("echo".into()),
                Token::Var("it".into()),
                Token::RBrace,
                Token::Eof
            ]
        );
    }
}
