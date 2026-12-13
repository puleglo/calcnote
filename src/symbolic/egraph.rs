//! Bounded equality saturation for scalar expressions supported by the CAS.
//! Log/root identities use the same formal symbolic convention as `simplify_call`;
//! they do not assert principal-branch identities over arbitrary complex inputs.
use super::*;
use egg::{AstSize, Extractor, Id, RecExpr, Rewrite, Runner, Symbol, define_language, rewrite};
use std::time::Duration;

define_language! {
    enum SymLang {
        "+" = Add([Id; 2]),
        "-" = Sub([Id; 2]),
        "*" = Mul([Id; 2]),
        "/" = Div([Id; 2]),
        "^" = Pow([Id; 2]),
        "neg" = Neg(Id),
        "sin" = Sin(Id), "cos" = Cos(Id), "tan" = Tan(Id),
        "sinh" = Sinh(Id), "cosh" = Cosh(Id), "tanh" = Tanh(Id),
        "exp" = Exp(Id), "ln" = Ln(Id), "sqrt" = Sqrt(Id),
        Num(i64),
        Symbol(Symbol),
    }
}

fn encode(e: &Expr, out: &mut RecExpr<SymLang>, count: &mut usize) -> Option<Id> {
    *count += 1;
    if *count > 1_000 {
        return None;
    }
    let node = match e {
        Expr::Num(v) if v.is_finite() && v.fract() == 0.0 && v.abs() <= MAX_EXACT as f64 => {
            SymLang::Num(*v as i64)
        }
        Expr::Var(v) => SymLang::Symbol(v.as_str().into()),
        Expr::Neg(a) => SymLang::Neg(encode(a, out, count)?),
        Expr::Pow(a, b) => SymLang::Pow([encode(a, out, count)?, encode(b, out, count)?]),
        Expr::Bin(op, a, b) => {
            let children = [encode(a, out, count)?, encode(b, out, count)?];
            match op {
                '+' => SymLang::Add(children),
                '-' => SymLang::Sub(children),
                '*' => SymLang::Mul(children),
                '/' => SymLang::Div(children),
                _ => return None,
            }
        }
        Expr::Call(name, args) if args.len() == 1 => {
            let a = encode(&args[0], out, count)?;
            match name.as_str() {
                "sin" => SymLang::Sin(a),
                "cos" => SymLang::Cos(a),
                "tan" => SymLang::Tan(a),
                "sinh" => SymLang::Sinh(a),
                "cosh" => SymLang::Cosh(a),
                "tanh" => SymLang::Tanh(a),
                "exp" => SymLang::Exp(a),
                "ln" => SymLang::Ln(a),
                "sqrt" => SymLang::Sqrt(a),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(out.add(node))
}

fn decode(ast: &RecExpr<SymLang>, id: Id) -> Expr {
    let child = |i| decode(ast, i);
    match &ast[id] {
        SymLang::Num(v) => n(*v),
        SymLang::Symbol(v) => var(v.as_str()),
        SymLang::Add([a, b]) => sum(child(*a), child(*b)),
        SymLang::Sub([a, b]) => sub(child(*a), child(*b)),
        SymLang::Mul([a, b]) => mul(child(*a), child(*b)),
        SymLang::Div([a, b]) => div(child(*a), child(*b)),
        SymLang::Pow([a, b]) => pow(child(*a), child(*b)),
        SymLang::Neg(a) => negative(child(*a)),
        node => {
            let (name, a) = match node {
                SymLang::Sin(a) => ("sin", a),
                SymLang::Cos(a) => ("cos", a),
                SymLang::Tan(a) => ("tan", a),
                SymLang::Sinh(a) => ("sinh", a),
                SymLang::Cosh(a) => ("cosh", a),
                SymLang::Tanh(a) => ("tanh", a),
                SymLang::Exp(a) => ("exp", a),
                SymLang::Ln(a) => ("ln", a),
                SymLang::Sqrt(a) => ("sqrt", a),
                _ => unreachable!(),
            };
            call(name, child(*a))
        }
    }
}

fn rules() -> Vec<Rewrite<SymLang, ()>> {
    vec![
        rewrite!("pythagorean"; "(+ (^ (sin ?x) 2) (^ (cos ?x) 2))" => "1"),
        rewrite!("pythagorean-reversed"; "(+ (^ (cos ?x) 2) (^ (sin ?x) 2))" => "1"),
        rewrite!("one-minus-sin"; "(- 1 (^ (sin ?x) 2))" => "(^ (cos ?x) 2)"),
        rewrite!("one-minus-cos"; "(- 1 (^ (cos ?x) 2))" => "(^ (sin ?x) 2)"),
        rewrite!("hyperbolic"; "(- (^ (cosh ?x) 2) (^ (sinh ?x) 2))" => "1"),
        rewrite!("tan-cos"; "(* (tan ?x) (cos ?x))" => "(sin ?x)"),
        rewrite!("sin-over-cos"; "(/ (sin ?x) (cos ?x))" => "(tan ?x)"),
        rewrite!("ln-exp"; "(ln (exp ?x))" => "?x"),
        rewrite!("exp-ln"; "(exp (ln ?x))" => "?x"),
        rewrite!("sqrt-square"; "(^ (sqrt ?x) 2)" => "?x"),
        rewrite!("add-commute"; "(+ ?a ?b)" => "(+ ?b ?a)"),
        rewrite!("mul-commute"; "(* ?a ?b)" => "(* ?b ?a)"),
        rewrite!("add-associate"; "(+ (+ ?a ?b) ?c)" => "(+ ?a (+ ?b ?c))"),
        rewrite!("mul-associate"; "(* (* ?a ?b) ?c)" => "(* ?a (* ?b ?c))"),
        rewrite!("distribute"; "(* ?a (+ ?b ?c))" => "(+ (* ?a ?b) (* ?a ?c))"),
        rewrite!("factor"; "(+ (* ?a ?b) (* ?a ?c))" => "(* ?a (+ ?b ?c))"),
        rewrite!("add-zero"; "(+ ?a 0)" => "?a"),
        rewrite!("mul-one"; "(* ?a 1)" => "?a"),
    ]
}

pub(super) fn simplify_with_egg(e: &Expr) -> Option<Expr> {
    let mut ast = RecExpr::default();
    let mut original_size = 0;
    encode(e, &mut ast, &mut original_size)?;
    let runner = Runner::<SymLang, ()>::default()
        .with_node_limit(2_000)
        .with_iter_limit(12)
        .with_time_limit(Duration::from_millis(25))
        .with_expr(&ast)
        .run(&rules());
    let (cost, best) = Extractor::new(&runner.egraph, AstSize).find_best(runner.roots[0]);
    (cost < original_size).then(|| decode(&best, Id::from(best.as_ref().len() - 1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_smaller_identities() {
        for (source, expected) in [
            ("sin(x)^2 + cos(x)^2", "1"),
            ("cos(x)^2 + sin(x)^2", "1"),
            ("1 - sin(x)^2", "cos(x)^2"),
            ("1 - cos(x)^2", "sin(x)^2"),
            ("cosh(x)^2 - sinh(x)^2", "1"),
            ("tan(x)*cos(x)", "sin(x)"),
            ("sin(x)/cos(x)", "tan(x)"),
            ("ln(exp(x))", "x"),
            ("exp(ln(x))", "x"),
            ("sqrt(x)^2", "x"),
        ] {
            let expr = math::parse_expr(source).unwrap();
            let best = simplify_with_egg(&expr).expect(source);
            assert_eq!(format_expr(&best), expected, "{source}");
        }
    }

    #[test]
    fn preserves_unsupported_and_equal_size_expressions() {
        for source in ["x+y", "foo(x)", "[1, 2; 3, 4]", "0.25*x"] {
            assert!(
                simplify_with_egg(&math::parse_expr(source).unwrap()).is_none(),
                "{source}"
            );
        }
        let large = (0..10).fold(var("x"), |e, _| sum(e.clone(), e));
        assert!(simplify_with_egg(&large).is_none());
    }
}
