use obselete::diagnostics::{envelope_to_json, Diagnostic, Severity};
use obselete::json::parse_json;
use obselete::{check, check_recovering, parse, parse_recovering, tokenize, tokenize_all};

#[test]
fn diagnostics_caret_rendering_and_json_envelope() {
    let src = "apex :: () => quant {\n    x := 1 ~ 2;\n    out x;\n}\n";
    let (_tokens, lex_errs) = tokenize_all(src);
    assert_eq!(lex_errs.len(), 1);

    let diag = Diagnostic::from_lex_error("examples/bad.obs", src, &lex_errs[0]);
    assert_eq!(diag.code, "OBS-E0001");
    assert_eq!(diag.severity, Severity::Error);
    assert_eq!(diag.line, 2);
    assert_eq!(diag.col, 12);

    let rendered = diag.render_human(Some(src));
    assert!(rendered.contains("error[OBS-E0001]"), "{}", rendered);
    assert!(rendered.contains("examples/bad.obs:2:12"), "{}", rendered);
    assert!(rendered.contains("x := 1 ~ 2;"), "{}", rendered);
    assert!(rendered.contains("^"), "{}", rendered);
    assert!(rendered.contains("use ':~' for mutable binding"), "{}", rendered);

    let env = envelope_to_json("check", false, &[diag], None);
    let parsed = parse_json(&env.to_pretty_string()).expect("valid envelope json");
    assert_eq!(
        parsed.get("version").and_then(|v| v.as_str()),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(parsed.get("command").and_then(|v| v.as_str()), Some("check"));
    assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(false));
    let diags = parsed
        .get("diagnostics")
        .and_then(|d| d.as_array())
        .expect("diagnostics array");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].get("code").and_then(|v| v.as_str()), Some("OBS-E0001"));
    assert!(parsed.get("result").is_some_and(|r| r.is_null()));
}

#[test]
fn multi_error_recovery_lex_parse_semantic() {
    // 1. Multiple lexer errors
    let bad_lex = "apex :: () => quant { a := 1 ~ 2; b := 3 $ 4; out 0; }";
    assert!(tokenize(bad_lex).is_err());
    let (_toks, lex_errs) = tokenize_all(bad_lex);
    assert!(
        lex_errs.len() >= 2,
        "expected >=2 lex errors, got {:?}",
        lex_errs
    );

    // 2. Multiple parser errors across statements and functions
    let bad_parse = r#"
        first :: () => quant {
            x := ;
            y := 1 + ;
            out 1;
        }
        second :: () => quant {
            z := ;
            out 2;
        }
    "#;
    let tokens = tokenize(bad_parse).expect("valid tokens");
    assert!(parse(&tokens).is_err());
    let (prog, parse_errs) = parse_recovering(&tokens);
    assert!(
        parse_errs.len() >= 3,
        "expected >=3 parse errors, got {:?}",
        parse_errs
    );
    assert_eq!(prog.items.len(), 2, "both functions should still recover");

    // 3. Multiple semantic errors across statements
    let bad_sem = r#"
        broken :: (q: qubit) => quant {
            x := unknown_a + 1;
            y := unknown_b + 2;
            out tik;
        }
    "#;
    let sem_tokens = tokenize(bad_sem).expect("tokens");
    let sem_ast = parse(&sem_tokens).expect("ast");
    assert!(check(&sem_ast).is_err());
    let (_typed, type_errs) = check_recovering(&sem_ast);
    assert!(
        type_errs.len() >= 3,
        "expected >=3 semantic errors (2 undefined + 1 linear unconsumed + return mismatch), got {:?}",
        type_errs
    );
}
