use obselete::{check, parse, tokenize};

#[test]
fn test_primordial_chthonic_primitives_in_semantic_checker() {
    let src = r#"
        fn underworld_gateway(entropy: quant) -> quant {
            // nyx: primordial randomness, lethes: oblivion memory wipe
            let oblivion = lethes(entropy);
            let secret = nyx();
            return oblivion + secret;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert!(check(&ast).is_ok());
}

#[test]
fn test_primordial_panic_moros_and_hypnos() {
    let src = r#"
        fn existential_handler(is_doomed: tik) -> quant {
            if is_doomed {
                moros("fatal doom reached");
                return 0;
            } else {
                hypnos(10);
                return 1;
            }
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert!(check(&ast).is_ok());
}
