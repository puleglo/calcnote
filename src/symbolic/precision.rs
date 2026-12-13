use super::*;
use dashu::float::{Context, FBig, round::mode::HalfEven};
type Decimal = FBig<HalfEven, 10>;
fn eval(e: &Expr, p: usize) -> Option<Decimal> {
    let ctx = Context::<HalfEven>::new(p); // base 10 context: precision is decimal digits
    let number = |s: &str| {
        s.parse::<Decimal>()
            .ok()
            .map(|v| v.with_precision(p).value())
    };
    let v = match e {
        Expr::Num(v) if v.is_finite() => number(&v.to_string())?,
        Expr::Var(v) if v == "pi" || v == "\u{03c0}" => ctx.pi().value(),
        Expr::Var(v) if v == "e" => number("1")?.exp(),
        Expr::Var(v) => number(v)?,
        Expr::Paren(a) => eval(a, p)?,
        Expr::Neg(a) => -eval(a, p)?,
        Expr::Bin(op, a, b) => {
            let a = eval(a, p)?;
            let b = eval(b, p)?;
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' if b != Decimal::ZERO => a / b,
                _ => return None,
            }
        }
        Expr::Pow(a, b) => {
            let a = eval(a, p)?;
            if let Some(k) = integer(b) {
                if a == Decimal::ZERO && k < 0 {
                    return None;
                }
                a.powi(k.into())
            } else if let Some(Rat(num, den)) = Rat::from(b) {
                if den > 10000
                    || (a < Decimal::ZERO && den % 2 == 0)
                    || (a == Decimal::ZERO && num < 0)
                {
                    return None;
                }
                ctx.nth_root(den as usize, a.repr())
                    .value()
                    .powi(dashu::integer::IBig::from(num))
            } else {
                if a <= Decimal::ZERO {
                    return None;
                }
                (a.ln() * eval(b, p)?).exp()
            }
        }
        Expr::Call(name, args) if args.len() == 1 => {
            let a = eval(&args[0], p)?;
            match name.as_str() {
                "exp" => a.exp(),
                "ln" if a > Decimal::ZERO => a.ln(),
                "sqrt" if a >= Decimal::ZERO => ctx.sqrt(a.repr()).value(),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(v)
}
pub(super) fn float(e: Expr, digits: usize) -> Expr {
    if let Some(v) = eval(&e, digits + 20) {
        let mut text = v.with_precision(digits).value().to_string();
        if text.contains('.') && !text.contains('e') && !text.contains('E') {
            let count = text
                .chars()
                .filter(|c| c.is_ascii_digit())
                .skip_while(|c| *c == '0')
                .count();
            text.extend(std::iter::repeat_n('0', digits.saturating_sub(count)));
        }
        return if let Some(t) = text.strip_prefix('-') {
            negative(var(t))
        } else {
            var(&text)
        };
    }
    visit(e, &mut |a| float(a, digits))
}
