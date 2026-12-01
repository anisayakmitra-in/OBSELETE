use obselete::{check, parse, tokenize};

fn check_src(src: &str) -> Result<(), String> {
    let tokens = tokenize(src).map_err(|e| format!("lex: {:?}", e))?;
    let prog = parse(&tokens).map_err(|e| format!("parse: {:?}", e))?;
    check(&prog)
        .map(|_| ())
        .map_err(|e| format!("{:?} at {}:{}", e.kind, e.span.line, e.span.col))
}

#[test]
fn rejects_leaked_linear_fscap() {
    let src = r#"
        leak_cap :: (cap: @FsCap) => quant {
            out 1;
        }
    "#;
    let err = check_src(src).expect_err("leaked @FsCap must fail");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");
}

#[test]
fn rejects_double_use_of_linear_fscap() {
    let src = r#"
        double_use :: (cap: @FsCap) => quant {
            a := cap >> scrub;
            b := cap >> scrub;
            out a + b;
        }
    "#;
    let err = check_src(src).expect_err("double-use of @FsCap must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_use_after_consume_of_linear_handle() {
    let src = r#"
        use_after_scrub :: (cap: @FsCap) => quant {
            @handle := cap;
            handle >> scrub;
            _ := handle;
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("use-after-consume of @handle must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_conditional_branch_consuming_linear_on_one_path() {
    let src = r#"
        partial_consume :: (cap: @FsCap, flag: bool) => quant {
            if flag {
                _ := cap >> scrub;
            }
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("one-sided branch consumption must fail");
    assert!(
        err.contains("LinearValueNotConsumed") || err.contains("LinearBranchMismatch"),
        "unexpected err: {err}"
    );
}

#[test]
fn rejects_linear_field_inside_non_linear_form() {
    let src = r#"
        form BadWrapper {
            cap: @FsCap,
            id: quant,
        }
        apex :: () => quant {
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("linear field in non-linear form must fail");
    assert!(
        err.contains("InvalidCapabilityType") || err.contains("Custom"),
        "unexpected err: {err}"
    );
}
