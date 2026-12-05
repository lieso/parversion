use std::iter::Peekable;
use std::vec::IntoIter;

use super::errors::Errors;
use super::lexer::Token;

#[derive(Clone, Debug)]
pub enum Expr {
    Integer(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Symbol(String),
    List(Vec<Expr>),
    Char(char),
    DottedList(Vec<Expr>, Box<Expr>),
}

pub fn parse(tokens: Vec<Token>) -> Result<Expr, Errors> {
    let mut tokens = tokens.into_iter().peekable();

    let expr = parse_expr(&mut tokens)?;

    Ok(expr)
}

fn parse_expr(tokens: &mut Peekable<IntoIter<Token>>) -> Result<Expr, Errors> {
    match tokens.next() {
        None => Err(Errors::UnexpectedEndOfInput),
        Some(Token::RParen) => Err(Errors::UnexpectedCloseParen),
        Some(Token::LParen) => {
            let mut items = Vec::new();

            loop {
                match tokens.peek() {
                    None => return Err(Errors::UnexpectedEndOfInput),
                    Some(Token::RParen) => {
                        tokens.next();
                        return Ok(Expr::List(items));
                    }
                    Some(Token::Symbol(s)) if s == "." => {
                        tokens.next();
                        if items.is_empty() {
                            return Err(Errors::MalformedQuote);
                        }
                        let tail = parse_expr(tokens)?;
                        match tokens.next() {
                            Some(Token::RParen) => {
                                return Ok(Expr::DottedList(items, Box::new(tail)))
                            }
                            _ => return Err(Errors::UnexpectedEndOfInput),
                        }
                    }
                    Some(_) => items.push(parse_expr(tokens)?),
                }
            }
        }
        Some(Token::Integer(i)) => Ok(Expr::Integer(i)),
        Some(Token::Float(f)) => Ok(Expr::Float(f)),
        Some(Token::Str(s)) => Ok(Expr::Str(s)),
        Some(Token::Bool(b)) => Ok(Expr::Bool(b)),
        Some(Token::Symbol(s)) => Ok(Expr::Symbol(s)),
        Some(Token::Quote) => {
            let datum = parse_expr(tokens)?;
            Ok(Expr::List(vec![Expr::Symbol("quote".to_string()), datum]))
        }
        Some(Token::Char(c)) => Ok(Expr::Char(c)),
    }
}
