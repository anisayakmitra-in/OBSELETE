use obselete::{check, parse, tokenize, compile_to_bytecode, run_vm};
use obselete::vm::VmValue;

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

#[test]
fn test_primordial_vm_execution_entropy_and_oblivion() {
    let src = r#"
        fn main() -> quant {
            let entropy = 9999;
            let oblivion = lethes(entropy);
            let secret = nyx();
            let zero_leaks = tears();
            return oblivion + zero_leaks + secret;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let result = run_vm(&bc).unwrap();

    match result {
        VmValue::Int(val) => {
            assert!(val > 0, "nyx() should return positive entropy");
        }
        _ => panic!("Expected Int from primordial VM execution"),
    }
}

#[test]
fn test_primordial_vm_chaos_and_shroud() {
    let src = r#"
        fn main() -> quant {
            let base = 500;
            let perturbed = chaos(base);
            return perturbed;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let result = run_vm(&bc).unwrap();

    match result {
        VmValue::Int(val) => {
            assert_ne!(val, 0);
        }
        _ => panic!("Expected Int from chaos VM execution"),
    }
}

#[test]
fn test_primordial_vm_moros_doom_failure() {
    let src = r#"
        fn main() -> quant {
            moros("fatal terminal judgment");
            return 42;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let err = run_vm(&bc).unwrap_err();

    assert!(err.message.contains("CHTHONIC DOOM (moros)"));
    assert!(err.message.contains("fatal terminal judgment"));
}
