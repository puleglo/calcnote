use super::{Matrix, NODIM, Value, fmt_complex_with};

pub(super) fn as_str(value: &Value) -> Result<&str, String> {
    match value {
        Value::Str(s) => Ok(s),
        _ => Err("expected a string".into()),
    }
}

pub(super) fn unsigned(value: &Value, what: &str) -> Result<usize, String> {
    let n = value.plain_scalar(what)?;
    if !n.is_finite() || n.fract() != 0.0 || n < 0.0 || n >= usize::MAX as f64 {
        return Err(format!("{what} must be a nonnegative integer"));
    }
    Ok(n as usize)
}

fn number_text(value: &Value) -> Result<String, String> {
    let (re, im, _) = value.complex_scalar()?;
    Ok(fmt_complex_with(re, im, |x| x.to_string()))
}

fn format_string(pattern: &str, values: &[Value]) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.next_if_eq(&'{').is_some() => out.push('{'),
            '}' if chars.next_if_eq(&'}').is_some() => out.push('}'),
            '{' => {
                let mut index = String::new();
                while let Some(digit) = chars.next_if(|c| c.is_ascii_digit()) {
                    index.push(digit);
                }
                if chars.next() != Some('}') {
                    return Err("format expects a placeholder such as {0}".into());
                }
                let value = index.parse::<usize>().ok().and_then(|i| values.get(i))
                    .ok_or_else(|| format!("format has no argument for {{{index}}}"))?;
                match value {
                    Value::Str(s) => out.push_str(s),
                    _ => out.push_str(&number_text(value)?),
                }
            }
            '}' => return Err("format found an unmatched closing brace".into()),
            _ => out.push(c),
        }
    }
    Ok(out)
}

pub(super) fn call(name: &str, args: &[Value]) -> Result<Value, String> {
    let result = match (name, args) {
        ("IsString", [value]) => Value::num(u8::from(matches!(value, Value::Str(_))).into()),
        ("strlen", [s]) => Value::num(as_str(s)?.chars().count() as f64),
        ("concat", [_, _, ..]) => {
            let mut out = String::new();
            for value in args {
                out.push_str(as_str(value)?);
            }
            Value::Str(out)
        }
        ("substr", [s, pos, len]) => {
            let chars: Vec<_> = as_str(s)?.chars().collect();
            let pos = unsigned(pos, "substring position")?;
            let end = pos.saturating_add(unsigned(len, "substring length")?);
            let part = chars.get(pos..end).ok_or("substring is outside the string")?;
            Value::Str(part.iter().collect())
        }
        ("search", [s, sub, start]) => {
            let (s, sub) = (as_str(s)?, as_str(sub)?);
            let start = unsigned(start, "search start")?;
            let tail = s.char_indices().map(|(i, _)| i).chain(std::iter::once(s.len())).nth(start);
            let index = tail.and_then(|byte| {
                let tail = &s[byte..];
                tail.find(sub).map(|pos| start + tail[..pos].chars().count())
            });
            Value::num(index.map_or(-1.0, |i| i as f64))
        }
        ("num2str", [value]) => Value::Str(number_text(value)?),
        ("str2num", [s]) => Value::num(as_str(s)?.trim().parse().map_err(|_| "string does not contain a number")?),
        ("str2vec", [s]) => {
            let data: Vec<_> = as_str(s)?.chars().map(|c| f64::from(u32::from(c))).collect();
            Value::Mat(Matrix::real(data.len(), 1, data, NODIM))
        }
        ("vec2str", [v]) => {
            if matches!(v, Value::Mat(m) if m.rows > 1 && m.cols > 1) || !super::is_dimless(&v.dims()) {
                return Err("vec2str expects a vector of character codes without units".into());
            }
            let mut out = String::new();
            for x in v.real_vec()? {
                if x.fract() != 0.0 || !(0.0..=0x10ffff as f64).contains(&x) {
                    return Err(format!("invalid Unicode code point {x}"));
                }
                out.push(char::from_u32(x as u32).ok_or_else(|| format!("invalid Unicode code point {x}"))?);
            }
            Value::Str(out)
        }
        ("format", [pattern, values @ ..]) => Value::Str(format_string(as_str(pattern)?, values)?),
        ("error", [s]) => return Err(as_str(s)?.into()),
        _ => return Err(format!("invalid number of arguments for {name}")),
    };
    Ok(result)
}
