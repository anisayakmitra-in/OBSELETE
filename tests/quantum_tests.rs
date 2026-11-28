use obselete::{check, parse, tokenize, TypeErrorKind};

#[test]
fn test_qubit_no_cloning_theorem_enforced() {
    // Quantum physics forbids cloning a qubit: measuring twice or using twice must fail
    let src = r#"
        fn illegal_quantum_clone(q: qubit) -> bool {
            let m1 = q_measure(q);
            let m2 = q_measure(q);
            return m1;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let err = check(&ast).expect_err("should violate quantum no-cloning theorem");
    match err.kind {
        TypeErrorKind::LinearValueUsedAfterMove(name) => assert_eq!(name, "q"),
        other => panic!("expected LinearValueUsedAfterMove for qubit, found {:?}", other),
    }
}

#[test]
fn test_qubit_single_measurement_succeeds() {
    let src = r#"
        fn quantum_entangle_and_measure(q: qubit) -> bool {
            let res = q_measure(q);
            return res;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert!(check(&ast).is_ok());
}
