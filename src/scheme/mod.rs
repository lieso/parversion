use std::collections::HashMap;
use std::sync::Arc;

mod builtins;
mod errors;
mod lexer;
mod parser;
mod special_forms;

use crate::data_node::FieldValue;
use builtins::*;
pub use errors::Errors;
use lexer::tokenize;
use parser::{parse, Expr};
use special_forms::try_special_form;

pub type Builtin = fn(Vec<Value>) -> Result<Value, Errors>;

const BUILTINS: &[(&str, Builtin)] = &[
    ("string-append", string_append),
    ("string-length", string_length),
    ("string-ref", string_ref),
    ("substring", substring),
    ("string->number", string_to_number),
    ("char-whitespace?", char_whitespace),
    ("char-numeric?", char_numeric),
    ("<", less_than),
    ("+", add),
    ("=", equals),
    ("not", not),
    ("null?", null_p),
    ("car", car),
    ("cdr", cdr),
    ("cons", cons),
    ("reverse", reverse),
    ("string->list", string_to_list),
    ("list->string", list_to_string),
    ("string-foldcase", string_foldcase),
    ("-", subtract),
    ("pair?", pair_p),
    ("char=?", char_equals),
    (">", greater_than),
    ("<=", less_equal),
    (">=", greater_equal),
    ("char<=?", char_less_equal),
    ("char<=", char_less_equal),
    ("char>=?", char_greater_equal),
    ("char>=", char_greater_equal),
    ("string=?", string_equals),
    ("string-ci=?", string_ci_equals),
    ("string-downcase", string_downcase),
    ("number->string", number_to_string),
    ("integer?", integer_p),
    ("*", multiply),
    ("char-alphabetic?", char_alphabetic),
    ("string-prefix?", string_prefix),
    ("number?", number_p),
    ("integer->char", integer_to_char),
    ("string", string_from_chars),
    ("char->integer", char_to_integer),
    ("char<?", char_less_than),
    ("char<", char_less_than),
    ("char>?", char_greater_than),
    ("char>", char_greater_than),
    ("string?", string_p),
    ("char-ci=?", char_ci_equals),
    ("char-downcase", char_downcase),
    ("exact?", exact_p),
    ("exact-integer?", exact_integer_p),
    ("min", min),
    ("max", max),
    ("zero?", zero_p),
    ("digit-char?", digit_char_p),
    ("memv", memv),
    ("member", member),
    ("length", length),
    ("quotient", quotient),
    ("inexact->exact", inexact_to_exact),
    ("exact", inexact_to_exact),
    ("round", round),
    ("modulo", modulo),
    ("digit-value", digit_value),
    ("list-ref", list_ref),
    ("char-upper-case?", char_upper_case),
    ("char-lower-case?", char_lower_case),
    ("assoc", assoc),
    ("eqv?", eqv_p),
    ("list", list),
    ("filter", filter),
];

#[derive(Clone, Debug)]
pub enum Value {
    List(Vec<Value>),
    Integer(i64),
    Float(f64),
    Str(String),
    Char(char),
    Bool(bool),
    Procedure(Procedure),
    Pair(Box<Value>, Box<Value>),
    Builtin(Builtin),
}

#[derive(Clone, Debug)]
pub struct Procedure {
    name: Option<String>,
    params: Vec<String>,
    body: Expr,
    captured: Arc<Frame>,
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn to_field_value(&self) -> Result<FieldValue, Errors> {
        match self {
            Value::List(_l) => Err(Errors::FieldConversionError(
                "Attempted to convert a Schem list to a FieldValue variant".to_string(),
            )),
            Value::Integer(i) => Ok(FieldValue::Integer(*i)),
            Value::Float(f) => Ok(FieldValue::Float(*f)),
            Value::Str(s) => Ok(FieldValue::Text(s.to_string())),
            Value::Char(c) => Ok(FieldValue::Text(c.to_string())),
            Value::Bool(b) => Ok(FieldValue::Bool(*b)),
            Value::Procedure(_) | Value::Builtin(_) => Err(Errors::FieldConversionError(
                "Attempted to convert a Scheme procedure to a FieldValue variant".to_string(),
            )),
            Value::Pair(_, _) => Err(Errors::FieldConversionError(
                "Attempted to convert a Scheme pair to a FieldValue variant".to_string(),
            )),
        }
    }

    pub fn from_field_value(value: FieldValue) -> Self {
        match value {
            FieldValue::Bool(b) => Value::Bool(b),
            FieldValue::Integer(i) => Value::Integer(i),
            FieldValue::Float(n) => Value::Float(n),
            FieldValue::Text(t) => Value::Str(t.clone()),
        }
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::Str(s.to_string())
    }
}

#[derive(Debug)]
struct Frame {
    bindings: HashMap<String, Value>,
    parent: Option<Arc<Frame>>,
}

impl Frame {
    fn new() -> Self {
        Frame {
            bindings: BUILTINS
                .iter()
                .map(|&(name, function)| (name.to_owned(), Value::Builtin(function)))
                .collect(),
                parent: None,
        }
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.bindings
            .get(name)
            .or_else(|| self.parent.as_ref()?.get(name))
    }
}

pub fn eval(source: &str) -> Result<Value, Errors> {
    let tokens = tokenize(source)?;
    let expression = parse(tokens)?;

    eval_expr(&expression, &Arc::new(Frame::new()))
}

pub fn apply(procedure: &Value, args: Vec<Value>) -> Result<Value, Errors> {
    let p = match procedure {
        Value::Builtin(function) => return function(args),
        Value::Procedure(p) => p,
        _ => return Err(Errors::NotAProcedure),
    };

    let mut bindings = HashMap::new();

    if let Some(name) = &p.name {
        bindings.insert(name.clone(), procedure.clone());
    }

    for (name, value) in p.params.iter().zip(args) {
        bindings.insert(name.clone(), value);
    }

    let frame = Arc::new(Frame {
        bindings,
        parent: Some(Arc::clone(&p.captured)),
    });

    eval_expr(&p.body, &frame)
}

fn eval_expr(expr: &Expr, frame: &Arc<Frame>) -> Result<Value, Errors> {
    let value = match expr {
        Expr::Integer(i) => Value::Integer(*i),
        Expr::Float(f) => Value::Float(*f),
        Expr::Str(s) => Value::Str(s.clone()),
        Expr::Bool(b) => Value::Bool(*b),
        Expr::Symbol(q) => frame
            .get(q)
            .cloned()
            .ok_or_else(|| Errors::UnboundSymbol(q.to_string()))?,
        Expr::Char(c) => Value::Char(*c),
        Expr::DottedList(..) => return Err(Errors::UnexpectedDottedList),
        Expr::List(l) => {
            let Some((first, rest)) = l.split_first() else {
                return Err(Errors::EmptyCall);
            };

            if let Expr::Symbol(name) = first {
                if let Some(result) = try_special_form(name, rest, frame) {
                    return result;
                }
            }

            let procedure = eval_expr(first, frame)?;
            let args = rest
                .iter()
                .map(|arg| eval_expr(arg, frame))
                .collect::<Result<Vec<_>, _>>()?;

            apply(&procedure, args)?
        }
    };

    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_integer_literal() {
        let value = eval("42").unwrap();

        assert!(matches!(value, Value::Integer(42)));
    }

    #[test]
    fn eval_string_append() {
        let value = eval(r#"(string-append "https://example.com" "/items/123")"#).unwrap();

        assert_eq!(value.as_str(), Some("https://example.com/items/123"));
    }

    #[test]
    fn apply_lambda() {
        let procedure =
            eval(r#"(lambda (value) (string-append "https://news.ycombinator.com/" value))"#)
                .unwrap();

        let result = apply(&procedure, vec![Value::from("item?id=1")]).unwrap();

        assert_eq!(
            result.as_str(),
            Some("https://news.ycombinator.com/item?id=1")
        );
    }

    #[test]
    fn eval_if_chooses_branch() {
        assert_eq!(eval(r#"(if #t "yes" "no")"#).unwrap().as_str(), Some("yes"));
        assert_eq!(eval(r#"(if #f "yes" "no")"#).unwrap().as_str(), Some("no"));
        assert_eq!(eval(r#"(if 0 "yes" "no")"#).unwrap().as_str(), Some("yes"));
    }

    #[test]
    fn eval_if_skips_untaken_branch() {
        let value = eval(r#"(if #t 1 (string-ref "" 5))"#).unwrap();

        assert!(matches!(value, Value::Integer(1)));
    }

    // Only supporting two arguments to "if" statements
    // Unlikely this will be required
    #[test]
    fn eval_if_missing_branch() {
        let result = eval(r#"(if #t 1)"#);

        assert!(matches!(result, Err(Errors::MalformedIf)));
    }

    #[test]
    fn eval_and_empty_is_true() {
        let value = eval("(and)").unwrap();

        assert!(matches!(value, Value::Bool(true)));
    }

    #[test]
    fn eval_and_returns_last_value() {
        assert_eq!(eval(r#"(and 1 "x")"#).unwrap().as_str(), Some("x"));
    }

    #[test]
    fn eval_and_short_circuits_on_false() {
        let value = eval(r#"(and #f (string-ref "" 5))"#).unwrap();

        assert!(matches!(value, Value::Bool(false)));
    }

    #[test]
    fn eval_and_stops_at_first_false() {
        let value = eval(r#"(and 1 #f (string-ref "" 5))"#).unwrap();

        assert!(matches!(value, Value::Bool(false)));
    }

    #[test]
    fn eval_let_body_sees_enclosing_parameter() {
        let procedure = eval(r#"(lambda (v) (let ((y 1)) v))"#).unwrap();

        let result = apply(&procedure, vec![Value::from("a")]).unwrap();

        assert_eq!(result.as_str(), Some("a"));
    }

    #[test]
    fn eval_let_bindings_do_not_see_siblings() {
        let result = eval(r#"(let ((x 1) (y x)) y)"#);

        assert!(matches!(result, Err(Errors::UnboundSymbol { .. })));
    }
}
