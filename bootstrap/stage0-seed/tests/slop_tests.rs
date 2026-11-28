use obselete::slop_filter::analyze_slop;
use obselete::{parse, tokenize};

#[test]
fn test_slop_filter_rejects_hallucinated_forwarding_chain() {
    // Trivial pass-through forwarding boilerplate with 0 substantive operations
    let source = r#"
        fn pass_through(x: i32) -> i32 {
            let a = x;
            let b = a;
            let c = b;
            let d = c;
            let e = d;
            return e;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    
    // Minimum density threshold 0.30
    let err = analyze_slop(&program, 0.30).expect_err("should reject low density slop");
    assert!(err.score < 0.30);
    assert!(err.message.contains("Low information density"));
}

#[test]
fn test_slop_filter_accepts_dense_substantive_code() {
    let source = r#"
        fn compute(n: i32) -> i32 {
            if n <= 1 {
                return n;
            } else {
                return (n * 3) + 7;
            }
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let metrics = analyze_slop(&program, 0.30).expect("dense code should pass");
    assert!(metrics.density >= 0.30);
}
