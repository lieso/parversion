use std::fmt;

#[derive(Clone, Debug)]
pub enum Errors {
    UnterminatedString,
    UnexpectedCharacter(char),
    UnexpectedCloseParen,
    UnexpectedEndOfInput,
    EmptyCall,
    NotAProcedure,
    TypeMismatch,
    UnboundSymbol(String),
    MalformedLambda,
    ArityMismatch { expected: usize, got: usize },
    IndexOutOfRange,
    Overflow,
    MalformedIf,
    MalformedLet,
    FieldConversionError(String),
    MalformedQuote,
    UnsupportedQuote,
    MalformedCond,
    InvalidCharLiteral(String),
    DivideByZero,
    UnexpectedDottedList,
}

impl fmt::Display for Errors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Errors::UnterminatedString => write!(f, "unterminated string literal"),
            Errors::UnexpectedCharacter(character) => {
                write!(f, "unexpected character '{}'", character)
            }
            Errors::UnexpectedCloseParen => write!(f, "unexpected close paren"),
            Errors::UnexpectedEndOfInput => write!(f, "unexpected end of input"),
            Errors::EmptyCall => write!(f, "empty call"),
            Errors::TypeMismatch => write!(f, "type mismatch"),
            Errors::NotAProcedure => write!(f, "not a procedure"),
            Errors::UnboundSymbol(s) => write!(f, "unbound symbol: {}", s),
            Errors::MalformedLambda => write!(f, "malformed lambda"),
            Errors::ArityMismatch { expected, got } => {
                write!(f, "expected {} arguments, got {}", expected, got)
            }
            Errors::IndexOutOfRange => write!(f, "index out of range"),
            Errors::Overflow => write!(f, "integer overflow"),
            Errors::MalformedIf => write!(f, "malformed if"),
            Errors::MalformedLet => write!(f, "malformed let"),
            Errors::FieldConversionError(error) => write!(f, "{}", error),
            Errors::MalformedQuote => write!(f, "malformed quote"),
            Errors::UnsupportedQuote => write!(f, "unsupported quote"),
            Errors::MalformedCond => write!(f, "malformed cond"),
            Errors::InvalidCharLiteral(error) => write!(f, "{}", error),
            Errors::DivideByZero => write!(f, "division by zero"),
            Errors::UnexpectedDottedList => write!(f, "unexpected dotted list"),
        }
    }
}
