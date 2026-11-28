use obselete::{check, parse, tokenize};

#[test]
fn test_sovereign_types_quant_rasta_tik() {
    let src = r#"
        fn verify_system(id: quant, location: rasta, is_valid: tik) -> quant {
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
