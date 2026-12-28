use std::cmp::Ordering;

use super::errors::Errors;
use super::Value;

pub fn filter(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let predicate = &values[0];
    if !matches!(predicate, Value::Procedure(_) | Value::Builtin(_)) {
        return Err(Errors::NotAProcedure);
    }

    let items = expect_list(&values[1])?;
    let mut retained = Vec::new();

    for item in items {
        let result = super::apply(predicate, vec![item.clone()])?;
        if !matches!(result, Value::Bool(false)) {
            retained.push(item.clone());
        }
    }

    Ok(Value::List(retained))
}

pub fn list(values: Vec<Value>) -> Result<Value, Errors> {
    Ok(Value::List(values))
}

pub fn assoc(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let items = expect_list(&values[1])?;

    for entry in items {
        let key = match entry {
            Value::Pair(key, _) => key.as_ref(),
            Value::List(pair) => pair.first().ok_or(Errors::TypeMismatch)?,
            _ => return Err(Errors::TypeMismatch),
        };
        if equal(&values[0], key) {
            return Ok(entry.clone());
        }
    }

    Ok(Value::Bool(false))
}

pub fn digit_value(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    // R7RS: returns the digit's value, or #f if the character isn't a digit.
    // Rust's to_digit only recognises ASCII 0-9.
    Ok(match expect_char(&values[0])?.to_digit(10) {
        Some(d) => Value::Integer(d as i64),
        None => Value::Bool(false),
    })
}

pub fn list_ref(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let list = expect_list(&values[0])?;
    let index = expect_index(&values[1])?;
    list.get(index).cloned().ok_or(Errors::IndexOutOfRange)
}

pub fn char_upper_case(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    Ok(Value::Bool(expect_char(&values[0])?.is_uppercase()))
}

pub fn char_lower_case(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    Ok(Value::Bool(expect_char(&values[0])?.is_lowercase()))
}

pub fn modulo(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let a = expect_int(&values[0])?;
    let b = expect_int(&values[1])?;

    if b == 0 {
        return Err(Errors::DivideByZero);
    }

    // wrapping_rem avoids the panic/overflow of `%` on i64::MIN % -1, which is 0.
    let r = a.wrapping_rem(b);

    // Shift the truncated remainder onto the divisor's sign (floor modulo).
    // Adding b cannot overflow: a non-zero r with the wrong sign has |r| < |b|.
    let r = if r != 0 && ((r < 0) != (b < 0)) {
        r + b
    } else {
        r
    };

    Ok(Value::Integer(r))
}

pub fn round(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    match values[0] {
        // Integers are already whole, so they pass through unchanged.
        Value::Integer(i) => Ok(Value::Integer(i)),
        // R7RS keeps the type: rounding a float gives a float, so (round 2.5) => 2.0.
        // Ties go to the even neighbour. NaN and infinities pass through unchanged.
        Value::Float(f) => Ok(Value::Float(f.round_ties_even())),
        _ => Err(Errors::TypeMismatch),
    }
}

pub fn inexact_to_exact(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    match values[0] {
        Value::Integer(i) => Ok(Value::Integer(i)),
        Value::Float(f) => {
            // Only finite, whole floats have an exact integer form. There is no
            // rational type, so R7RS (inexact->exact 2.5) => 5/2 cannot be represented.
            if !f.is_finite() || f.fract() != 0.0 {
                return Err(Errors::TypeMismatch); // or a new Errors variant, e.g. NotRepresentable
            }
            // `as` saturates on overflow, so check the i64 bounds explicitly.
            // -2^63 is exactly representable as f64; 2^63 is not in range.
            if f < -9.223_372_036_854_776e18 || f >= 9.223_372_036_854_776e18 {
                return Err(Errors::Overflow);
            }
            Ok(Value::Integer(f as i64)) // -0.0 becomes 0
        }
        _ => Err(Errors::TypeMismatch),
    }
}

pub fn quotient(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let a = expect_int(&values[0])?;
    let b = expect_int(&values[1])?;

    if b == 0 {
        return Err(Errors::DivideByZero);
    }

    // checked_div truncates toward zero, as R7RS quotient requires.
    // It returns None for i64::MIN / -1, which overflows.
    a.checked_div(b).map(Value::Integer).ok_or(Errors::Overflow)
}

pub fn string_ci_equals(values: Vec<Value>) -> Result<Value, Errors> {
    let folded = values
        .iter()
        .map(|v| expect_str(v).map(str::to_lowercase))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Value::Bool(folded.windows(2).all(|p| p[0] == p[1])))
}

pub fn string_downcase(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let s = expect_str(&values[0])?;

    Ok(Value::Str(s.to_lowercase()))
}

pub fn length(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let items = expect_list(&values[0])?;

    // Value::List is always a proper list here, so the length is just the element count.
    Ok(Value::Integer(items.len() as i64))
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::List(x), Value::List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| equal(p, q))
        }
        (Value::Str(x), Value::Str(y)) => x == y,
        // Integer vs Float is #f (different exactness), and procedures only match by eqv (never here).
        _ => eqv(a, b),
    }
}

pub fn member(values: Vec<Value>) -> Result<Value, Errors> {
    let (obj, list, compare) = match values.as_slice() {
        [obj, list] => (obj, list, None),
        [obj, list, compare] => (obj, list, Some(compare)),
        _ => {
            return Err(Errors::ArityMismatch {
                expected: 2,
                got: values.len(),
            })
        }
    };
    let items = expect_list(list)?;

    for (i, item) in items.iter().enumerate() {
        let found = match compare {
            None => equal(obj, item),
            // Per R7RS, any result other than #f counts as a match.
            Some(proc) => !matches!(
                super::apply(proc, vec![obj.clone(), item.clone()])?,
                Value::Bool(false)
            ),
        };
        if found {
            return Ok(Value::List(items[i..].to_vec()));
        }
    }

    Ok(Value::Bool(false))
}

pub fn exact_integer_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    // R7RS: true only for exact integers. Value::Integer is the only exact numeric
    // variant, so Float (even whole-valued like 5.0) is #f. Non-numbers are #f too.
    Ok(Value::Bool(matches!(values[0], Value::Integer(_))))
}

pub fn memv(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let items = expect_list(&values[1])?;

    Ok(match items.iter().position(|item| eqv(&values[0], item)) {
        Some(i) => Value::List(items[i..].to_vec()),
        None => Value::Bool(false),
    })
}

pub fn eqv(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Integer(x), Value::Integer(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Char(x), Value::Char(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        _ => false,
    }
}

pub fn eqv_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    Ok(Value::Bool(eqv(&values[0], &values[1])))
}

pub fn digit_char_p(values: Vec<Value>) -> Result<Value, Errors> {
    let (c, radix) = match values.as_slice() {
        [c] => (expect_char(c)?, 10),
        [c, Value::Integer(radix)] => {
            let radix = u32::try_from(*radix).map_err(|_| Errors::TypeMismatch)?;
            if !(2..=36).contains(&radix) {
                return Err(Errors::TypeMismatch);
            }
            (expect_char(c)?, radix)
        }
        _ => {
            return Err(Errors::ArityMismatch {
                expected: 1,
                got: values.len(),
            })
        }
    };

    // char::is_digit panics for radix > 36, so the range check above is required.
    Ok(Value::Bool(c.is_digit(radix)))
}

pub fn zero_p(values: Vec<Value>) -> Result<Value, Errors> {
    let [value] = values.as_slice() else {
        return Err(Errors::ArityMismatch {
            expected: 1,
            got: values.len(),
        });
    };

    Ok(Value::Bool(as_float(value)? == 0.0))
}

pub fn min(values: Vec<Value>) -> Result<Value, Errors> {
    extremum(values, |candidate, best| candidate < best)
}

pub fn max(values: Vec<Value>) -> Result<Value, Errors> {
    extremum(values, |candidate, best| candidate > best)
}

fn extremum(values: Vec<Value>, better: fn(f64, f64) -> bool) -> Result<Value, Errors> {
    let (first, rest) = values.split_first().ok_or(Errors::ArityMismatch {
        expected: 1,
        got: 0,
    })?;

    let mut best = first.clone();
    let mut best_key = as_float(first)?;

    for value in rest {
        let key = as_float(value)?;
        if better(key, best_key) {
            best = value.clone();
            best_key = key;
        }
    }

    Ok(best)
}

pub fn exact_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    // Only Integer is exact. Float is inexact even when it is whole, so (exact? 5.0) is #f.
    // Non-numbers give #f, matching integer?, rather than the R7RS error.
    Ok(Value::Bool(matches!(values[0], Value::Integer(_))))
}

pub fn char_downcase(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let c = expect_char(&values[0])?;
    Ok(Value::Char(c.to_lowercase().next().unwrap_or(c)))
}

pub fn char_ci_equals(values: Vec<Value>) -> Result<Value, Errors> {
    let mut folded = Vec::with_capacity(values.len());
    for value in &values {
        let c = expect_char(value)?;
        folded.push(c.to_lowercase().next().unwrap_or(c));
    }

    Ok(Value::Bool(
        folded.windows(2).all(|pair| pair[0] == pair[1]),
    ))
}

pub fn string_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    // (string? x) is #f for non-strings, not an error, as in standard Scheme.
    Ok(Value::Bool(matches!(values[0], Value::Str(_))))
}

pub fn char_less_than(values: Vec<Value>) -> Result<Value, Errors> {
    chain_compare_chars(&values, |o| o == Ordering::Less)
}

pub fn char_greater_than(values: Vec<Value>) -> Result<Value, Errors> {
    chain_compare_chars(&values, |o| o == Ordering::Greater)
}

pub fn char_to_integer(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let c = expect_char(&values[0])?;

    Ok(Value::Integer(c as u32 as i64))
}

pub fn string_from_chars(values: Vec<Value>) -> Result<Value, Errors> {
    let mut s = String::new();
    for value in &values {
        s.push(expect_char(value)?);
    }

    Ok(Value::Str(s))
}

pub fn integer_to_char(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let code = expect_index(&values[0])?;
    let c = u32::try_from(code)
        .ok()
        .and_then(char::from_u32)
        .ok_or(Errors::IndexOutOfRange)?;

    Ok(Value::Char(c))
}

pub fn number_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    Ok(Value::Bool(matches!(
        values[0],
        Value::Integer(_) | Value::Float(_)
    )))
}

pub fn string_prefix(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let prefix = expect_str(&values[0])?;
    let string = expect_str(&values[1])?;

    Ok(Value::Bool(string.starts_with(prefix)))
}

pub fn char_alphabetic(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    Ok(Value::Bool(expect_char(&values[0])?.is_alphabetic()))
}

pub fn integer_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    // (integer? x) is #f for non-numbers, not an error, as in standard Scheme.
    Ok(Value::Bool(match &values[0] {
        Value::Integer(_) => true,
        Value::Float(f) => f.is_finite() && f.fract() == 0.0,
        _ => false,
    }))
}

pub fn multiply(values: Vec<Value>) -> Result<Value, Errors> {
    let mut total = Value::Integer(1);

    for value in &values {
        total = mul_two(&total, value)?;
    }

    Ok(total)
}

fn mul_two(a: &Value, b: &Value) -> Result<Value, Errors> {
    match (a, b) {
        (Value::Integer(x), Value::Integer(y)) => x
            .checked_mul(*y)
            .map(Value::Integer)
            .ok_or(Errors::Overflow),
        _ => Ok(Value::Float(as_float(a)? * as_float(b)?)),
    }
}

fn chain_compare_chars(values: &[Value], accept: fn(Ordering) -> bool) -> Result<Value, Errors> {
    let chars = values
        .iter()
        .map(expect_char)
        .collect::<Result<Vec<_>, _>>()?; // type-check every argument first

    Ok(Value::Bool(
        chars.windows(2).all(|p| accept(p[0].cmp(&p[1]))),
    ))
}

pub fn char_less_equal(values: Vec<Value>) -> Result<Value, Errors> {
    chain_compare_chars(&values, |o| o != Ordering::Greater)
}

pub fn char_greater_equal(values: Vec<Value>) -> Result<Value, Errors> {
    chain_compare_chars(&values, |o| o != Ordering::Less)
}

pub fn string_equals(values: Vec<Value>) -> Result<Value, Errors> {
    let strs = values
        .iter()
        .map(expect_str)
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Value::Bool(strs.windows(2).all(|p| p[0] == p[1])))
}

pub fn number_to_string(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    match &values[0] {
        Value::Integer(i) => Ok(Value::Str(i.to_string())),
        Value::Float(f) => Ok(Value::Str(f.to_string())),
        _ => Err(Errors::TypeMismatch),
    }
}

fn chain_compare(values: &[Value], accept: fn(Ordering) -> bool) -> Result<Value, Errors> {
    for value in values {
        as_float(value)?; // every argument must be a number
    }

    for pair in values.windows(2) {
        if !accept(compare(&pair[0], &pair[1])?) {
            return Ok(Value::Bool(false));
        }
    }

    Ok(Value::Bool(true))
}

pub fn greater_than(values: Vec<Value>) -> Result<Value, Errors> {
    chain_compare(&values, |o| o == Ordering::Greater)
}

pub fn less_equal(values: Vec<Value>) -> Result<Value, Errors> {
    chain_compare(&values, |o| o != Ordering::Greater)
}

pub fn greater_equal(values: Vec<Value>) -> Result<Value, Errors> {
    chain_compare(&values, |o| o != Ordering::Less)
}

pub fn char_equals(values: Vec<Value>) -> Result<Value, Errors> {
    let mut chars = Vec::with_capacity(values.len());
    for value in &values {
        chars.push(expect_char(value)?); // type-check every argument first
    }

    Ok(Value::Bool(chars.windows(2).all(|pair| pair[0] == pair[1])))
}

pub fn pair_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    Ok(Value::Bool(match &values[0] {
        Value::List(l) => !l.is_empty(),
        Value::Pair(_, _) => true,
        _ => false,
    }))
}

pub fn subtract(values: Vec<Value>) -> Result<Value, Errors> {
    let Some((first, rest)) = values.split_first() else {
        return Err(Errors::ArityMismatch {
            expected: 1,
            got: 0,
        });
    };

    // (- x) negates
    if rest.is_empty() {
        return sub_two(&Value::Integer(0), first);
    }

    let mut total = first.clone();
    for value in rest {
        total = sub_two(&total, value)?;
    }

    Ok(total)
}

fn sub_two(a: &Value, b: &Value) -> Result<Value, Errors> {
    match (a, b) {
        (Value::Integer(x), Value::Integer(y)) => x
            .checked_sub(*y)
            .map(Value::Integer)
            .ok_or(Errors::Overflow),
        _ => Ok(Value::Float(as_float(a)? - as_float(b)?)),
    }
}

pub fn string_foldcase(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    Ok(Value::Str(expect_str(&values[0])?.to_lowercase()))
}

pub fn null_p(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    // (null? x) is #f for non-lists, not an error, as in standard Scheme.
    Ok(Value::Bool(
        matches!(&values[0], Value::List(l) if l.is_empty()),
    ))
}

pub fn car(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    match &values[0] {
        Value::Pair(head, _) => Ok((**head).clone()),
        list => expect_list(list)?
            .first()
            .cloned()
            .ok_or(Errors::IndexOutOfRange),
    }
}

pub fn cdr(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    match &values[0] {
        Value::Pair(_, tail) => Ok((**tail).clone()),
        list => {
            let items = expect_list(list)?;
            if items.is_empty() {
                return Err(Errors::IndexOutOfRange);
            }
            Ok(Value::List(items[1..].to_vec()))
        }
    }
}

pub fn cons(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let head = values[0].clone();
    match &values[1] {
        Value::List(tail) => {
            let mut items = Vec::with_capacity(tail.len() + 1);
            items.push(head);
            items.extend(tail.iter().cloned());
            Ok(Value::List(items))
        }
        other => Ok(Value::Pair(Box::new(head), Box::new(other.clone()))),
    }
}

pub fn reverse(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let items = expect_list(&values[0])?;

    Ok(Value::List(items.iter().rev().cloned().collect()))
}

pub fn string_to_list(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let s = expect_str(&values[0])?;

    Ok(Value::List(s.chars().map(Value::Char).collect()))
}

pub fn list_to_string(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let items = expect_list(&values[0])?;

    let mut result = String::new();
    for item in items {
        result.push(expect_char(item)?);
    }

    Ok(Value::Str(result))
}

pub fn equals(values: Vec<Value>) -> Result<Value, Errors> {
    for pair in values.windows(2) {
        let equal = match (&pair[0], &pair[1]) {
            (Value::Integer(x), Value::Integer(y)) => x == y,
            (a, b) => as_float(a)? == as_float(b)?,
        };

        if !equal {
            return Ok(Value::Bool(false));
        }
    }

    Ok(Value::Bool(true))
}

pub fn not(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    Ok(Value::Bool(matches!(values[0], Value::Bool(false))))
}

pub fn string_append(values: Vec<Value>) -> Result<Value, Errors> {
    let mut result = String::new();

    for value in &values {
        result.push_str(expect_str(value)?);
    }

    Ok(Value::Str(result))
}

pub fn string_length(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let s = expect_str(&values[0])?;

    Ok(Value::Integer(s.chars().count() as i64))
}

pub fn string_ref(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 2)?;
    let s = expect_str(&values[0])?;
    let index = expect_index(&values[1])?;

    let c = s.chars().nth(index).ok_or(Errors::IndexOutOfRange)?;

    Ok(Value::Char(c))
}

pub fn substring(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 3)?;
    let chars: Vec<char> = expect_str(&values[0])?.chars().collect();
    let start = expect_index(&values[1])?;
    let end = expect_index(&values[2])?;

    if start > end || end > chars.len() {
        return Err(Errors::IndexOutOfRange);
    }

    Ok(Value::Str(chars[start..end].iter().collect()))
}

pub fn string_to_number(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;
    let s = expect_str(&values[0])?;

    if let Ok(i) = s.parse::<i64>() {
        return Ok(Value::Integer(i));
    }

    // Same digit guard as the lexer, so "inf" and "nan" are not numbers.
    if s.chars().any(|c| c.is_ascii_digit()) {
        if let Ok(f) = s.parse::<f64>() {
            return Ok(Value::Float(f));
        }
    }

    // R7RS: a string that isn't a number gives #f, not an error.
    Ok(Value::Bool(false))
}

pub fn char_whitespace(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    Ok(Value::Bool(expect_char(&values[0])?.is_whitespace()))
}

pub fn char_numeric(values: Vec<Value>) -> Result<Value, Errors> {
    expect_arity(&values, 1)?;

    Ok(Value::Bool(expect_char(&values[0])?.is_ascii_digit()))
}

pub fn add(values: Vec<Value>) -> Result<Value, Errors> {
    let mut total = Value::Integer(0);

    for value in &values {
        total = add_two(&total, value)?;
    }

    Ok(total)
}

pub fn less_than(values: Vec<Value>) -> Result<Value, Errors> {
    for value in &values {
        as_float(value)?; // every argument must be a number
    }

    for pair in values.windows(2) {
        if compare(&pair[0], &pair[1])? != Ordering::Less {
            return Ok(Value::Bool(false));
        }
    }

    Ok(Value::Bool(true))
}

fn add_two(a: &Value, b: &Value) -> Result<Value, Errors> {
    match (a, b) {
        (Value::Integer(x), Value::Integer(y)) => x
            .checked_add(*y)
            .map(Value::Integer)
            .ok_or(Errors::Overflow),
        _ => Ok(Value::Float(as_float(a)? + as_float(b)?)),
    }
}

fn compare(a: &Value, b: &Value) -> Result<Ordering, Errors> {
    match (a, b) {
        (Value::Integer(x), Value::Integer(y)) => Ok(x.cmp(y)),
        _ => Ok(as_float(a)?.total_cmp(&as_float(b)?)),
    }
}

fn expect_arity(values: &[Value], expected: usize) -> Result<(), Errors> {
    if values.len() == expected {
        Ok(())
    } else {
        Err(Errors::ArityMismatch {
            expected,
            got: values.len(),
        })
    }
}

fn expect_str(value: &Value) -> Result<&str, Errors> {
    value.as_str().ok_or(Errors::TypeMismatch)
}

fn expect_char(value: &Value) -> Result<char, Errors> {
    match value {
        Value::Char(c) => Ok(*c),
        _ => Err(Errors::TypeMismatch),
    }
}

fn expect_list(value: &Value) -> Result<&Vec<Value>, Errors> {
    match value {
        Value::List(items) => Ok(items),
        _ => Err(Errors::TypeMismatch),
    }
}

fn expect_int(value: &Value) -> Result<i64, Errors> {
    match value {
        Value::Integer(i) => Ok(*i),
        _ => Err(Errors::TypeMismatch),
    }
}

fn expect_index(value: &Value) -> Result<usize, Errors> {
    let i = expect_int(value)?;

    usize::try_from(i).map_err(|_| Errors::IndexOutOfRange)
}

fn as_float(value: &Value) -> Result<f64, Errors> {
    match value {
        Value::Integer(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        _ => Err(Errors::TypeMismatch),
    }
}
