//! Text → tokens.

use crate::diag::{Diagnostic, Span};

pub const KEYWORDS: &[&str] = &[
    "module",
    "type",
    "entity",
    "invariant",
    "capability",
    "needs",
    "grants",
    "quota",
    "non_atomic",
    "observes",
    "extern",
    "effects",
    "reveals",
    "secret",
    "op",
    "where",
    "value",
    "uses",
    "requires",
    "ensures",
    "never",
    "error",
    "when",
    "true",
    "false",
];

/// Longest first, so that `==>` wins over `==`.
const SYMBOLS: &[&str] = &[
    "==>", "==", "!=", "<=", ">=", "<<", ">>", "&&", "||", "->", "(", ")", "[", "]", ",", ":", "..", ".", "=", "<", ">", "+", "-", "*",
    "/", "%", "!", "&", "|", "^",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    Int(u64),
    /// `1.250`: the digits without the point, and how many came after it.
    Dec(u64, u32),
    /// Text between double quotes, on one line.
    Str(String),
    Kw(&'static str),
    Sym(&'static str),
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: u32,
    col: u32,
}

pub fn lex(src: &str) -> Result<Vec<Token>, Diagnostic> {
    let mut lexer = Lexer { chars: src.chars().collect(), pos: 0, line: 1, col: 1 };
    let mut tokens = Vec::new();
    loop {
        lexer.skip_trivia();
        let span = lexer.span();
        let Some(c) = lexer.peek() else {
            tokens.push(Token { tok: Tok::Eof, span });
            return Ok(tokens);
        };
        let tok = if c.is_alphabetic() || c == '_' {
            lexer.word()
        } else if c.is_ascii_digit() {
            lexer.number()?
        } else if c == '"' {
            lexer.string()?
        } else {
            lexer.symbol()?
        };
        tokens.push(Token { tok, span });
    }
}

impl Lexer {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn span(&self) -> Span {
        Span { line: self.line, col: self.col }
    }

    fn bump(&mut self) -> char {
        let c = self.chars[self.pos];
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        c
    }

    fn starts_with(&self, text: &str) -> bool {
        text.chars().enumerate().all(|(i, c)| self.chars.get(self.pos + i) == Some(&c))
    }

    fn skip_trivia(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.bump();
            } else if self.starts_with("//") {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.bump();
                }
            } else {
                return;
            }
        }
    }

    fn take_while(&mut self, keep: impl Fn(char) -> bool) -> String {
        let mut text = String::new();
        while self.peek().is_some_and(&keep) {
            text.push(self.bump());
        }
        text
    }

    fn word(&mut self) -> Tok {
        let text = self.take_while(|c| c.is_alphanumeric() || c == '_');
        match KEYWORDS.iter().find(|kw| **kw == text) {
            Some(kw) => Tok::Kw(kw),
            None => Tok::Ident(text),
        }
    }

    fn string(&mut self) -> Result<Tok, Diagnostic> {
        let span = self.span();
        self.bump();
        let text = self.take_while(|c| c != '"' && c != '\n');
        if self.peek() != Some('"') {
            return Err(Diagnostic::new("E0101", "text in quotes must close on the same line").at(span));
        }
        self.bump();
        Ok(Tok::Str(text))
    }

    fn number(&mut self) -> Result<Tok, Diagnostic> {
        let span = self.span();
        let text = self.take_while(|c| c.is_ascii_digit() || c == '_');
        let mut digits: String = text.chars().filter(|c| *c != '_').collect();
        let too_large = |_| Diagnostic::new("E0104", format!("`{text}` exceeds 2^64-1")).at(span);
        // A point is part of the number only with a digit right after it: `x.y` and `0 .. n` are not decimals.
        if self.peek() != Some('.') || !self.chars.get(self.pos + 1).is_some_and(char::is_ascii_digit) {
            return digits.parse::<u64>().map(Tok::Int).map_err(too_large);
        }
        self.bump();
        let decimals = self.take_while(|c| c.is_ascii_digit());
        digits.push_str(&decimals);
        digits.parse::<u64>().map(|units| Tok::Dec(units, decimals.len() as u32)).map_err(too_large)
    }

    fn symbol(&mut self) -> Result<Tok, Diagnostic> {
        let span = self.span();
        let Some(symbol) = SYMBOLS.iter().find(|s| self.starts_with(s)) else {
            let c = self.bump();
            return Err(Diagnostic::new("E0101", format!("`{c}` is not part of the language")).at(span));
        };
        for _ in 0..symbol.chars().count() {
            self.bump();
        }
        Ok(Tok::Sym(symbol))
    }
}
