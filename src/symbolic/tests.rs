use super::*;
use crate::math::{Stmt, parse_stmt};
use crate::model::{Kind, Sheet, calculate};
use crate::xmcd::{export_xmcd, import_xmcd};

fn evaluate(source: &str, env: &Env) -> ResultExpr {
    let Stmt::SymEval { expr, modifiers } = parse_stmt(source)? else {
        return Err("expected symbolic evaluation".into());
    };
    eval_symbolic(&expr, &modifiers, env)
}
fn result(source: &str) -> String {
    format_expr(&evaluate(source, &Env::standard()).unwrap_or_else(|e| panic!("{source}: {e}")))
}
fn check(source: &str, expected: &str) {
    assert_eq!(result(source), expected, "{source}");
}
fn equivalent(source: &str, expected: &str, vars: &[(&str, f64)]) {
    let mut env = Env::standard();
    let value = evaluate(source, &env).unwrap_or_else(|e| panic!("{source}: {e}"));
    for &(x, n) in vars {
        env.vars.insert(x.into(), Binding::Val(Value::num(n)));
    }
    let evaluate = |ast: &Expr| {
        math::eval(ast, &env)
            .unwrap_or_else(|e| panic!("{source}: {}: {e}", format_expr(ast)))
            .real_vec()
            .unwrap()
    };
    let a = evaluate(&value);
    let b = evaluate(&math::parse_expr(expected).unwrap());
    assert_eq!(a.len(), b.len(), "{source}: {}", format_expr(&value));
    for (a, b) in a.into_iter().zip(b) {
        assert!(
            (a - b).abs() < 2e-9 * (1.0 + b.abs()),
            "{source}: {} gives {a}, expected {b}",
            format_expr(&value)
        );
    }
}

#[test]
fn normalization_and_parser() {
    for (source, expected) in [
        ("2*x + 3*x ->", "5*x"),
        ("1/2 + 1/3 →", "5/6"),
        ("6/4 ->", "3/2"),
        ("0.1 + 0.2 ->", "3/10"),
        ("(2*x^2)/(4*x) ->", "x/2"),
        ("sin(x)^2 + cos(x)^2 ->", "1"),
        ("a*x + b*x ->", "x*(a + b)"),
        ("x*x^a ->", "x^(a + 1)"),
        ("(x^a)^b ->", "x^(a*b)"),
        ("x - x + 0*x + 1^x ->", "1"),
        ("sin(π/2) + cos(π) + exp(0) + ln(e) ->", "2"),
        ("exp(ln(x)) + ln(exp(x)) + sqrt(x^2) ->", "3*x"),
        ("π + e ->", "e + π"),
    ] {
        check(source, expected);
    }
    assert!(parse_stmt("a - > b").is_err());
    assert!(matches!(
        parse_stmt("prog(a <- 3; a) ->").unwrap(),
        Stmt::SymEval { .. }
    ));
    check("\"->\" →", "\"->\"");
    check("x = 2 -> solve, x", "2");
    let Stmt::SymEval { modifiers, .. } =
        parse_stmt("x → substitute, x = [1; 2]; float, 6").unwrap()
    else {
        panic!()
    };
    assert_eq!(modifiers.len(), 2);
}

#[test]
fn polynomial_and_rational_operations() {
    for (source, expected) in [
        ("(x + 1)^3 -> expand", "x^3 + 3*x^2 + 3*x + 1"),
        ("(x + 1)^2 -> coeffs, x", "[1; 2; 1]"),
        ("b*x + y + a*x -> collect, x", "(a + b)*x + y"),
        ("2*x^2 + 4*x -> factor", "2*x*(x + 2)"),
        ("x^2 - 9 -> factor", "(x - 3)*(x + 3)"),
        ("x^2 + 5*x + 6 -> factor", "(x + 2)*(x + 3)"),
        ("1/(x^2 - 1) -> parfrac, x", "1/(2*(x - 1)) - 1/(2*(x + 1))"),
        ("1/x + 1/y -> numer", "x + y"),
        ("1/x + 1/y -> denom", "x*y"),
        ("1/x + 1/x^2 -> denom", "x^2"),
        ("2*(1/x+1/y) -> numer", "2*(x + y)"),
        ("(x + 1)^2 -> expand; coeffs, x", "[1; 2; 1]"),
    ] {
        check(source, expected);
    }
    let vars = [("x", 3.0), ("y", 2.0)];
    equivalent("x^3 + y^3 -> factor", "x^3 + y^3", &vars);
    equivalent("x^3 - y^3 -> factor", "x^3 - y^3", &vars);
    equivalent(
        "x^5 + x^4 - 15*x^3 - x^2 + 14*x -> factor",
        "x^5 + x^4 - 15*x^3 - x^2 + 14*x",
        &vars,
    );
    equivalent(
        "(3*x + 2)/((x - 1)^2*(x + 1)) -> parfrac, x",
        "(3*x + 2)/((x - 1)^2*(x + 1))",
        &vars,
    );
    equivalent("1/(x^2-2) -> parfrac, x", "1/(x^2-2)", &vars);
    equivalent("x^2 + 2*x - 1 -> factor", "x^2 + 2*x - 1", &vars);
}

#[test]
fn substitutions_and_numeric_approximations() {
    check("x^2 + 1 -> substitute, x = 3", "10");
    check("x + 2*y -> substitute, x = 2, y = 3", "8");
    check("x + 2*y -> substitute, x = y, y = x", "2*x + y");
    check("π -> float, 5", "3.1416");
    check("sqrt(2) + 1/3 -> float, 6", "1.74755");
    check("x + π/3 -> float, 4", "x + 1.047");
    let mut env = Env::standard();
    env.vars.insert("x".into(), Binding::Val(Value::num(4.0)));
    env.vars.insert("y".into(), Binding::Val(Value::num(5.0)));
    assert_eq!(
        format_expr(&evaluate("x + y -> explicit, x", &env).unwrap()),
        "4 + y"
    );
    assert_eq!(
        format_expr(&evaluate("x + y -> explicit", &env).unwrap()),
        "4 + 5"
    );
    assert_eq!(
        format_expr(&evaluate("x + y -> explicit; simplify", &env).unwrap()),
        "9"
    );
    assert_eq!(format_expr(&evaluate("x -> float, 16", &env).unwrap()), "4");
}

#[test]
fn symbolic_calculus() {
    check("sin(x) -> series, x, 6", "x - x^3/6 + x^5/120");
    check("int(x^2 + cos(x), x) ->", "x^3/3 + sin(x)");
    check("int(x^2, x, 0, 3) ->", "9");
    check("deriv(x^5, x, 2) ->", "20*x^3");
    check("deriv(x^5, x, 0) ->", "x^5");
    let vars = [("x", 0.7), ("a", 2.0), ("b", 3.0)];
    equivalent("deriv(sin(x^2), x) ->", "2*x*cos(x^2)", &vars);
    equivalent("deriv(x^x, x) ->", "x^x*(ln(x)+1)", &vars);
    equivalent(
        "deriv(asin(x) + acos(x) + atan(x), x) ->",
        "1/(1+x^2)",
        &vars,
    );
    equivalent(
        "deriv(tanh(x) + cot(x) + abs(x) + log(x), x) ->",
        "1/cosh(x)^2 - 1/sin(x)^2 + 1 + 1/(x*ln(10))",
        &vars,
    );
    equivalent("exp(x) -> series, x = 1, 3", "e*(1+(x-1)+(x-1)^2/2)", &vars);
    for integrand in [
        "(a*x+b)^3",
        "1/(a*x+b)",
        "e^(a*x)",
        "b^x",
        "sin(a*x+b)",
        "cos(a*x+b)",
        "sec(a*x)^2",
        "sinh(a*x)",
        "cosh(a*x)",
        "1/(a^2+x^2)",
        "1/sqrt(a^2-x^2)",
        "x^4*exp(a*x)",
        "x^3*sin(a*x)",
        "x^2*cos(a*x)",
        "x^4*ln(x)",
    ] {
        equivalent(
            &format!("deriv(int({integrand}, x), x) ->"),
            integrand,
            &vars,
        );
    }
    assert!(evaluate("1/x -> series, x", &Env::standard()).is_err());
}

#[test]
fn solve_and_matrix_algebra() {
    check("x^2 - 5*x + 6 == 0 -> solve, x", "[2; 3]");
    check("x^4 - 5*x^2 + 4 -> solve, x", "[-2; -1; 1; 2]");
    check("(x - 2)^2 -> solve, x", "2");
    check("sqrt(2*x + 1) = 3 -> solve, x", "4");
    check("(x-1)*(x+2)*(x-3) -> solve, x", "[-2; 1; 3]");
    let vars = [("a", 2.0), ("b", 3.0), ("c", 4.0), ("d", 7.0)];
    equivalent("a*x + b == 0 -> solve, x", "-b/a", &vars);
    equivalent("2*exp(a*x + b) == 4 -> solve, x", "(ln(2)-b)/a", &vars);
    equivalent("ln(a*x+b) == c -> solve, x", "(exp(c)-b)/a", &vars);
    check("|[a, b; c, d]| ->", "a*d - b*c");
    check("[a, b; c, d]^T ->", "[a, c; b, d]");
    check("[a, 0; 0, b]^-1 ->", "[1/a, 0; 0, 1/b]");
    check(
        "[a, b; c, d] + [1, 2; 3, 4] ->",
        "[a + 1, b + 2; c + 3, d + 4]",
    );
    check("[a,b; c,d]*[x; y] ->", "[a*x + b*y; c*x + d*y]");
    assert!(evaluate("[1,1;1,1]^-1 ->", &Env::standard()).is_err());
    assert!(evaluate("0/0 ->", &Env::standard()).is_err());
    equivalent(
        "|[a,b,0,1; c,d,0,0; 0,1,a,0; 0,3,7,d]| ->",
        "|[a,b,0,1; c,d,0,0; 0,1,a,0; 0,3,7,d]|",
        &vars,
    );
    equivalent(
        "[a,b,1; c,d,0; 2,3,5]^-1 ->",
        "[a,b,1; c,d,0; 2,3,5]^-1",
        &vars,
    );
}

#[test]
fn transform_tables_and_round_trips() {
    check("sin(w*t) -> laplace, t", "w/(s^2 + w^2)");
    check("sin(w*t) -> laplace, t; invlaplace, s", "sin(t*w)");
    check("δ(t) -> laplace, t", "1");
    check("Φ(t) -> laplace, t", "1/s");
    check("t^3 -> laplace, t, z", "6/z^4");
    check("1/(s-a)^3 -> invlaplace, s", "t^2*exp(a*t)/2");
    check("exp(-a*|t|) -> fourier, t; invfourier, w", "exp(-(a*|t|))");
    check("δ(t-a) -> fourier, t", "exp(-1i*a*w)");
    check("exp(1i*a*t) -> fourier, t", "2*π*δ(w - a)");
    let vars = [("s", 4.0), ("t", 0.3), ("a", 0.4), ("w", 2.0)];
    equivalent(
        "exp(a*t)*cos(w*t) -> laplace, t",
        "(s-a)/((s-a)^2+w^2)",
        &vars,
    );
    equivalent("t^3*exp(a*t) -> laplace, t", "6/(s-a)^4", &vars);
    equivalent(
        "2*exp(a*t)*(sin(w*t)+cos(w*t)) -> laplace, t",
        "2*(w+s-a)/((s-a)^2+w^2)",
        &vars,
    );
    equivalent(
        "exp(a*t)*sin(w*t) -> laplace, t; invlaplace, s",
        "exp(a*t)*sin(w*t)",
        &vars,
    );
    equivalent(
        "1/(s^3-3*s+2) -> invlaplace, s",
        "exp(-2*t)/9-exp(t)/9+t*exp(t)/3",
        &vars,
    );
    equivalent(
        "exp(-a*t^2) -> fourier, t",
        "sqrt(π/a)*exp(-w^2/(4*a))",
        &vars,
    );
    equivalent(
        "exp(-a*t^2) -> fourier, t; invfourier, w",
        "exp(-a*t^2)",
        &vars,
    );
    equivalent("cos(a*t) -> fourier, t; invfourier, w", "cos(a*t)", &vars);
    equivalent("sin(a*t) -> fourier, t; invfourier, w", "sin(a*t)", &vars);
}

#[test]
fn symbolic_sheet_and_xmcd_round_trip() {
    let mut sheet = Sheet::default();
    for (i, s) in [
        "a0 := 2",
        "symbolicValue := a0*x + 1",
        "symbolicValue → substitute, x = 3; float, 6",
        "(x+1)^3 -> expand; coeffs, x",
        "1/2+1/3 ->",
        "int(x^2,x) ->",
        "deriv(x^4, x, 2) ->",
        "r := 1/3",
        "r + 1/2 ->",
    ]
    .iter()
    .enumerate()
    {
        sheet.add(Kind::Math, 20.0, (i * 45) as f32, s);
    }
    let check_sheet = |sheet: &Sheet| {
        let calc = calculate(sheet);
        let mut results = vec![];
        for id in sheet.order() {
            let r = &calc.results[&id];
            assert!(
                r.error.is_none(),
                "{}: {:?}",
                sheet.get(id).unwrap().text,
                r.error
            );
            if let Some(e) = &r.sym_shown {
                results.push(format_expr(e));
            }
        }
        assert_eq!(
            results,
            ["7", "[1; 3; 3; 1]", "5/6", "x^3/3", "12*x^2", "5/6"]
        );
    };
    check_sheet(&sheet);
    let xml = export_xmcd(&sheet);
    assert!(xml.contains("<ml:symEval style=") && xml.contains("<ml:command>"));
    check_sheet(&import_xmcd(&xml).unwrap());
    let xml = r#"<worksheet><regions><region region-id="1" left="0" top="0"><math>
        <ml:symEval><ml:id>x</ml:id><ml:symEvalModifiers><ml:keyword name="substitute">
        <ml:apply><ml:equal/><ml:id>x</ml:id><ml:real>2</ml:real></ml:apply>
        </ml:keyword></ml:symEvalModifiers></ml:symEval></math></region></regions></worksheet>"#;
    let imported = import_xmcd(xml).unwrap();
    let calc = calculate(&imported);
    assert_eq!(
        format_expr(
            calc.results
                .values()
                .next()
                .unwrap()
                .sym_shown
                .as_ref()
                .unwrap()
        ),
        "2"
    );
}

#[test]
fn stage4a_precision_and_series() {
    check(
        "1/7 -> float, 40",
        "0.1428571428571428571428571428571428571429",
    );
    check(
        "sqrt(2) -> float, 40",
        "1.414213562373095048801688724209698078570",
    );
    check(
        "\u{03c0} -> float, 40",
        "3.141592653589793238462643383279502884197",
    );
    check(
        "pi -> float, 40",
        "3.141592653589793238462643383279502884197",
    );
    assert_eq!(result("1/7 -> float, 250").len(), 252);
    let s = result("exp(x) -> series, x, 22");
    assert!(s.contains("51090942171709440000"), "{s}");
}
#[test]
fn stage4a_ztrans() {
    assert_eq!(
        evaluate("a^n -> ztrans, n, z", &Env::standard()).unwrap(),
        simplify(div(var("z"), sub(var("z"), var("a"))))
    );
    check("z/(z-a) -> invztrans, z, n", "a^n");
    check("delta(n) -> ztrans, n", "1");
    equivalent(
        "n*a^n -> ztrans, n, z",
        "a*z/(z-a)^2",
        &[("a", 2.0), ("z", 4.0)],
    );
    equivalent(
        "z/(z-a)^2 -> invztrans, z, n",
        "n*a^(n-1)",
        &[("a", 2.0), ("n", 4.0)],
    );
    assert!(result("1/(z-a) -> invztrans, z, n").contains("delta"));
    equivalent(
        "sin(w*n) -> ztrans, n, z",
        "z*sin(w)/(z^2-2*z*cos(w)+1)",
        &[("w", 0.3), ("z", 4.0)],
    );
    check("n -> ztrans, n", "z/(z - 1)^2");
}
#[test]
fn stage4a_symbolic_matrix() {
    let a = Expr::Matrix(vec![
        vec![var("a"), n(1), n(0), n(0)],
        vec![n(0), var("b"), n(1), n(0)],
        vec![n(0), n(0), var("c"), n(1)],
        vec![n(0), n(0), n(0), var("d")],
    ]);
    let Expr::Matrix(rows) = &a else {
        unreachable!()
    };
    assert_eq!(
        simplify(algebra::determinant(rows)),
        simplify(product([var("a"), var("b"), var("c"), var("d")]))
    );
    let inverse = algebra::matrix_power(&a, &n(-1)).unwrap();
    let identity = algebra::matrix_binary('*', &a, &inverse).unwrap();
    assert_eq!(
        identity,
        Expr::Matrix(
            (0..4)
                .map(|i| (0..4).map(|j| n(i64::from(i == j))).collect())
                .collect()
        )
    );
}

#[test]
fn egg_symbolic_identities() {
    for (source, expected) in [
        ("sin(x)^2 + cos(x)^2 -> simplify", "1"),
        ("cosh(x)^2 - sinh(x)^2 -> simplify", "1"),
        ("ln(exp(x)) -> simplify", "x"),
        ("tan(x) * cos(x) -> simplify", "sin(x)"),
    ] {
        check(source, expected);
    }
}
