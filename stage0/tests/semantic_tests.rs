use obselete::{check, parse, tokenize, TypeErrorKind};

#[test]
fn test_semantic_scope_undefined_variable_error() {
    let source = r#"
        fn test_scope() -> i32 {
            let x: i32 = 10;
            return y;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let err = check(&program).expect_err("should fail with undefined symbol");

    match err.kind {
        TypeErrorKind::UndefinedSymbol(name) => assert_eq!(name, "y"),
        other => panic!("expected UndefinedSymbol error, found {:?}", other),
    }
}

#[test]
fn test_semantic_scope_defined_variable_success() {
    let source = r#"
        fn test_scope() -> i32 {
            let x: i32 = 10;
            return x;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("scope check should succeed");
    assert_eq!(typed.functions.len(), 1);
    assert_eq!(typed.functions[0].name, "test_scope");
}

#[test]
fn test_semantic_return_type_mismatch() {
    let source = r#"
        fn mismatch() -> bool {
            let x: i32 = 10;
            return x;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let err = check(&program).expect_err("should fail with return type mismatch");

    match err.kind {
        TypeErrorKind::TypeMismatch { expected, found } => {
            assert_eq!(expected, obselete::SemType::Bool);
            assert_eq!(found, obselete::SemType::I32);
        }
        other => panic!("expected TypeMismatch error, found {:?}", other),
    }
}

#[test]
fn test_semantic_binary_op_type_mismatch() {
    let source = r#"
        fn bad_op() -> i32 {
            let res = 10 + true;
            return 0;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let err = check(&program).expect_err("should fail with binary op type mismatch");

    match err.kind {
        TypeErrorKind::TypeMismatch { expected, found } => {
            assert_eq!(expected, obselete::SemType::I32);
            assert_eq!(found, obselete::SemType::Bool);
        }
        other => panic!("expected TypeMismatch error, found {:?}", other),
    }
}

#[test]
fn test_semantic_cannot_assign_to_immutable_variable() {
    let source = r#"
        fn test_mut() -> i32 {
            let x: i32 = 10;
            x = 20;
            return x;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let err = check(&program).expect_err("should fail assigning to immutable variable");

    match err.kind {
        TypeErrorKind::CannotAssignImmutable(name) => assert_eq!(name, "x"),
        other => panic!("expected CannotAssignImmutable error, found {:?}", other),
    }
}

#[test]
fn test_semantic_assign_to_mutable_variable_succeeds() {
    let source = r#"
        fn test_mut() -> i32 {
            let mut x: i32 = 10;
            x = 20;
            return x;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("mutable assignment should succeed");
    assert_eq!(typed.functions.len(), 1);
}

#[test]
fn test_semantic_linear_unconsumed_error() {
    let source = r#"
        fn test_linear(buf: linear Buffer) -> bool {
            let x = 10;
            return true;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let err = check(&program).expect_err("linear parameter must be consumed");

    match err.kind {
        TypeErrorKind::LinearValueNotConsumed(name) => assert_eq!(name, "buf"),
        other => panic!("expected LinearValueNotConsumed error, found {:?}", other),
    }
}

#[test]
fn test_semantic_linear_use_after_move_error() {
    let source = r#"
        actor Worker {
            msg Work(b: linear Buffer)
        }

        fn test_double_consume(buf: linear Buffer, worker: Worker) -> bool {
            send worker, buf;
            send worker, buf;
            return true;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let err = check(&program).expect_err("linear parameter cannot be sent twice");

    match err.kind {
        TypeErrorKind::LinearValueUsedAfterMove(name) => assert_eq!(name, "buf"),
        other => panic!("expected LinearValueUsedAfterMove error, found {:?}", other),
    }
}

#[test]
fn test_semantic_linear_consumed_exactly_once_succeeds() {
    let source = r#"
        actor Worker {
            msg Work(b: linear Buffer)
        }

        fn test_valid_consume(buf: linear Buffer, worker: Worker) -> bool {
            send worker, buf;
            return true;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("linear consumed once should succeed");
    assert_eq!(typed.functions.len(), 1);
}

#[test]
fn test_semantic_full_obselete_program_check() {
    let source = r#"
        @mode concurrent

        actor NetworkManager {
            msg Forward(packet: linear Packet)
        }

        fn process(data: linear Packet, manager: NetworkManager) -> i32 {
            region local_arena {
                let mut status: i32 = 0;
                send manager, data;
                status = 200;
            }
            return 200;
        }

        fn main() -> i32 {
            return 0;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("full program semantic check should succeed");

    assert_eq!(typed.functions.len(), 2);
    assert_eq!(typed.functions[0].name, "process");
    assert_eq!(typed.functions[0].ret_type, obselete::SemType::I32);
    assert_eq!(typed.functions[1].name, "main");
    assert_eq!(typed.functions[1].ret_type, obselete::SemType::I32);
}
