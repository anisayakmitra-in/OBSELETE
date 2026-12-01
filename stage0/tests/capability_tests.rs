use obselete::{check, parse, tokenize, TypeErrorKind};

#[test]
fn test_unauthorized_io_without_capability_fails() {
    let src = r#"
        fn exfiltrate(data: string) -> i32 {
            net_send(data);
            return 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    let err = check(&program).expect_err("should fail without NetworkCap");
    match err.kind {
        TypeErrorKind::MissingCapability(cap) => assert_eq!(cap, "NetworkCap"),
        other => panic!("expected MissingCapability, found {:?}", other),
    }
}

#[test]
fn test_authorized_io_with_linear_capability_succeeds() {
    let src = r#"
        fn send_safe(data: string, cap: linear NetworkCap) -> i32 {
            net_send(data, cap);
            return 200;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    assert!(check(&program).is_ok());
}

#[test]
fn test_io_with_non_linear_capability_fails() {
    let src = r#"
        fn send_invalid(data: string, cap: NetworkCap) -> i32 {
            net_send(data, cap);
            return 200;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    let err = check(&program).expect_err("should fail with non-linear capability");
    match err.kind {
        TypeErrorKind::InvalidCapabilityType(cap) => assert_eq!(cap, "NetworkCap"),
        other => panic!("expected InvalidCapabilityType, found {:?}", other),
    }
}
