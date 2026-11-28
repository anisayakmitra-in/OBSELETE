use obselete::{check, parse, tokenize};

#[test]
fn test_sovereign_types_quant_strand_tik() {
    let src = r#"
        fn verify_system(id: quant, location: strand, is_valid: tik) -> quant {
            if is_valid {
                return id + 1;
            } else {
                return id;
            }
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert!(check(&ast).is_ok());
}

#[test]
fn test_polar_opposite_types_still_hunk_sink_single() {
    let src = r#"
        fn polar_test(path_still: still, data_hunk: hunk, low_prec: sink, high_prec: single) -> sink {
            return low_prec;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert!(check(&ast).is_ok());
}
