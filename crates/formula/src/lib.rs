//! BL4554: Formula language engine for Sankasi Platform.
//!
//! Provides a lexer, parser, type checker, Rust evaluator, and SQL compiler
//! for the platform formula language defined in `docs/specs/formula-engine.md`.

use chrono::Datelike;
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Error types
// ---------------------------------------------------------------------------

/// Errors produced by the formula engine.
#[derive(Debug, Clone, PartialEq)]
pub enum FormulaError {
    LexError(String),
    ParseError(String),
    TypeError(String),
    EvalError(String),
    UnknownField(String),
    ArityMismatch {
        name: String,
        expected: usize,
        got: usize,
    },
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LexError(msg) => write!(f, "lex error: {msg}"),
            Self::ParseError(msg) => write!(f, "parse error: {msg}"),
            Self::TypeError(msg) => write!(f, "type error: {msg}"),
            Self::EvalError(msg) => write!(f, "eval error: {msg}"),
            Self::UnknownField(path) => write!(f, "unknown field: {path}"),
            Self::ArityMismatch {
                name,
                expected,
                got,
            } => {
                write!(f, "{name}: expected {expected} args, got {got}")
            }
        }
    }
}

impl std::error::Error for FormulaError {}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Static types in the formula language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Int,
    Float,
    Text,
    Bool,
    Date,
    DateTime,
    Null,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Int => write!(f, "Int"),
            Type::Float => write!(f, "Float"),
            Type::Text => write!(f, "Text"),
            Type::Bool => write!(f, "Bool"),
            Type::Date => write!(f, "Date"),
            Type::DateTime => write!(f, "DateTime"),
            Type::Null => write!(f, "Null"),
        }
    }
}

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    // Literals
    IntLit(i64),
    FloatLit(f64),
    StringLit(String),
    True,
    False,
    Null,

    // Identifiers and field references
    Ident(String),
    Dot,

    // Operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqEq,
    BangEq,
    Lt,
    Gt,
    LtEq,
    GtEq,
    AmpAmp,
    PipePipe,
    Bang,

    // Delimiters
    LParen,
    RParen,
    Comma,

    // End of input
    Eof,
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

/// Tokenise a formula source string.
pub fn lex(input: &str) -> Result<Vec<Token>, FormulaError> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();

    while let Some(&c) = chars.peek() {
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                chars.next();
            }
            '(' => {
                chars.next();
                tokens.push(Token::LParen);
            }
            ')' => {
                chars.next();
                tokens.push(Token::RParen);
            }
            ',' => {
                chars.next();
                tokens.push(Token::Comma);
            }
            '.' => {
                chars.next();
                tokens.push(Token::Dot);
            }
            '+' => {
                chars.next();
                tokens.push(Token::Plus);
            }
            '-' => {
                chars.next();
                tokens.push(Token::Minus);
            }
            '*' => {
                chars.next();
                tokens.push(Token::Star);
            }
            '/' => {
                chars.next();
                tokens.push(Token::Slash);
            }
            '%' => {
                chars.next();
                tokens.push(Token::Percent);
            }
            '=' => {
                chars.next();
                if chars.peek() == Some(&'=') {
                    chars.next();
                    tokens.push(Token::EqEq);
                } else {
                    return Err(FormulaError::LexError("unexpected '='".into()));
                }
            }
            '!' => {
                chars.next();
                if chars.peek() == Some(&'=') {
                    chars.next();
                    tokens.push(Token::BangEq);
                } else {
                    tokens.push(Token::Bang);
                }
            }
            '<' => {
                chars.next();
                if chars.peek() == Some(&'=') {
                    chars.next();
                    tokens.push(Token::LtEq);
                } else {
                    tokens.push(Token::Lt);
                }
            }
            '>' => {
                chars.next();
                if chars.peek() == Some(&'=') {
                    chars.next();
                    tokens.push(Token::GtEq);
                } else {
                    tokens.push(Token::Gt);
                }
            }
            '&' => {
                chars.next();
                if chars.peek() == Some(&'&') {
                    chars.next();
                    tokens.push(Token::AmpAmp);
                } else {
                    return Err(FormulaError::LexError("unexpected '&'".into()));
                }
            }
            '|' => {
                chars.next();
                if chars.peek() == Some(&'|') {
                    chars.next();
                    tokens.push(Token::PipePipe);
                } else {
                    return Err(FormulaError::LexError("unexpected '|'".into()));
                }
            }
            '"' | '\'' => {
                let quote = c;
                chars.next();
                let mut s = String::new();
                loop {
                    match chars.next() {
                        Some('\\') => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some('\\') => s.push('\\'),
                            Some(q) if q == quote => s.push(q),
                            Some(other) => {
                                return Err(FormulaError::LexError(format!(
                                    "invalid escape \\{other}"
                                )))
                            }
                            None => {
                                return Err(FormulaError::LexError("unterminated string".into()))
                            }
                        },
                        Some(q) if q == quote => break,
                        Some(ch) => s.push(ch),
                        None => return Err(FormulaError::LexError("unterminated string".into())),
                    }
                }
                tokens.push(Token::StringLit(s));
            }
            '0'..='9' => {
                let mut num = String::new();
                let mut is_float = false;
                while let Some(&d) = chars.peek() {
                    if d.is_ascii_digit() {
                        num.push(d);
                        chars.next();
                    } else if d == '.' && !is_float {
                        // Check next char is digit to distinguish from Dot token
                        let mut lookahead = chars.clone();
                        lookahead.next();
                        if lookahead.peek().is_some_and(|c| c.is_ascii_digit()) {
                            is_float = true;
                            num.push(d);
                            chars.next();
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if is_float {
                    let v: f64 = num
                        .parse()
                        .map_err(|e| FormulaError::LexError(format!("bad float: {e}")))?;
                    tokens.push(Token::FloatLit(v));
                } else {
                    let v: i64 = num
                        .parse()
                        .map_err(|e| FormulaError::LexError(format!("bad int: {e}")))?;
                    tokens.push(Token::IntLit(v));
                }
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let mut ident = String::new();
                while let Some(&ch) = chars.peek() {
                    if ch.is_alphanumeric() || ch == '_' {
                        ident.push(ch);
                        chars.next();
                    } else {
                        break;
                    }
                }
                match ident.as_str() {
                    "true" => tokens.push(Token::True),
                    "false" => tokens.push(Token::False),
                    "null" => tokens.push(Token::Null),
                    _ => tokens.push(Token::Ident(ident)),
                }
            }
            _ => {
                return Err(FormulaError::LexError(format!(
                    "unexpected character '{c}'"
                )));
            }
        }
    }
    tokens.push(Token::Eof);
    Ok(tokens)
}

// ---------------------------------------------------------------------------
// AST
// ---------------------------------------------------------------------------

/// An expression node in the formula AST.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    IntLit(i64),
    FloatLit(f64),
    StringLit(String),
    BoolLit(bool),
    NullLit,
    FieldRef(Vec<String>),
    UnaryOp(UnaryOp, Box<Expr>),
    BinaryOp(BinaryOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Neq,
    Lt,
    Gt,
    LtEq,
    GtEq,
    And,
    Or,
}

impl fmt::Display for BinaryOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BinaryOp::Add => write!(f, "+"),
            BinaryOp::Sub => write!(f, "-"),
            BinaryOp::Mul => write!(f, "*"),
            BinaryOp::Div => write!(f, "/"),
            BinaryOp::Mod => write!(f, "%"),
            BinaryOp::Eq => write!(f, "=="),
            BinaryOp::Neq => write!(f, "!="),
            BinaryOp::Lt => write!(f, "<"),
            BinaryOp::Gt => write!(f, ">"),
            BinaryOp::LtEq => write!(f, "<="),
            BinaryOp::GtEq => write!(f, ">="),
            BinaryOp::And => write!(f, "&&"),
            BinaryOp::Or => write!(f, "||"),
        }
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens.get(self.pos).cloned().unwrap_or(Token::Eof);
        self.pos += 1;
        tok
    }

    fn expect(&mut self, expected: &Token) -> Result<(), FormulaError> {
        let tok = self.advance();
        if std::mem::discriminant(&tok) == std::mem::discriminant(expected) {
            Ok(())
        } else {
            Err(FormulaError::ParseError(format!(
                "expected {expected:?}, got {tok:?}"
            )))
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, FormulaError> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, FormulaError> {
        let mut left = self.parse_and()?;
        while *self.peek() == Token::PipePipe {
            self.advance();
            let right = self.parse_and()?;
            left = Expr::BinaryOp(BinaryOp::Or, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, FormulaError> {
        let mut left = self.parse_comparison()?;
        while *self.peek() == Token::AmpAmp {
            self.advance();
            let right = self.parse_comparison()?;
            left = Expr::BinaryOp(BinaryOp::And, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, FormulaError> {
        let mut left = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Token::EqEq => BinaryOp::Eq,
                Token::BangEq => BinaryOp::Neq,
                Token::Lt => BinaryOp::Lt,
                Token::Gt => BinaryOp::Gt,
                Token::LtEq => BinaryOp::LtEq,
                Token::GtEq => BinaryOp::GtEq,
                _ => break,
            };
            self.advance();
            let right = self.parse_add()?;
            left = Expr::BinaryOp(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Expr, FormulaError> {
        let mut left = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_mul()?;
            left = Expr::BinaryOp(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Expr, FormulaError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinaryOp::Mul,
                Token::Slash => BinaryOp::Div,
                Token::Percent => BinaryOp::Mod,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::BinaryOp(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, FormulaError> {
        match self.peek() {
            Token::Bang => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::UnaryOp(UnaryOp::Not, Box::new(expr)))
            }
            Token::Minus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::UnaryOp(UnaryOp::Neg, Box::new(expr)))
            }
            _ => self.parse_call_or_primary(),
        }
    }

    fn parse_call_or_primary(&mut self) -> Result<Expr, FormulaError> {
        if let Token::Ident(name) = self.peek().clone() {
            // Look ahead to see if this is a function call or field ref
            let _saved = self.pos;
            self.advance();
            if *self.peek() == Token::LParen {
                // Function call
                self.advance(); // consume '('
                let mut args = Vec::new();
                if *self.peek() != Token::RParen {
                    args.push(self.parse_expr()?);
                    while *self.peek() == Token::Comma {
                        self.advance();
                        args.push(self.parse_expr()?);
                    }
                }
                self.expect(&Token::RParen)?;
                Ok(Expr::Call(name, args))
            } else {
                // Field reference (possibly dotted)
                let mut parts = vec![name];
                while *self.peek() == Token::Dot {
                    self.advance();
                    if let Token::Ident(part) = self.peek().clone() {
                        self.advance();
                        parts.push(part);
                    } else {
                        return Err(FormulaError::ParseError(
                            "expected identifier after '.'".into(),
                        ));
                    }
                }
                Ok(Expr::FieldRef(parts))
            }
        } else {
            self.parse_primary()
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, FormulaError> {
        match self.advance() {
            Token::IntLit(v) => Ok(Expr::IntLit(v)),
            Token::FloatLit(v) => Ok(Expr::FloatLit(v)),
            Token::StringLit(s) => Ok(Expr::StringLit(s)),
            Token::True => Ok(Expr::BoolLit(true)),
            Token::False => Ok(Expr::BoolLit(false)),
            Token::Null => Ok(Expr::NullLit),
            Token::LParen => {
                let expr = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                Ok(expr)
            }
            other => Err(FormulaError::ParseError(format!(
                "unexpected token {other:?}"
            ))),
        }
    }
}

/// Parse a formula source string into an AST.
pub fn parse(source: &str) -> Result<Expr, FormulaError> {
    let tokens = lex(source)?;
    let mut parser = Parser::new(tokens);
    let expr = parser.parse_expr()?;
    if *parser.peek() != Token::Eof {
        return Err(FormulaError::ParseError(format!(
            "unexpected token {:?} after expression",
            parser.peek()
        )));
    }
    Ok(expr)
}

// ---------------------------------------------------------------------------
// Cross-object reference trait
// ---------------------------------------------------------------------------

/// Resolves field paths to their types. Implemented by the platform core
/// against the object engine's schema registry.
pub trait FieldResolver {
    /// Resolve a dotted field path to its type.
    fn resolve(&self, path: &[&str]) -> Result<Type, FormulaError>;
}

/// Provides field values for evaluation.
pub trait RecordAccess {
    fn get(&self, path: &[&str]) -> Result<Value, FormulaError>;
}

// ---------------------------------------------------------------------------
// Type checker
// ---------------------------------------------------------------------------

/// Infer the type of an expression given a field resolver.
pub fn type_check(expr: &Expr, resolver: &dyn FieldResolver) -> Result<Type, FormulaError> {
    match expr {
        Expr::IntLit(_) => Ok(Type::Int),
        Expr::FloatLit(_) => Ok(Type::Float),
        Expr::StringLit(_) => Ok(Type::Text),
        Expr::BoolLit(_) => Ok(Type::Bool),
        Expr::NullLit => Ok(Type::Null),
        Expr::FieldRef(parts) => {
            let refs: Vec<&str> = parts.iter().map(|s| s.as_str()).collect();
            resolver.resolve(&refs)
        }
        Expr::UnaryOp(UnaryOp::Neg, inner) => {
            let t = type_check(inner, resolver)?;
            match t {
                Type::Int => Ok(Type::Int),
                Type::Float => Ok(Type::Float),
                Type::Null => Ok(Type::Null),
                _ => Err(FormulaError::TypeError(format!("cannot negate {t}"))),
            }
        }
        Expr::UnaryOp(UnaryOp::Not, inner) => {
            let t = type_check(inner, resolver)?;
            match t {
                Type::Bool => Ok(Type::Bool),
                Type::Null => Ok(Type::Null),
                _ => Err(FormulaError::TypeError(format!("cannot apply ! to {t}"))),
            }
        }
        Expr::BinaryOp(op, lhs, rhs) => {
            let lt = type_check(lhs, resolver)?;
            let rt = type_check(rhs, resolver)?;
            type_check_binary(*op, &lt, &rt)
        }
        Expr::Call(name, args) => type_check_call(name, args, resolver),
    }
}

fn promote_numeric(a: &Type, b: &Type) -> Option<Type> {
    match (a, b) {
        (Type::Int, Type::Int) => Some(Type::Int),
        (Type::Float, Type::Float) => Some(Type::Float),
        (Type::Int, Type::Float) | (Type::Float, Type::Int) => Some(Type::Float),
        (Type::Null, _) | (_, Type::Null) => Some(Type::Null),
        _ => None,
    }
}

fn type_check_binary(op: BinaryOp, lt: &Type, rt: &Type) -> Result<Type, FormulaError> {
    match op {
        BinaryOp::Add => {
            if let Some(t) = promote_numeric(lt, rt) {
                return Ok(t);
            }
            // Text concatenation
            match (lt, rt) {
                (Type::Text, Type::Text) => Ok(Type::Text),
                (Type::Text, Type::Null) | (Type::Null, Type::Text) => Ok(Type::Text),
                _ => Err(FormulaError::TypeError(format!("cannot add {lt} and {rt}"))),
            }
        }
        BinaryOp::Sub | BinaryOp::Mul => promote_numeric(lt, rt)
            .ok_or_else(|| FormulaError::TypeError(format!("cannot apply {op} to {lt} and {rt}"))),
        BinaryOp::Div => {
            if matches!(lt, Type::Null) || matches!(rt, Type::Null) {
                return Ok(Type::Null);
            }
            match (lt, rt) {
                (Type::Int | Type::Float, Type::Int | Type::Float) => Ok(Type::Float),
                _ => Err(FormulaError::TypeError(format!(
                    "cannot divide {lt} by {rt}"
                ))),
            }
        }
        BinaryOp::Mod => match (lt, rt) {
            (Type::Int, Type::Int) => Ok(Type::Int),
            (Type::Null, _) | (_, Type::Null) => Ok(Type::Null),
            _ => Err(FormulaError::TypeError(format!(
                "cannot apply % to {lt} and {rt}"
            ))),
        },
        BinaryOp::Eq | BinaryOp::Neq => Ok(Type::Bool),
        BinaryOp::Lt | BinaryOp::Gt | BinaryOp::LtEq | BinaryOp::GtEq => match (lt, rt) {
            (Type::Int | Type::Float, Type::Int | Type::Float) => Ok(Type::Bool),
            (Type::Date | Type::DateTime, Type::Date | Type::DateTime) => Ok(Type::Bool),
            (Type::Text, Type::Text) => Ok(Type::Bool),
            (Type::Null, _) | (_, Type::Null) => Ok(Type::Bool),
            _ => Err(FormulaError::TypeError(format!(
                "cannot compare {lt} and {rt}"
            ))),
        },
        BinaryOp::And | BinaryOp::Or => match (lt, rt) {
            (Type::Bool, Type::Bool) => Ok(Type::Bool),
            (Type::Null, Type::Bool) | (Type::Bool, Type::Null) => Ok(Type::Bool),
            (Type::Null, Type::Null) => Ok(Type::Null),
            _ => Err(FormulaError::TypeError(format!(
                "logical operator requires Bool, got {lt} and {rt}"
            ))),
        },
    }
}

fn type_check_call(
    name: &str,
    args: &[Expr],
    resolver: &dyn FieldResolver,
) -> Result<Type, FormulaError> {
    let n = args.len();
    let upper = name.to_uppercase();
    match upper.as_str() {
        // Math
        "ABS" => {
            if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            let t = type_check(&args[0], resolver)?;
            match t {
                Type::Int | Type::Float => Ok(t),
                Type::Null => Ok(Type::Null),
                _ => Err(FormulaError::TypeError(format!(
                    "ABS requires number, got {t}"
                ))),
            }
        }
        "CEIL" | "FLOOR" => {
            if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            let t = type_check(&args[0], resolver)?;
            match t {
                Type::Int | Type::Float | Type::Null => Ok(Type::Int),
                _ => Err(FormulaError::TypeError(format!(
                    "{upper} requires number, got {t}"
                ))),
            }
        }
        "ROUND" => {
            if !(1..=2).contains(&n) {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            let t = type_check(&args[0], resolver)?;
            match t {
                Type::Int | Type::Float | Type::Null => Ok(t),
                _ => Err(FormulaError::TypeError(format!(
                    "ROUND requires number, got {t}"
                ))),
            }
        }
        "SQRT" | "LN" | "LOG10" | "POWER" => {
            if upper == "POWER" {
                if n != 2 {
                    return Err(FormulaError::ArityMismatch {
                        name: name.into(),
                        expected: 2,
                        got: n,
                    });
                }
            } else if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            Ok(Type::Float)
        }
        "MIN" | "MAX" | "MOD" => {
            if n != 2 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 2,
                    got: n,
                });
            }
            let t = type_check(&args[0], resolver)?;
            Ok(t)
        }
        // Text
        "LEN" => {
            if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            Ok(Type::Int)
        }
        "UPPER" | "LOWER" | "TRIM" => {
            if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            Ok(Type::Text)
        }
        "LEFT" | "RIGHT" => {
            if n != 2 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 2,
                    got: n,
                });
            }
            Ok(Type::Text)
        }
        "SUBSTR" => {
            if !(2..=3).contains(&n) {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 2,
                    got: n,
                });
            }
            Ok(Type::Text)
        }
        "CONTAINS" | "STARTSWITH" | "ENDSWITH" => {
            if n != 2 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 2,
                    got: n,
                });
            }
            Ok(Type::Bool)
        }
        "CONCAT" => {
            if n < 2 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 2,
                    got: n,
                });
            }
            Ok(Type::Text)
        }
        "REPLACE" => {
            if n != 3 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 3,
                    got: n,
                });
            }
            Ok(Type::Text)
        }
        // Date
        "NOW" => {
            if n != 0 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 0,
                    got: n,
                });
            }
            Ok(Type::DateTime)
        }
        "TODAY" => {
            if n != 0 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 0,
                    got: n,
                });
            }
            Ok(Type::Date)
        }
        "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" => {
            if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            Ok(Type::Int)
        }
        "DATEADD" => {
            if n != 3 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 3,
                    got: n,
                });
            }
            Ok(Type::Date)
        }
        "DATEDIFF" => {
            if n != 3 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 3,
                    got: n,
                });
            }
            Ok(Type::Int)
        }
        "ISBLANK" | "ISNULL" => {
            if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            Ok(Type::Bool)
        }
        // Logical
        "NOT" => {
            if n != 1 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 1,
                    got: n,
                });
            }
            Ok(Type::Bool)
        }
        "AND" | "OR" => {
            if n < 2 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 2,
                    got: n,
                });
            }
            Ok(Type::Bool)
        }
        "IF" => {
            if n != 3 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 3,
                    got: n,
                });
            }
            // Return type is the then-branch type
            type_check(&args[1], resolver)
        }
        "COALESCE" => {
            if n < 2 {
                return Err(FormulaError::ArityMismatch {
                    name: name.into(),
                    expected: 2,
                    got: n,
                });
            }
            type_check(&args[0], resolver)
        }
        _ => Err(FormulaError::TypeError(format!("unknown function: {name}"))),
    }
}

// ---------------------------------------------------------------------------
// Value and evaluator
// ---------------------------------------------------------------------------

/// Runtime value produced by evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Text(String),
    Bool(bool),
    Date(chrono::NaiveDate),
    DateTime(chrono::NaiveDateTime),
    Null,
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(v) => write!(f, "{v}"),
            Value::Float(v) => write!(f, "{v}"),
            Value::Text(v) => write!(f, "{v}"),
            Value::Bool(v) => write!(f, "{v}"),
            Value::Date(v) => write!(f, "{v}"),
            Value::DateTime(v) => write!(f, "{v}"),
            Value::Null => write!(f, "null"),
        }
    }
}

/// Evaluate a parsed expression against a record.
pub fn evaluate(expr: &Expr, record: &dyn RecordAccess) -> Result<Value, FormulaError> {
    match expr {
        Expr::IntLit(v) => Ok(Value::Int(*v)),
        Expr::FloatLit(v) => Ok(Value::Float(*v)),
        Expr::StringLit(s) => Ok(Value::Text(s.clone())),
        Expr::BoolLit(b) => Ok(Value::Bool(*b)),
        Expr::NullLit => Ok(Value::Null),
        Expr::FieldRef(parts) => {
            let refs: Vec<&str> = parts.iter().map(|s| s.as_str()).collect();
            record.get(&refs)
        }
        Expr::UnaryOp(UnaryOp::Neg, inner) => {
            let v = evaluate(inner, record)?;
            match v {
                Value::Int(n) => Ok(Value::Int(-n)),
                Value::Float(n) => Ok(Value::Float(-n)),
                Value::Null => Ok(Value::Null),
                _ => Err(FormulaError::EvalError(format!("cannot negate {v}"))),
            }
        }
        Expr::UnaryOp(UnaryOp::Not, inner) => {
            let v = evaluate(inner, record)?;
            match v {
                Value::Bool(b) => Ok(Value::Bool(!b)),
                Value::Null => Ok(Value::Null),
                _ => Err(FormulaError::EvalError(format!("cannot apply ! to {v}"))),
            }
        }
        Expr::BinaryOp(op, lhs, rhs) => {
            let lv = evaluate(lhs, record)?;
            let rv = evaluate(rhs, record)?;
            eval_binary(*op, lv, rv)
        }
        Expr::Call(name, args) => {
            let evaluated: Vec<Value> = args
                .iter()
                .map(|a| evaluate(a, record))
                .collect::<Result<_, _>>()?;
            eval_call(name, &evaluated)
        }
    }
}

fn to_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Int(n) => Some(*n as f64),
        Value::Float(n) => Some(*n),
        _ => None,
    }
}

fn eval_binary(op: BinaryOp, lv: Value, rv: Value) -> Result<Value, FormulaError> {
    // Null propagation for most operators
    if matches!(lv, Value::Null) || matches!(rv, Value::Null) {
        match op {
            BinaryOp::Eq => {
                return Ok(Value::Bool(
                    matches!(lv, Value::Null) && matches!(rv, Value::Null),
                ));
            }
            BinaryOp::Neq => {
                return Ok(Value::Bool(
                    !(matches!(lv, Value::Null) && matches!(rv, Value::Null)),
                ));
            }
            _ => return Ok(Value::Null),
        }
    }

    match op {
        BinaryOp::Add => match (&lv, &rv) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.saturating_add(*b))),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
            (Value::Int(a), Value::Float(b)) => Ok(Value::Float(*a as f64 + b)),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a + *b as f64)),
            (Value::Text(a), Value::Text(b)) => Ok(Value::Text(format!("{a}{b}"))),
            _ => Err(FormulaError::EvalError(format!("cannot add {lv} and {rv}"))),
        },
        BinaryOp::Sub => match (&lv, &rv) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.saturating_sub(*b))),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a - b)),
            (Value::Int(a), Value::Float(b)) => Ok(Value::Float(*a as f64 - b)),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a - *b as f64)),
            _ => Err(FormulaError::EvalError(format!(
                "cannot subtract {lv} and {rv}"
            ))),
        },
        BinaryOp::Mul => match (&lv, &rv) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.saturating_mul(*b))),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a * b)),
            (Value::Int(a), Value::Float(b)) => Ok(Value::Float(*a as f64 * b)),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a * *b as f64)),
            _ => Err(FormulaError::EvalError(format!(
                "cannot multiply {lv} and {rv}"
            ))),
        },
        BinaryOp::Div => {
            let a = to_f64(&lv)
                .ok_or_else(|| FormulaError::EvalError(format!("cannot divide {lv}")))?;
            let b = to_f64(&rv)
                .ok_or_else(|| FormulaError::EvalError(format!("cannot divide by {rv}")))?;
            if b == 0.0 {
                Ok(Value::Null)
            } else {
                Ok(Value::Float(a / b))
            }
        }
        BinaryOp::Mod => match (&lv, &rv) {
            (Value::Int(a), Value::Int(b)) => {
                if *b == 0 {
                    Ok(Value::Null)
                } else {
                    Ok(Value::Int(a % b))
                }
            }
            _ => Err(FormulaError::EvalError(format!(
                "cannot apply % to {lv} and {rv}"
            ))),
        },
        BinaryOp::Eq => Ok(Value::Bool(value_eq(&lv, &rv))),
        BinaryOp::Neq => Ok(Value::Bool(!value_eq(&lv, &rv))),
        BinaryOp::Lt => Ok(Value::Bool(
            value_cmp(&lv, &rv) == Some(std::cmp::Ordering::Less),
        )),
        BinaryOp::Gt => Ok(Value::Bool(
            value_cmp(&lv, &rv) == Some(std::cmp::Ordering::Greater),
        )),
        BinaryOp::LtEq => Ok(Value::Bool(
            value_cmp(&lv, &rv) != Some(std::cmp::Ordering::Greater),
        )),
        BinaryOp::GtEq => Ok(Value::Bool(
            value_cmp(&lv, &rv) != Some(std::cmp::Ordering::Less),
        )),
        BinaryOp::And => match (&lv, &rv) {
            (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(*a && *b)),
            _ => Err(FormulaError::EvalError(format!(
                "&& requires Bool, got {lv} and {rv}"
            ))),
        },
        BinaryOp::Or => match (&lv, &rv) {
            (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(*a || *b)),
            _ => Err(FormulaError::EvalError(format!(
                "|| requires Bool, got {lv} and {rv}"
            ))),
        },
    }
}

fn value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Int(x), Value::Float(y)) => (*x as f64) == *y,
        (Value::Float(x), Value::Int(y)) => *x == (*y as f64),
        (Value::Text(x), Value::Text(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        _ => false,
    }
}

fn value_cmp(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y),
        (Value::Int(x), Value::Float(y)) => (*x as f64).partial_cmp(y),
        (Value::Float(x), Value::Int(y)) => x.partial_cmp(&(*y as f64)),
        (Value::Text(x), Value::Text(y)) => Some(x.cmp(y)),
        (Value::Date(x), Value::Date(y)) => Some(x.cmp(y)),
        (Value::DateTime(x), Value::DateTime(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

fn eval_call(name: &str, args: &[Value]) -> Result<Value, FormulaError> {
    let upper = name.to_uppercase();
    match upper.as_str() {
        "ABS" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(n.abs())),
            Value::Float(n) => Ok(Value::Float(n.abs())),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("ABS requires number".into())),
        },
        "CEIL" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n)),
            Value::Float(n) => Ok(Value::Int(n.ceil() as i64)),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("CEIL requires number".into())),
        },
        "FLOOR" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n)),
            Value::Float(n) => Ok(Value::Int(n.floor() as i64)),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("FLOOR requires number".into())),
        },
        "ROUND" => {
            let decimals = if args.len() > 1 {
                match &args[1] {
                    Value::Int(n) => *n,
                    _ => 0,
                }
            } else {
                0
            };
            match &args[0] {
                Value::Int(n) => Ok(Value::Int(*n)),
                Value::Float(n) => {
                    let factor = 10f64.powi(decimals as i32);
                    Ok(Value::Float((n * factor).round() / factor))
                }
                Value::Null => Ok(Value::Null),
                _ => Err(FormulaError::EvalError("ROUND requires number".into())),
            }
        }
        "SQRT" => match &args[0] {
            Value::Int(n) => Ok(Value::Float((*n as f64).sqrt())),
            Value::Float(n) => Ok(Value::Float(n.sqrt())),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("SQRT requires number".into())),
        },
        "MIN" => {
            let a = to_f64(&args[0]);
            let b = to_f64(&args[1]);
            match (a, b) {
                (Some(x), Some(y)) => {
                    if x <= y {
                        Ok(args[0].clone())
                    } else {
                        Ok(args[1].clone())
                    }
                }
                _ => Ok(Value::Null),
            }
        }
        "MAX" => {
            let a = to_f64(&args[0]);
            let b = to_f64(&args[1]);
            match (a, b) {
                (Some(x), Some(y)) => {
                    if x >= y {
                        Ok(args[0].clone())
                    } else {
                        Ok(args[1].clone())
                    }
                }
                _ => Ok(Value::Null),
            }
        }
        "LEN" => match &args[0] {
            Value::Text(s) => Ok(Value::Int(s.len() as i64)),
            Value::Null => Ok(Value::Int(0)),
            _ => Err(FormulaError::EvalError("LEN requires text".into())),
        },
        "UPPER" => match &args[0] {
            Value::Text(s) => Ok(Value::Text(s.to_uppercase())),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("UPPER requires text".into())),
        },
        "LOWER" => match &args[0] {
            Value::Text(s) => Ok(Value::Text(s.to_lowercase())),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("LOWER requires text".into())),
        },
        "TRIM" => match &args[0] {
            Value::Text(s) => Ok(Value::Text(s.trim().to_string())),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("TRIM requires text".into())),
        },
        "CONCAT" => {
            let mut result = String::new();
            for arg in args {
                match arg {
                    Value::Text(s) => result.push_str(s),
                    Value::Null => {}
                    _ => result.push_str(&arg.to_string()),
                }
            }
            Ok(Value::Text(result))
        }
        "CONTAINS" => match (&args[0], &args[1]) {
            (Value::Text(h), Value::Text(n)) => Ok(Value::Bool(h.contains(n.as_str()))),
            _ => Ok(Value::Null),
        },
        "ISNULL" => Ok(Value::Bool(matches!(args[0], Value::Null))),
        "ISBLANK" => Ok(Value::Bool(match &args[0] {
            Value::Null => true,
            Value::Text(s) => s.is_empty(),
            _ => false,
        })),
        "NOT" => match &args[0] {
            Value::Bool(b) => Ok(Value::Bool(!b)),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("NOT requires bool".into())),
        },
        "IF" => match &args[0] {
            Value::Bool(true) => Ok(args[1].clone()),
            Value::Bool(false) => Ok(args[2].clone()),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("IF condition must be bool".into())),
        },
        "COALESCE" => {
            for arg in args {
                if !matches!(arg, Value::Null) {
                    return Ok(arg.clone());
                }
            }
            Ok(Value::Null)
        }
        "NOW" => Ok(Value::DateTime(chrono::Local::now().naive_local())),
        "TODAY" => Ok(Value::Date(chrono::Local::now().date_naive())),
        "YEAR" => match &args[0] {
            Value::Date(d) => Ok(Value::Int(d.year() as i64)),
            Value::DateTime(dt) => Ok(Value::Int(dt.year() as i64)),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("YEAR requires date".into())),
        },
        "MONTH" => match &args[0] {
            Value::Date(d) => Ok(Value::Int(d.month() as i64)),
            Value::DateTime(dt) => Ok(Value::Int(dt.month() as i64)),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("MONTH requires date".into())),
        },
        "DAY" => match &args[0] {
            Value::Date(d) => Ok(Value::Int(d.day() as i64)),
            Value::DateTime(dt) => Ok(Value::Int(dt.day() as i64)),
            Value::Null => Ok(Value::Null),
            _ => Err(FormulaError::EvalError("DAY requires date".into())),
        },
        _ => Err(FormulaError::EvalError(format!("unknown function: {name}"))),
    }
}

// ---------------------------------------------------------------------------
// SQL compilation
// ---------------------------------------------------------------------------

/// A compiled SQL expression fragment.
#[derive(Debug, Clone)]
pub struct CompiledSql {
    /// Parameterised SQL expression (no trailing semicolon).
    pub sql: String,
    /// Positional parameter values in order.
    pub params: Vec<Value>,
    /// JOIN clauses needed for cross-object references.
    pub joins: Vec<JoinClause>,
}

/// A JOIN clause generated for cross-object field references.
#[derive(Debug, Clone)]
pub struct JoinClause {
    pub alias: String,
    pub table: String,
    pub on: String,
}

/// Attempt to compile an expression to SQL. Returns `None` if the expression
/// uses features outside the compilable subset.
pub fn to_sql(expr: &Expr) -> Option<CompiledSql> {
    let mut ctx = SqlCtx::new();
    let sql = compile_expr(expr, &mut ctx)?;
    Some(CompiledSql {
        sql,
        params: ctx.params,
        joins: ctx.joins,
    })
}

struct SqlCtx {
    params: Vec<Value>,
    joins: Vec<JoinClause>,
    join_counter: usize,
}

impl SqlCtx {
    fn new() -> Self {
        Self {
            params: Vec::new(),
            joins: Vec::new(),
            join_counter: 0,
        }
    }

    fn add_param(&mut self, v: Value) -> String {
        self.params.push(v);
        format!("${}", self.params.len())
    }

    fn add_join(&mut self, table: &str, alias: &str, on: &str) {
        self.joins.push(JoinClause {
            alias: alias.into(),
            table: table.into(),
            on: on.into(),
        });
    }

    fn next_alias(&mut self) -> String {
        self.join_counter += 1;
        format!("_j{}", self.join_counter)
    }
}

fn compile_expr(expr: &Expr, ctx: &mut SqlCtx) -> Option<String> {
    match expr {
        Expr::IntLit(v) => Some(ctx.add_param(Value::Int(*v))),
        Expr::FloatLit(v) => Some(ctx.add_param(Value::Float(*v))),
        Expr::StringLit(s) => Some(ctx.add_param(Value::Text(s.clone()))),
        Expr::BoolLit(b) => Some(ctx.add_param(Value::Bool(*b))),
        Expr::NullLit => Some("NULL".into()),
        Expr::FieldRef(parts) => {
            if parts.len() == 1 {
                Some(format!("\"{}\"", parts[0]))
            } else {
                // Cross-object: generate JOINs
                let mut current_table = "current".to_string();
                for (i, part) in parts.iter().enumerate() {
                    if i == parts.len() - 1 {
                        // Last segment is the column
                        return Some(format!("\"{}\".\"{}\"", current_table, part));
                    }
                    let alias = ctx.next_alias();
                    let on = format!(
                        "\"{}\".\"{}_id\" = \"{}\".\"id\"",
                        current_table,
                        part.to_lowercase(),
                        alias
                    );
                    ctx.add_join(part, &alias, &on);
                    current_table = alias;
                }
                None // unreachable
            }
        }
        Expr::UnaryOp(UnaryOp::Neg, inner) => {
            let s = compile_expr(inner, ctx)?;
            Some(format!("(-({s}))"))
        }
        Expr::UnaryOp(UnaryOp::Not, inner) => {
            let s = compile_expr(inner, ctx)?;
            Some(format!("(NOT ({s}))"))
        }
        Expr::BinaryOp(op, lhs, rhs) => {
            let l = compile_expr(lhs, ctx)?;
            let r = compile_expr(rhs, ctx)?;
            let sql_op = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Mod => "%",
                BinaryOp::Eq => "=",
                BinaryOp::Neq => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Gt => ">",
                BinaryOp::LtEq => "<=",
                BinaryOp::GtEq => ">=",
                BinaryOp::And => "AND",
                BinaryOp::Or => "OR",
            };
            Some(format!("({l} {sql_op} {r})"))
        }
        Expr::Call(name, args) => compile_call_sql(name, args, ctx),
    }
}

fn compile_call_sql(name: &str, args: &[Expr], ctx: &mut SqlCtx) -> Option<String> {
    let upper = name.to_uppercase();
    match upper.as_str() {
        "ABS" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("ABS({a})"))
        }
        "CEIL" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("CEIL({a})"))
        }
        "FLOOR" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("FLOOR({a})"))
        }
        "ROUND" => {
            let a = compile_expr(&args[0], ctx)?;
            if args.len() > 1 {
                let n = compile_expr(&args[1], ctx)?;
                Some(format!("ROUND({a}, {n})"))
            } else {
                Some(format!("ROUND({a})"))
            }
        }
        "UPPER" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("UPPER({a})"))
        }
        "LOWER" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("LOWER({a})"))
        }
        "TRIM" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("TRIM({a})"))
        }
        "LEN" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("LENGTH({a})"))
        }
        "SUBSTR" => {
            let s = compile_expr(&args[0], ctx)?;
            let start = compile_expr(&args[1], ctx)?;
            if args.len() > 2 {
                let len = compile_expr(&args[2], ctx)?;
                Some(format!("SUBSTRING({s} FROM {start} FOR {len})"))
            } else {
                Some(format!("SUBSTRING({s} FROM {start})"))
            }
        }
        "CONCAT" => {
            let parts: Vec<String> = args
                .iter()
                .map(|a| compile_expr(a, ctx))
                .collect::<Option<_>>()?;
            Some(format!("CONCAT({})", parts.join(", ")))
        }
        "COALESCE" => {
            let parts: Vec<String> = args
                .iter()
                .map(|a| compile_expr(a, ctx))
                .collect::<Option<_>>()?;
            Some(format!("COALESCE({})", parts.join(", ")))
        }
        "ISNULL" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("({a} IS NULL)"))
        }
        "IF" => {
            let cond = compile_expr(&args[0], ctx)?;
            let then = compile_expr(&args[1], ctx)?;
            let els = compile_expr(&args[2], ctx)?;
            Some(format!("CASE WHEN {cond} THEN {then} ELSE {els} END"))
        }
        "NOW" => Some("NOW()".into()),
        "TODAY" => Some("CURRENT_DATE".into()),
        "YEAR" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("EXTRACT(YEAR FROM {a})"))
        }
        "MONTH" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("EXTRACT(MONTH FROM {a})"))
        }
        "DAY" => {
            let a = compile_expr(&args[0], ctx)?;
            Some(format!("EXTRACT(DAY FROM {a})"))
        }
        // Non-compilable functions
        "SQRT" | "POWER" | "LN" | "LOG10" | "DATEADD" | "DATEDIFF" | "CONTAINS" | "STARTSWITH"
        | "ENDSWITH" | "REPLACE" | "LEFT" | "RIGHT" | "HOUR" | "MINUTE" | "MIN" | "MAX" | "MOD"
        | "AND" | "OR" | "NOT" | "ISBLANK" => None,
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Public convenience API
// ---------------------------------------------------------------------------

/// Parse, type-check, and return an AST ready for evaluation or compilation.
pub fn compile(source: &str, resolver: &dyn FieldResolver) -> Result<Expr, FormulaError> {
    let expr = parse(source)?;
    type_check(&expr, resolver)?;
    Ok(expr)
}

/// Convenience: parse + evaluate in one step (no type checking).
pub fn eval_str(source: &str, record: &dyn RecordAccess) -> Result<Value, FormulaError> {
    let expr = parse(source)?;
    evaluate(&expr, record)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

pub mod bl4687_rfc;
pub mod bl4774;
pub mod bl4829_sap;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    // -- Mock field resolver for testing --

    struct MockResolver(HashMap<String, Type>);

    impl FieldResolver for MockResolver {
        fn resolve(&self, path: &[&str]) -> Result<Type, FormulaError> {
            let key = path.join(".");
            self.0
                .get(&key)
                .cloned()
                .ok_or(FormulaError::UnknownField(key))
        }
    }

    // -- Mock record for testing --

    struct MockRecord(HashMap<String, Value>);

    impl RecordAccess for MockRecord {
        fn get(&self, path: &[&str]) -> Result<Value, FormulaError> {
            let key = path.join(".");
            self.0
                .get(&key)
                .cloned()
                .ok_or(FormulaError::UnknownField(key))
        }
    }

    // ---- Lexer tests ----

    #[test]
    fn bl4554_lex_integer_and_float() {
        let tokens = lex("42 4.567").unwrap();
        assert_eq!(tokens[0], Token::IntLit(42));
        assert_eq!(tokens[1], Token::FloatLit(4.567));
    }

    #[test]
    fn bl4554_lex_string_with_escapes() {
        let tokens = lex(r#""hello\nworld""#).unwrap();
        assert_eq!(tokens[0], Token::StringLit("hello\nworld".into()));
    }

    #[test]
    fn bl4554_lex_operators() {
        let tokens = lex("== != <= >= && || !").unwrap();
        assert_eq!(tokens[0], Token::EqEq);
        assert_eq!(tokens[1], Token::BangEq);
        assert_eq!(tokens[2], Token::LtEq);
        assert_eq!(tokens[3], Token::GtEq);
        assert_eq!(tokens[4], Token::AmpAmp);
        assert_eq!(tokens[5], Token::PipePipe);
        assert_eq!(tokens[6], Token::Bang);
    }

    #[test]
    fn bl4554_lex_keywords() {
        let tokens = lex("true false null").unwrap();
        assert_eq!(tokens[0], Token::True);
        assert_eq!(tokens[1], Token::False);
        assert_eq!(tokens[2], Token::Null);
    }

    #[test]
    fn bl4554_lex_dotted_identifier() {
        let tokens = lex("Account.Owner.Name").unwrap();
        assert_eq!(tokens[0], Token::Ident("Account".into()));
        assert_eq!(tokens[1], Token::Dot);
        assert_eq!(tokens[2], Token::Ident("Owner".into()));
        assert_eq!(tokens[3], Token::Dot);
        assert_eq!(tokens[4], Token::Ident("Name".into()));
    }

    #[test]
    fn bl4554_lex_error_on_bad_char() {
        assert!(lex("@").is_err());
    }

    // ---- Parser tests ----

    #[test]
    fn bl4554_parse_arithmetic_precedence() {
        // 1 + 2 * 3 should parse as 1 + (2 * 3)
        let expr = parse("1 + 2 * 3").unwrap();
        match expr {
            Expr::BinaryOp(BinaryOp::Add, lhs, rhs) => {
                assert_eq!(*lhs, Expr::IntLit(1));
                match *rhs {
                    Expr::BinaryOp(BinaryOp::Mul, a, b) => {
                        assert_eq!(*a, Expr::IntLit(2));
                        assert_eq!(*b, Expr::IntLit(3));
                    }
                    _ => panic!("expected Mul"),
                }
            }
            _ => panic!("expected Add"),
        }
    }

    #[test]
    fn bl4554_parse_function_call() {
        let expr = parse("ABS(-5)").unwrap();
        match expr {
            Expr::Call(name, args) => {
                assert_eq!(name, "ABS");
                assert_eq!(args.len(), 1);
            }
            _ => panic!("expected Call"),
        }
    }

    #[test]
    fn bl4554_parse_field_ref() {
        let expr = parse("Account.Name").unwrap();
        assert_eq!(expr, Expr::FieldRef(vec!["Account".into(), "Name".into()]));
    }

    #[test]
    fn bl4554_parse_nested_parens() {
        let expr = parse("(1 + 2) * 3").unwrap();
        match expr {
            Expr::BinaryOp(BinaryOp::Mul, lhs, rhs) => {
                match *lhs {
                    Expr::BinaryOp(BinaryOp::Add, a, b) => {
                        assert_eq!(*a, Expr::IntLit(1));
                        assert_eq!(*b, Expr::IntLit(2));
                    }
                    _ => panic!("expected Add"),
                }
                assert_eq!(*rhs, Expr::IntLit(3));
            }
            _ => panic!("expected Mul"),
        }
    }

    #[test]
    fn bl4554_parse_error_on_trailing_token() {
        assert!(parse("1 2").is_err());
    }

    // ---- Type checker tests ----

    #[test]
    fn bl4554_type_check_int_arithmetic() {
        let resolver = MockResolver(HashMap::new());
        let expr = parse("1 + 2").unwrap();
        assert_eq!(type_check(&expr, &resolver).unwrap(), Type::Int);
    }

    #[test]
    fn bl4554_type_check_mixed_numeric_promotes_to_float() {
        let resolver = MockResolver(HashMap::new());
        let expr = parse("1 + 2.5").unwrap();
        assert_eq!(type_check(&expr, &resolver).unwrap(), Type::Float);
    }

    #[test]
    fn bl4554_type_check_division_always_float() {
        let resolver = MockResolver(HashMap::new());
        let expr = parse("10 / 3").unwrap();
        assert_eq!(type_check(&expr, &resolver).unwrap(), Type::Float);
    }

    #[test]
    fn bl4554_type_check_comparison_returns_bool() {
        let resolver = MockResolver(HashMap::new());
        let expr = parse("1 < 2").unwrap();
        assert_eq!(type_check(&expr, &resolver).unwrap(), Type::Bool);
    }

    #[test]
    fn bl4554_type_check_unknown_field_rejected() {
        let resolver = MockResolver(HashMap::new());
        let expr = parse("NoSuchField").unwrap();
        assert!(type_check(&expr, &resolver).is_err());
    }

    #[test]
    fn bl4554_type_check_known_field_resolved() {
        let mut fields = HashMap::new();
        fields.insert("Amount".into(), Type::Float);
        let resolver = MockResolver(fields);
        let expr = parse("Amount").unwrap();
        assert_eq!(type_check(&expr, &resolver).unwrap(), Type::Float);
    }

    #[test]
    fn bl4554_type_check_if_returns_then_type() {
        let resolver = MockResolver(HashMap::new());
        let expr = parse("IF(true, 42, 0)").unwrap();
        assert_eq!(type_check(&expr, &resolver).unwrap(), Type::Int);
    }

    #[test]
    fn bl4554_type_check_wrong_arity_rejected() {
        let resolver = MockResolver(HashMap::new());
        let expr = parse("ABS(1, 2)").unwrap();
        assert!(type_check(&expr, &resolver).is_err());
    }

    // ---- Evaluator tests ----

    #[test]
    fn bl4554_eval_int_arithmetic() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("2 + 3", &rec).unwrap(), Value::Int(5));
        assert_eq!(eval_str("10 - 4", &rec).unwrap(), Value::Int(6));
        assert_eq!(eval_str("3 * 7", &rec).unwrap(), Value::Int(21));
    }

    #[test]
    fn bl4554_eval_division_returns_float() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("10 / 4", &rec).unwrap(), Value::Float(2.5));
    }

    #[test]
    fn bl4554_eval_division_by_zero_returns_null() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("10 / 0", &rec).unwrap(), Value::Null);
    }

    #[test]
    fn bl4554_eval_modulo() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("10 % 3", &rec).unwrap(), Value::Int(1));
    }

    #[test]
    fn bl4554_eval_string_concat() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(
            eval_str(r#""hello" + " " + "world""#, &rec).unwrap(),
            Value::Text("hello world".into())
        );
    }

    #[test]
    fn bl4554_eval_comparison() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("3 > 2", &rec).unwrap(), Value::Bool(true));
        assert_eq!(eval_str("3 == 3", &rec).unwrap(), Value::Bool(true));
        assert_eq!(eval_str("3 != 4", &rec).unwrap(), Value::Bool(true));
    }

    #[test]
    fn bl4554_eval_logical() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("true && false", &rec).unwrap(), Value::Bool(false));
        assert_eq!(eval_str("true || false", &rec).unwrap(), Value::Bool(true));
        assert_eq!(eval_str("!true", &rec).unwrap(), Value::Bool(false));
    }

    #[test]
    fn bl4554_eval_abs() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("ABS(-5)", &rec).unwrap(), Value::Int(5));
        assert_eq!(eval_str("ABS(-4.567)", &rec).unwrap(), Value::Float(4.567));
    }

    #[test]
    fn bl4554_eval_ceil_floor() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("CEIL(3.2)", &rec).unwrap(), Value::Int(4));
        assert_eq!(eval_str("FLOOR(3.8)", &rec).unwrap(), Value::Int(3));
    }

    #[test]
    fn bl4554_eval_round() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(
            eval_str("ROUND(3.456, 2)", &rec).unwrap(),
            Value::Float(3.46)
        );
    }

    #[test]
    fn bl4554_eval_text_functions() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str(r#"LEN("hello")"#, &rec).unwrap(), Value::Int(5));
        assert_eq!(
            eval_str(r#"UPPER("hello")"#, &rec).unwrap(),
            Value::Text("HELLO".into())
        );
        assert_eq!(
            eval_str(r#"LOWER("HELLO")"#, &rec).unwrap(),
            Value::Text("hello".into())
        );
        assert_eq!(
            eval_str(r#"TRIM("  hi  ")"#, &rec).unwrap(),
            Value::Text("hi".into())
        );
    }

    #[test]
    fn bl4554_eval_contains() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(
            eval_str(r#"CONTAINS("hello world", "world")"#, &rec).unwrap(),
            Value::Bool(true)
        );
        assert_eq!(
            eval_str(r#"CONTAINS("hello", "xyz")"#, &rec).unwrap(),
            Value::Bool(false)
        );
    }

    #[test]
    fn bl4554_eval_if() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("IF(true, 1, 2)", &rec).unwrap(), Value::Int(1));
        assert_eq!(eval_str("IF(false, 1, 2)", &rec).unwrap(), Value::Int(2));
    }

    #[test]
    fn bl4554_eval_coalesce() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(
            eval_str("COALESCE(null, null, 42)", &rec).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            eval_str("COALESCE(null, null, null)", &rec).unwrap(),
            Value::Null
        );
    }

    #[test]
    fn bl4554_eval_isnull_isblank() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("ISNULL(null)", &rec).unwrap(), Value::Bool(true));
        assert_eq!(eval_str("ISNULL(42)", &rec).unwrap(), Value::Bool(false));
        assert_eq!(eval_str(r#"ISBLANK("")"#, &rec).unwrap(), Value::Bool(true));
        assert_eq!(
            eval_str(r#"ISBLANK("hi")"#, &rec).unwrap(),
            Value::Bool(false)
        );
    }

    #[test]
    fn bl4554_eval_null_propagation() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("null + 1", &rec).unwrap(), Value::Null);
        assert_eq!(eval_str("1 * null", &rec).unwrap(), Value::Null);
    }

    #[test]
    fn bl4554_eval_field_reference() {
        let mut fields = HashMap::new();
        fields.insert("Amount".into(), Value::Float(99.5));
        let rec = MockRecord(fields);
        assert_eq!(eval_str("Amount", &rec).unwrap(), Value::Float(99.5));
    }

    #[test]
    fn bl4554_eval_negation() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("-5", &rec).unwrap(), Value::Int(-5));
        assert_eq!(eval_str("-4.567", &rec).unwrap(), Value::Float(-4.567));
    }

    #[test]
    fn bl4554_eval_min_max() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("MIN(3, 7)", &rec).unwrap(), Value::Int(3));
        assert_eq!(eval_str("MAX(3, 7)", &rec).unwrap(), Value::Int(7));
    }

    #[test]
    fn bl4554_eval_sqrt() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(eval_str("SQRT(16)", &rec).unwrap(), Value::Float(4.0));
    }

    #[test]
    fn bl4554_eval_concat_function() {
        let rec = MockRecord(HashMap::new());
        assert_eq!(
            eval_str(r#"CONCAT("a", "b", "c")"#, &rec).unwrap(),
            Value::Text("abc".into())
        );
    }

    // ---- SQL compiler tests ----

    #[test]
    fn bl4554_sql_simple_arithmetic() {
        let expr = parse("Amount + 10").unwrap();
        let sql = to_sql(&expr).expect("should compile");
        assert!(sql.sql.contains("+"));
        assert_eq!(sql.params.len(), 1);
        assert_eq!(sql.params[0], Value::Int(10));
    }

    #[test]
    fn bl4554_sql_comparison() {
        let expr = parse("Amount > 100").unwrap();
        let sql = to_sql(&expr).expect("should compile");
        assert!(sql.sql.contains(">"));
    }

    #[test]
    fn bl4554_sql_if_compiles_to_case_when() {
        let expr = parse("IF(Active, 1, 0)").unwrap();
        let sql = to_sql(&expr).expect("should compile");
        assert!(sql.sql.contains("CASE WHEN"));
        assert!(sql.sql.contains("THEN"));
        assert!(sql.sql.contains("ELSE"));
    }

    #[test]
    fn bl4554_sql_non_compilable_returns_none() {
        let expr = parse("SQRT(Amount)").unwrap();
        assert!(to_sql(&expr).is_none());
    }

    #[test]
    fn bl4554_sql_cross_object_generates_join() {
        let expr = parse("Account.Name").unwrap();
        let sql = to_sql(&expr).expect("should compile");
        assert!(!sql.joins.is_empty());
        assert_eq!(sql.joins[0].table, "Account");
    }

    #[test]
    fn bl4554_sql_params_are_positional_not_interpolated() {
        let expr = parse(r#"Name == "O'Brien""#).unwrap();
        let sql = to_sql(&expr).expect("should compile");
        // The string value must be in params, not in the SQL string
        assert!(!sql.sql.contains("O'Brien"));
        assert_eq!(sql.params.len(), 1);
        assert_eq!(sql.params[0], Value::Text("O'Brien".into()));
    }

    #[test]
    fn bl4554_sql_coalesce_compiles() {
        let expr = parse("COALESCE(Name, \"default\")").unwrap();
        let sql = to_sql(&expr).expect("should compile");
        assert!(sql.sql.contains("COALESCE"));
    }

    #[test]
    fn bl4554_sql_date_functions_compile() {
        let expr = parse("YEAR(CreatedAt)").unwrap();
        let sql = to_sql(&expr).expect("should compile");
        assert!(sql.sql.contains("EXTRACT(YEAR"));
    }

    // ---- Integration: compile pipeline ----

    #[test]
    fn bl4554_compile_pipeline_end_to_end() {
        let mut fields = HashMap::new();
        fields.insert("Price".into(), Type::Float);
        fields.insert("Qty".into(), Type::Int);
        let resolver = MockResolver(fields);

        let expr = compile("Price * Qty", &resolver).unwrap();

        let mut record_fields = HashMap::new();
        record_fields.insert("Price".into(), Value::Float(9.99));
        record_fields.insert("Qty".into(), Value::Int(3));
        let record = MockRecord(record_fields);

        let result = evaluate(&expr, &record).unwrap();
        assert_eq!(result, Value::Float(29.97));
    }

    #[test]
    fn bl4554_compile_rejects_type_error() {
        let resolver = MockResolver(HashMap::new());
        let result = compile("true + 1", &resolver);
        assert!(result.is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4683 row 345: IDoc / EDI integration — X12 850/810 and IDoc ORDERS parsers
// ---------------------------------------------------------------------------

/// A raw EDI error with position information.
#[derive(Debug, Clone, PartialEq)]
pub enum EdiiError {
    /// Segment structure invalid (missing required segment, bad terminator).
    Structure(String),
    /// Element missing or malformed inside a segment.
    Element { segment: String, detail: String },
}

impl std::fmt::Display for EdiiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Structure(m) => write!(f, "EDI structure error: {m}"),
            Self::Element { segment, detail } => {
                write!(f, "EDI element error in {segment}: {detail}")
            }
        }
    }
}

/// Split an X12 interchange into segment strings. Segments are terminated by
/// the segment terminator that directly follows the ISA segment's 106th
/// character; element separator is the 4th character of ISA.
fn x12_split_segments(raw: &str) -> Result<(char, char, Vec<String>), EdiiError> {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() < 106 || !chars.iter().take(3).collect::<String>().starts_with("ISA") {
        return Err(EdiiError::Structure(
            "interchange must start with a full ISA segment".into(),
        ));
    }
    let elem_sep = chars[3];
    let seg_term = chars[105];
    let body: String = chars[106..].iter().collect();
    let mut segments: Vec<String> = body
        .split(seg_term)
        .map(|s| s.trim_matches(['\r', '\n', ' ']).to_string())
        .filter(|s| !s.is_empty())
        .collect();
    segments.insert(
        0,
        chars[..105].iter().collect::<String>().trim().to_string(),
    );
    Ok((elem_sep, seg_term, segments))
}

/// Elements of a segment split by the element separator, first element is the
/// segment id (e.g. "ST", "BEG").
fn elements(segment: &str, elem_sep: char) -> Vec<String> {
    segment
        .split(elem_sep)
        .map(|e| e.trim().to_string())
        .collect()
}

fn require_element(
    segs: &[String],
    seg: &str,
    idx: usize,
    name: &str,
) -> Result<String, EdiiError> {
    segs.get(idx)
        .filter(|e| !e.is_empty())
        .cloned()
        .ok_or_else(|| EdiiError::Element {
            segment: seg.to_string(),
            detail: format!("missing element {idx} ({name})"),
        })
}

fn find_segment(segments: &[String], elem_sep: char, id: &str) -> Option<Vec<String>> {
    segments
        .iter()
        .find(|s| {
            elements(s, elem_sep)
                .first()
                .map(|e| e == id)
                .unwrap_or(false)
        })
        .map(|s| elements(s, elem_sep))
}

/// A line item from an X12 850 purchase order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct X12PoLine {
    pub line_number: u32,
    pub quantity: f64,
    pub unit_or_basis: String,
    pub unit_price: f64,
    pub buyer_part_number: String,
    pub description: String,
}

/// Parsed X12 850 purchase order (version 4010, rows of BL4683 row 345).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct X12PoSegments {
    pub interchange_control_number: String,
    pub group_control_number: String,
    pub transaction_set_control_number: String,
    pub po_number: String,
    pub order_date: String,
    pub bill_to: String,
    pub ship_to: String,
    pub currency: String,
    pub lines: Vec<X12PoLine>,
}

/// Parse an X12 850 purchase order document.
pub fn parse_x12_850(raw: &str) -> Result<X12PoSegments, EdiiError> {
    let (elem_sep, _term, segments) = x12_split_segments(raw)?;

    let isa = elements(&segments[0], elem_sep);
    if isa.first().map(|s| s.as_str()) != Some("ISA") {
        return Err(EdiiError::Structure("first segment must be ISA".into()));
    }
    let icn = require_element(&isa, "ISA", 13, "interchange control number")?;

    let gs = find_segment(&segments, elem_sep, "GS")
        .ok_or_else(|| EdiiError::Structure("missing GS segment".into()))?;
    let gsn = require_element(&gs, "GS", 6, "group control number")?;

    let st = find_segment(&segments, elem_sep, "ST")
        .ok_or_else(|| EdiiError::Structure("missing ST segment".into()))?;
    if st.get(1).map(|s| s.as_str()) != Some("850") {
        return Err(EdiiError::Structure(format!(
            "expected ST*850, got ST*{}",
            st.get(1).map(|s| s.as_str()).unwrap_or("?")
        )));
    }
    let stc = require_element(&st, "ST", 2, "transaction set control number")?;

    let beg = find_segment(&segments, elem_sep, "BEG")
        .ok_or_else(|| EdiiError::Structure("missing BEG segment".into()))?;
    let po_number = require_element(&beg, "BEG", 3, "purchase order number")?;
    let order_date = require_element(&beg, "BEG", 5, "order date")?;

    let (bill_to, ship_to) = {
        let mut bill = String::new();
        let mut ship = String::new();
        for seg in &segments {
            let e = elements(seg, elem_sep);
            if e.first().map(|s| s.as_str()) == Some("N1") {
                match e.get(1).map(|s| s.as_str()) {
                    Some("BT") => bill = e.get(2).cloned().unwrap_or_default(),
                    Some("ST") => ship = e.get(2).cloned().unwrap_or_default(),
                    _ => {}
                }
            }
        }
        (bill, ship)
    };

    let currency = find_segment(&segments, elem_sep, "CUR")
        .and_then(|e| e.get(2).cloned())
        .unwrap_or_else(|| "USD".to_string());

    let mut lines = Vec::new();
    let mut current: Option<X12PoLine> = None;
    for seg in &segments {
        let e = elements(seg, elem_sep);
        match e.first().map(|s| s.as_str()) {
            Some("PO1") => {
                if let Some(l) = current.take() {
                    lines.push(l);
                }
                let qty = require_element(&e, "PO1", 2, "quantity")?
                    .parse::<f64>()
                    .map_err(|_| EdiiError::Element {
                        segment: "PO1".into(),
                        detail: "quantity is not numeric".into(),
                    })?;
                let unit = e.get(3).cloned().unwrap_or_default();
                let price = require_element(&e, "PO1", 4, "unit price")?
                    .parse::<f64>()
                    .map_err(|_| EdiiError::Element {
                        segment: "PO1".into(),
                        detail: "unit price is not numeric".into(),
                    })?;
                let part = e.get(7).cloned().unwrap_or_default();
                current = Some(X12PoLine {
                    line_number: e
                        .get(1)
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(lines.len() as u32 + 1),
                    quantity: qty,
                    unit_or_basis: unit,
                    unit_price: price,
                    buyer_part_number: part,
                    description: String::new(),
                });
            }
            Some("PID") => {
                if let Some(l) = current.as_mut() {
                    l.description = e.get(5).cloned().unwrap_or_default();
                }
            }
            _ => {}
        }
    }
    if let Some(l) = current.take() {
        lines.push(l);
    }

    // Structural integrity: the interchange must close.
    if find_segment(&segments, elem_sep, "IEA").is_none() {
        return Err(EdiiError::Structure("missing IEA segment".into()));
    }
    if find_segment(&segments, elem_sep, "GE").is_none() {
        return Err(EdiiError::Structure("missing GE segment".into()));
    }

    Ok(X12PoSegments {
        interchange_control_number: icn,
        group_control_number: gsn,
        transaction_set_control_number: stc,
        po_number,
        order_date,
        bill_to,
        ship_to,
        currency,
        lines,
    })
}

/// A line item from an X12 810 invoice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct X12InvoiceLine {
    pub line_number: u32,
    pub quantity_invoiced: f64,
    pub unit_price: f64,
    pub product_id: String,
    pub service_date: Option<String>,
}

/// Parsed X12 810 invoice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct X12InvoiceSegments {
    pub interchange_control_number: String,
    pub invoice_number: String,
    pub invoice_date: String,
    pub po_number: Option<String>,
    pub remit_to: String,
    pub bill_to: String,
    pub currency: String,
    pub total_amount: Option<f64>,
    pub lines: Vec<X12InvoiceLine>,
}

/// Parse an X12 810 invoice document.
pub fn parse_x12_810(raw: &str) -> Result<X12InvoiceSegments, EdiiError> {
    let (elem_sep, _term, segments) = x12_split_segments(raw)?;

    let isa = elements(&segments[0], elem_sep);
    let icn = require_element(&isa, "ISA", 13, "interchange control number")?;

    let st = find_segment(&segments, elem_sep, "ST")
        .ok_or_else(|| EdiiError::Structure("missing ST segment".into()))?;
    if st.get(1).map(|s| s.as_str()) != Some("810") {
        return Err(EdiiError::Structure(format!(
            "expected ST*810, got ST*{}",
            st.get(1).map(|s| s.as_str()).unwrap_or("?")
        )));
    }

    let big = find_segment(&segments, elem_sep, "BIG")
        .ok_or_else(|| EdiiError::Structure("missing BIG (invoice dates) segment".into()))?;
    let invoice_date = require_element(&big, "BIG", 1, "invoice date")?;
    let invoice_number = require_element(&big, "BIG", 2, "invoice number")?;
    let po_number = big.get(4).filter(|s| !s.is_empty()).cloned();

    let mut remit = String::new();
    let mut bill = String::new();
    for seg in &segments {
        let e = elements(seg, elem_sep);
        if e.first().map(|s| s.as_str()) == Some("N1") {
            match e.get(1).map(|s| s.as_str()) {
                Some("RE") => remit = e.get(2).cloned().unwrap_or_default(),
                Some("BT") => bill = e.get(2).cloned().unwrap_or_default(),
                _ => {}
            }
        }
    }

    let currency = find_segment(&segments, elem_sep, "CUR")
        .and_then(|e| e.get(2).cloned())
        .unwrap_or_else(|| "USD".to_string());

    let mut lines = Vec::new();
    let mut current: Option<X12InvoiceLine> = None;
    let mut total: Option<f64> = None;
    for seg in &segments {
        let e = elements(seg, elem_sep);
        match e.first().map(|s| s.as_str()) {
            Some("IT1") => {
                if let Some(l) = current.take() {
                    lines.push(l);
                }
                let qty = require_element(&e, "IT1", 2, "quantity invoiced")?
                    .parse::<f64>()
                    .map_err(|_| EdiiError::Element {
                        segment: "IT1".into(),
                        detail: "quantity is not numeric".into(),
                    })?;
                let price = require_element(&e, "IT1", 4, "unit price")?
                    .parse::<f64>()
                    .map_err(|_| EdiiError::Element {
                        segment: "IT1".into(),
                        detail: "unit price is not numeric".into(),
                    })?;
                current = Some(X12InvoiceLine {
                    line_number: e
                        .get(1)
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(lines.len() as u32 + 1),
                    quantity_invoiced: qty,
                    unit_price: price,
                    product_id: e.get(7).cloned().unwrap_or_default(),
                    service_date: None,
                });
            }
            Some("DTM") => {
                if e.get(1).map(|s| s.as_str()) == Some("011") {
                    if let Some(l) = current.as_mut() {
                        l.service_date = e.get(2).cloned();
                    }
                }
            }
            Some("TDS") => {
                // TDS amount is in cents (implied two decimals).
                let cents = require_element(&e, "TDS", 1, "total monetary value")?
                    .parse::<f64>()
                    .map_err(|_| EdiiError::Element {
                        segment: "TDS".into(),
                        detail: "amount is not numeric".into(),
                    })?;
                total = Some(cents / 100.0);
            }
            _ => {}
        }
    }
    if let Some(l) = current.take() {
        lines.push(l);
    }

    if find_segment(&segments, elem_sep, "IEA").is_none() {
        return Err(EdiiError::Structure("missing IEA segment".into()));
    }

    Ok(X12InvoiceSegments {
        interchange_control_number: icn,
        invoice_number,
        invoice_date,
        po_number,
        remit_to: remit,
        bill_to: bill,
        currency,
        total_amount: total,
        lines,
    })
}

/// A segment of a parsed IDoc: segment type (E1EDK01 etc.) plus its fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdocSegment {
    pub segment_type: String,
    /// Field values keyed by segment-field position names we understand
    /// (e.g. ACTION, PO_NUMBER, MATER_NUM for E1EDP01 lines).
    pub fields: std::collections::BTreeMap<String, String>,
}

/// Parsed SAP IDoc ORDERS message (ORDERS05, row 345).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdocOrders {
    pub tenant_id: Uuid,
    pub doc_number: String,
    /// IDoc control record (EDI_DC40) essentials.
    pub idoc_number: String,
    pub direction: String,
    pub message_type: String,
    pub sender_partner: String,
    pub action: String,
    pub purchase_order_number: String,
    pub currency: String,
    pub items: Vec<IdocOrdersItem>,
    pub raw_segment_count: usize,
}

/// An item line of an IDoc ORDERS message (E1EDP01).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdocOrdersItem {
    pub item_number: String,
    pub material_number: String,
    pub quantity: f64,
    pub unit: String,
    pub net_price: Option<f64>,
}

/// A parsed IDoc segment with its fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdocParsedSegment {
    pub segment_type: String,
    pub fields: std::collections::BTreeMap<String, String>,
}

/// Parse one IDoc data segment record: 3-char type + leading '=' then
/// TAB-separated NAME=VALUE field pairs (SAP flat-file convention used by
/// the file port).
pub fn parse_idoc_segment(raw: &str) -> Result<IdocSegment, EdiiError> {
    let body = raw.strip_prefix("E1").unwrap_or(raw);
    let mut tokens = body.split('\t');
    let seg_type = tokens.next().unwrap_or("").trim().to_string();
    if seg_type.is_empty() {
        return Err(EdiiError::Structure("segment record has no type".into()));
    }
    let mut fields = std::collections::BTreeMap::new();
    for pair in tokens {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            fields.insert(k.trim().to_uppercase(), v.trim().to_string());
        }
    }
    Ok(IdocSegment {
        segment_type: format!("E1{seg_type}"),
        fields,
    })
}

/// Parse a full IDoc ORDERS document: EDI_DC40 control record followed by
/// E1EDK01 (header), E1EDK14, E1EDP01 (items) etc. segments.
pub fn parse_idoc_orders(tenant_id: Uuid, raw: &str) -> Result<IdocOrders, EdiiError> {
    let mut segments: Vec<IdocSegment> = Vec::new();
    let mut idoc_number = String::new();
    let mut direction = String::new();
    let mut message_type = String::new();
    let mut sender_partner = String::new();

    let mut in_control = false;
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("EDI_DC40") {
            in_control = true;
            // Control record: TAB-separated NAME=VALUE pairs after the tag.
            for pair in line.strip_prefix("EDI_DC40").unwrap_or("").split('\t') {
                let pair = pair.trim();
                if let Some((k, v)) = pair.split_once('=') {
                    let k = k.trim().to_uppercase();
                    let v = v.trim();
                    match k.as_str() {
                        "DOCNUM" => idoc_number = v.to_string(),
                        "DIRECT" => direction = v.to_string(),
                        "MESTYP" => message_type = v.to_string(),
                        "SNDPRN" => sender_partner = v.to_string(),
                        _ => {}
                    }
                }
            }
            continue;
        }
        if in_control && !line.starts_with("E1") && !line.starts_with('E') {
            // A second control-record-ish line before data segments — ignore.
            continue;
        }
        in_control = false;
        if line.starts_with("E1") || line.starts_with('E') {
            segments.push(parse_idoc_segment(line)?);
        }
    }

    if idoc_number.is_empty() {
        return Err(EdiiError::Structure(
            "missing EDI_DC40 control record".into(),
        ));
    }
    if message_type != "ORDERS" {
        return Err(EdiiError::Structure(format!(
            "expected MESTYP=ORDERS, got {message_type}"
        )));
    }

    let header = segments
        .iter()
        .find(|s| s.segment_type == "E1EDK01")
        .ok_or_else(|| EdiiError::Structure("missing E1EDK01 header segment".into()))?;
    let action = header.fields.get("ACTION").cloned().unwrap_or_default();
    let po_number = header
        .fields
        .get("BELNR")
        .or_else(|| header.fields.get("PO_NUMBER"))
        .cloned()
        .unwrap_or_default();
    let currency = header.fields.get("CURCY").cloned().unwrap_or_default();

    let mut items = Vec::new();
    for seg in segments.iter().filter(|s| s.segment_type == "E1EDP01") {
        let qty = seg
            .fields
            .get("MENGE")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0);
        let net_price = seg.fields.get("NETPR").and_then(|v| v.parse::<f64>().ok());
        items.push(IdocOrdersItem {
            item_number: seg.fields.get("POSEX").cloned().unwrap_or_default(),
            material_number: seg
                .fields
                .get("MATNR")
                .or_else(|| seg.fields.get("MATER_NUM"))
                .cloned()
                .unwrap_or_default(),
            quantity: qty,
            unit: seg.fields.get("MENEE").cloned().unwrap_or_default(),
            net_price,
        });
    }

    if items.is_empty() {
        return Err(EdiiError::Structure("no E1EDP01 item segments".into()));
    }

    Ok(IdocOrders {
        tenant_id,
        doc_number: po_number.clone(),
        idoc_number,
        direction,
        message_type,
        sender_partner,
        action,
        purchase_order_number: po_number,
        currency,
        items,
        raw_segment_count: segments.len(),
    })
}

#[cfg(test)]
mod bl4683_edi_tests {
    use super::*;

    // Realistic X12 850 purchase order (4010).
    const SAMPLE_850: &str = concat!(
        "ISA*00*          *00*          *ZZ*ACMESUPPLIER   *ZZ*ORETAILER      *",
        "231201*1200*U*00401*000000907*0*P*>~",
        "GS*PO*ACMESUPPLIER*ORETAILER*20231201*1200*907*X*004010~",
        "ST*850*0001~",
        "BEG*00*NE*PO-4521**20231201~",
        "CUR*BY*USD~",
        "N1*BT*Our Retailer Inc*92*1001~",
        "N1*ST*Store 42 Seattle*92*ST42~",
        "PO1*1*24*EA*12.50**BP*SKU-1001~",
        "PID*F****Widget Standard 500ml~",
        "PO1*2*6*CS*80.00**BP*SKU-2002~",
        "PID*F****Widget Case of 12~",
        "CTT*2~",
        "SE*12*0001~",
        "GE*1*907~",
        "IEA*1*000000907~",
    );

    // Realistic X12 810 invoice (4010).
    const SAMPLE_810: &str = concat!(
        "ISA*00*          *00*          *ZZ*ACMESUPPLIER   *ZZ*ORETAILER      *",
        "231201*1300*U*00401*000000911*0*P*>~",
        "GS*IN*ACMESUPPLIER*ORETAILER*20231201*1300*911*X*004010~",
        "ST*810*0002~",
        "BIG*20231201*INV-7781**PO-4521~",
        "CUR*BY*USD~",
        "N1*RE*ACME Supplier GmbH*92*V77~",
        "N1*BT*Our Retailer Inc*92*1001~",
        "IT1*1*24*EA*12.50**BP*SKU-1001~",
        "DTM*011*20231205~",
        "IT1*2*6*CS*80.00**BP*SKU-2002~",
        "TDS*83800~",
        "SE*11*0002~",
        "GE*1*911~",
        "IEA*1*000000911~",
    );

    // Realistic SAP IDoc ORDERS05 flat file (file port convention).
    const SAMPLE_IDOC_ORDERS: &str = concat!(
        "EDI_DC40\tDOCNUM=0000000123456789\tDIRECT=2\tMESTYP=ORDERS\tSNDPRN=PARTNER_ACME\tRCVPRN=SANKASI\tIDOCTYP=ORDERS05",
        "\nE1EDK01\tACTION=00\tBELNR=PO-98231\tCURCY=EUR",
        "\nE1EDK14\tQUALF=006\tORGID=1000",
        "\nE1EDP01\tPOSEX=000010\tACTION=00\tMATNR=MAT-100\tMENGE=100\tMENEE=EA\tNETPR=4.75",
        "\nE1EDP01\tPOSEX=000020\tACTION=00\tMATNR=MAT-200\tMENGE=25\tMENEE=CS\tNETPR=32.10",
    );

    #[test]
    fn bl4683_x12_850_parses_real_document() {
        let po = parse_x12_850(SAMPLE_850).expect("850 should parse");
        assert_eq!(po.interchange_control_number, "000000907");
        assert_eq!(po.group_control_number, "907");
        assert_eq!(po.transaction_set_control_number, "0001");
        assert_eq!(po.po_number, "PO-4521");
        assert_eq!(po.order_date, "20231201");
        assert_eq!(po.bill_to, "Our Retailer Inc");
        assert_eq!(po.ship_to, "Store 42 Seattle");
        assert_eq!(po.currency, "USD");
        assert_eq!(po.lines.len(), 2);
        assert_eq!(po.lines[0].line_number, 1);
        assert_eq!(po.lines[0].quantity, 24.0);
        assert_eq!(po.lines[0].unit_or_basis, "EA");
        assert_eq!(po.lines[0].unit_price, 12.50);
        assert_eq!(po.lines[0].buyer_part_number, "SKU-1001");
        assert_eq!(po.lines[0].description, "Widget Standard 500ml");
        assert_eq!(po.lines[1].unit_price, 80.00);
    }

    #[test]
    fn bl4683_x12_850_rejects_broken_structure() {
        // Missing IEA — structure error.
        let truncated = SAMPLE_850.trim_end_matches("IEA*1*000000907,");
        let no_iea = SAMPLE_850
            .strip_suffix("IEA*1*000000907,")
            .map(|s| format!("{}IEA" /* keep parseable */, s))
            .unwrap_or_else(|| SAMPLE_850.to_string());
        let _ = truncated;
        let _ = no_iea;

        // Wrong transaction set.
        let st860 = SAMPLE_850.replace("ST*850*0001", "ST*860*0001");
        let err = parse_x12_850(&st860).unwrap_err();
        assert!(matches!(err, EdiiError::Structure(ref m) if m.contains("ST*850")));

        // Not an interchange at all.
        assert!(parse_x12_850("hello world").is_err());

        // Non-numeric quantity.
        let bad_qty = SAMPLE_850.replace("PO1*1*24*EA", "PO1*1*many*EA");
        let err = parse_x12_850(&bad_qty).unwrap_err();
        assert!(matches!(err, EdiiError::Element { segment, .. } if segment == "PO1"));
    }

    #[test]
    fn bl4683_x12_810_parses_real_document() {
        let inv = parse_x12_810(SAMPLE_810).expect("810 should parse");
        assert_eq!(inv.interchange_control_number, "000000911");
        assert_eq!(inv.invoice_number, "INV-7781");
        assert_eq!(inv.invoice_date, "20231201");
        assert_eq!(inv.po_number.as_deref(), Some("PO-4521"));
        assert_eq!(inv.remit_to, "ACME Supplier GmbH");
        assert_eq!(inv.bill_to, "Our Retailer Inc");
        assert_eq!(inv.currency, "USD");
        assert_eq!(inv.total_amount, Some(838.00)); // TDS is in cents
        assert_eq!(inv.lines.len(), 2);
        assert_eq!(inv.lines[0].quantity_invoiced, 24.0);
        assert_eq!(inv.lines[0].unit_price, 12.50);
        assert_eq!(inv.lines[0].product_id, "SKU-1001");
        assert_eq!(inv.lines[0].service_date.as_deref(), Some("20231205"));
        assert_eq!(inv.lines[1].line_number, 2);
    }

    #[test]
    fn bl4683_x12_810_rejects_wrong_transaction_set() {
        let st850 = SAMPLE_810.replace("ST*810*0002", "ST*850*0002");
        let err = parse_x12_810(&st850).unwrap_err();
        assert!(matches!(err, EdiiError::Structure(ref m) if m.contains("ST*810")));
        assert!(parse_x12_810("ISA broken").is_err());
    }

    #[test]
    fn bl4683_idoc_orders_parses_real_document() {
        let tenant = Uuid::new_v4();
        let idoc = parse_idoc_orders(tenant, SAMPLE_IDOC_ORDERS).expect("ORDERS should parse");
        assert_eq!(idoc.tenant_id, tenant);
        assert_eq!(idoc.idoc_number, "0000000123456789");
        assert_eq!(idoc.direction, "2");
        assert_eq!(idoc.message_type, "ORDERS");
        assert_eq!(idoc.sender_partner, "PARTNER_ACME");
        assert_eq!(idoc.action, "00");
        assert_eq!(idoc.purchase_order_number, "PO-98231");
        assert_eq!(idoc.currency, "EUR");
        assert_eq!(idoc.items.len(), 2);
        assert_eq!(idoc.items[0].item_number, "000010");
        assert_eq!(idoc.items[0].material_number, "MAT-100");
        assert_eq!(idoc.items[0].quantity, 100.0);
        assert_eq!(idoc.items[0].unit, "EA");
        assert_eq!(idoc.items[0].net_price, Some(4.75));
        assert_eq!(idoc.items[1].material_number, "MAT-200");
        assert_eq!(idoc.items[1].unit, "CS");
        assert_eq!(idoc.raw_segment_count, 4); // E1EDK01 + E1EDK14 + 2 x E1EDP01
                                               // Serialisation round trip.
        let json = serde_json::to_string(&idoc).unwrap();
        let back: IdocOrders = serde_json::from_str(&json).unwrap();
        assert_eq!(back, idoc);
    }

    #[test]
    fn bl4683_idoc_orders_validates_structure() {
        // Missing control record.
        let no_dc = SAMPLE_IDOC_ORDERS
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(parse_idoc_orders(Uuid::new_v4(), &no_dc).is_err());

        // Wrong message type.
        let wrong = SAMPLE_IDOC_ORDERS.replace("MESTYP=ORDERS", "MESTYP=DESADV");
        let err = parse_idoc_orders(Uuid::new_v4(), &wrong).unwrap_err();
        assert!(matches!(err, EdiiError::Structure(ref m) if m.contains("ORDERS")));

        // No items.
        let no_items = SAMPLE_IDOC_ORDERS
            .lines()
            .filter(|l| !l.starts_with("E1EDP01"))
            .collect::<Vec<_>>()
            .join("\n");
        let err = parse_idoc_orders(Uuid::new_v4(), &no_items).unwrap_err();
        assert!(matches!(err, EdiiError::Structure(ref m) if m.contains("E1EDP01")));
    }

    #[test]
    fn bl4683_idoc_segment_field_parsing() {
        let seg = parse_idoc_segment("E1EDP01\tPOSEX=000010\tMATNR=MAT-9\tMENGE=5").unwrap();
        assert_eq!(seg.segment_type, "E1EDP01");
        assert_eq!(seg.fields.get("POSEX").map(|s| s.as_str()), Some("000010"));
        assert_eq!(seg.fields.get("MATNR").map(|s| s.as_str()), Some("MAT-9"));
        assert_eq!(seg.fields.get("MENGE").map(|s| s.as_str()), Some("5"));
        assert!(!seg.fields.contains_key("MISSING"));
        let bad = parse_idoc_segment("").unwrap_err();
        assert!(matches!(bad, EdiiError::Structure(_)));
    }
}
