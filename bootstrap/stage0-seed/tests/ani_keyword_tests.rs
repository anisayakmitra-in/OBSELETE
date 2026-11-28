use obselete::{check, compile_to_bytecode, parse, run_vm, tokenize, emit_nox_binary, emit_non_binary};
use obselete::vm::VmValue;

#[test]
fn test_ani_keyword_replaces_fn() {
    let src = r#"
        ani calculate_sovereign(a: quant, b: quant) -> quant {
            return a * b + 10;
        }

        ani main() -> quant {
            return calculate_sovereign(6, 7);
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();

    assert_eq!(res, VmValue::Int(52));
}

#[test]
fn test_ani_with_nexus_and_apex_entry_points() {
    let src_nexus = r#"
        ani nexus() -> quant {
            let secret = 777;
            return secret;
        }
    "#;
    let tokens = tokenize(src_nexus).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    assert_eq!(res, VmValue::Int(777));

    // Also verify native nox and non emission with nexus
    assert!(emit_nox_binary(&typed).is_ok());
    assert!(emit_non_binary(&typed).is_ok());
}

#[test]
fn test_ani_with_primordial_and_sovereign_types() {
    let src = r#"
        ani apex() -> quant {
            let entropy: quant = nyx();
            let wiped: quant = lethes(entropy);
            return wiped + 100;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    assert_eq!(res, VmValue::Int(100));
}

#[test]
fn test_pure_sovereign_syntax_with_emit_and_tik() {
    let src = r#"
        ani apex() -> quant {
            let is_valid: tik = tik;
            if is_valid {
                emit 888;
            } else {
                emit 0;
            }
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    assert_eq!(res, VmValue::Int(888));
}

#[test]
fn test_sovereign_classic_keywords_form_prism() {
    let src = r#"
        form Point {
            x: quant,
            y: quant,
        }

        prism Color {
            Red,
            Green,
            Blue,
        }

        ani main() -> quant {
            let limit: quant = 100;
            emit limit;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert_eq!(ast.items.len(), 3);
}
