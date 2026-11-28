use obselete::tokenize;
use obselete::parser::parse_expr;
use obselete::ast::{BinaryOp, ExprKind, UnaryOp};

#[test]
fn test_pratt_parser_precedence_multiplication_over_addition() {
    let tokens = tokenize("1 + 2 * 3").expect("lexing failed");
    let expr = parse_expr(&tokens).expect("parsing failed");

    // Expected: 1 + (2 * 3)
    match expr.kind {
        ExprKind::Binary { op, left, right } => {
            assert_eq!(op, BinaryOp::Add);
            assert!(matches!(left.kind, ExprKind::Int { ref raw, .. } if raw == "1"));
            match right.kind {
                ExprKind::Binary { op: r_op, left: r_left, right: r_right } => {
                    assert_eq!(r_op, BinaryOp::Mul);
                    assert!(matches!(r_left.kind, ExprKind::Int { ref raw, .. } if raw == "2"));
                    assert!(matches!(r_right.kind, ExprKind::Int { ref raw, .. } if raw == "3"));
                }
                other => panic!("expected binary mul on right, found {:?}", other),
            }
        }
        other => panic!("expected binary add, found {:?}", other),
    }
}

#[test]
fn test_pratt_parser_parentheses_grouping() {
    let tokens = tokenize("(1 + 2) * 3").expect("lexing failed");
    let expr = parse_expr(&tokens).expect("parsing failed");

    // Expected: (1 + 2) * 3
    match expr.kind {
        ExprKind::Binary { op, left, right } => {
            assert_eq!(op, BinaryOp::Mul);
            match left.kind {
                ExprKind::Binary { op: l_op, left: l_left, right: l_right } => {
                    assert_eq!(l_op, BinaryOp::Add);
                    assert!(matches!(l_left.kind, ExprKind::Int { ref raw, .. } if raw == "1"));
                    assert!(matches!(l_right.kind, ExprKind::Int { ref raw, .. } if raw == "2"));
                }
                other => panic!("expected binary add on left, found {:?}", other),
            }
            assert!(matches!(right.kind, ExprKind::Int { ref raw, .. } if raw == "3"));
        }
        other => panic!("expected binary mul, found {:?}", other),
    }
}

#[test]
fn test_pratt_parser_unary_and_postfix_call_and_member() {
    let tokens = tokenize("!foo.bar(42, true)").expect("lexing failed");
    let expr = parse_expr(&tokens).expect("parsing failed");

    // Expected: ! ( (foo.bar) (42, true) )
    match expr.kind {
        ExprKind::Unary { op, expr: inner } => {
            assert_eq!(op, UnaryOp::Not);
            match inner.kind {
                ExprKind::Call { callee, args } => {
                    assert_eq!(args.len(), 2);
                    match callee.kind {
                        ExprKind::MemberAccess { target, field } => {
                            assert!(matches!(target.kind, ExprKind::Ident(ref s) if s == "foo"));
                            assert_eq!(field, "bar");
                        }
                        other => panic!("expected member access, found {:?}", other),
                    }
                }
                other => panic!("expected call expr, found {:?}", other),
            }
        }
        other => panic!("expected unary not, found {:?}", other),
    }
}

#[test]
fn test_parse_statements_and_regions() {
    let source = r#"
        {
            let x = 10;
            let mut count: u64 = 42u64;
            region arena {
                let temp = x + count;
            }
            return count;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let block = obselete::parser::parse_block(&tokens).expect("parsing block failed");

    assert_eq!(block.stmts.len(), 4);

    // 1. let x = 10;
    match &block.stmts[0] {
        obselete::ast::Stmt::Let { name, is_mut, ty, value, .. } => {
            assert_eq!(name, "x");
            assert!(!is_mut);
            assert!(ty.is_none());
            assert!(value.is_some());
        }
        other => panic!("expected let stmt, found {:?}", other),
    }

    // 2. let mut count: u64 = 42u64;
    match &block.stmts[1] {
        obselete::ast::Stmt::Let { name, is_mut, ty, value, .. } => {
            assert_eq!(name, "count");
            assert!(is_mut);
            assert_eq!(ty, &Some(obselete::ast::Type::Named("u64".into())));
            assert!(value.is_some());
        }
        other => panic!("expected let mut stmt, found {:?}", other),
    }

    // 3. region arena { let temp = x + count; }
    match &block.stmts[2] {
        obselete::ast::Stmt::Region { name, body, .. } => {
            assert_eq!(name, "arena");
            assert_eq!(body.stmts.len(), 1);
        }
        other => panic!("expected region stmt, found {:?}", other),
    }

    // 4. return count;
    match &block.stmts[3] {
        obselete::ast::Stmt::Return { value, .. } => {
            assert!(value.is_some());
        }
        other => panic!("expected return stmt, found {:?}", other),
    }
}

#[test]
fn test_parse_if_else_expression() {
    let source = r#"
        if count > 0 {
            true
        } else {
            false
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let expr = parse_expr(&tokens).expect("parsing if expr failed");

    match expr.kind {
        ExprKind::If { cond, then_branch, else_branch } => {
            assert!(matches!(cond.kind, ExprKind::Binary { op: BinaryOp::Gt, .. }));
            assert_eq!(then_branch.stmts.len(), 1);
            assert!(else_branch.is_some());
            assert_eq!(else_branch.unwrap().stmts.len(), 1);
        }
        other => panic!("expected if expr, found {:?}", other),
    }
}

#[test]
fn test_parse_match_expression() {
    let source = r#"
        match state {
            0 => false,
            1 => true,
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let expr = parse_expr(&tokens).expect("parsing match expr failed");

    match expr.kind {
        ExprKind::Match { target, arms } => {
            assert!(matches!(target.kind, ExprKind::Ident(ref s) if s == "state"));
            assert_eq!(arms.len(), 2);
        }
        other => panic!("expected match expr, found {:?}", other),
    }
}

#[test]
fn test_parse_concurrency_spawn_and_send() {
    let tokens_spawn = tokenize("spawn Worker").expect("lexing failed");
    let expr_spawn = parse_expr(&tokens_spawn).expect("parsing spawn failed");
    assert!(matches!(expr_spawn.kind, ExprKind::Spawn(_)));

    let tokens_send = tokenize("send target, msg").expect("lexing failed");
    let expr_send = parse_expr(&tokens_send).expect("parsing send failed");
    assert!(matches!(expr_send.kind, ExprKind::Send { .. }));
}

#[test]
fn test_parse_declarations_fn_actor_pragma() {
    let source = r#"
        @mode concurrent

        struct Point {
            x: i32,
            y: i32,
        }

        fn add(a: i32, b: i32) -> i32 {
            return a + b;
        }

        actor Worker {
            msg Work(data: linear Buffer)
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = obselete::parse(&tokens).expect("parsing program failed");

    assert_eq!(program.items.len(), 4);

    // 1. @mode concurrent
    match &program.items[0] {
        obselete::ast::Item::ModePragma { mode, .. } => assert_eq!(mode, "concurrent"),
        other => panic!("expected mode pragma, found {:?}", other),
    }

    // 2. struct Point
    match &program.items[1] {
        obselete::ast::Item::TypeDecl(obselete::ast::TypeDecl::Struct { name, fields, .. }) => {
            assert_eq!(name, "Point");
            assert_eq!(fields.len(), 2);
        }
        other => panic!("expected struct decl, found {:?}", other),
    }

    // 3. fn add
    match &program.items[2] {
        obselete::ast::Item::Function(func) => {
            assert_eq!(func.name, "add");
            assert_eq!(func.params.len(), 2);
            assert_eq!(func.ret_type, Some(obselete::ast::Type::Named("i32".into())));
        }
        other => panic!("expected function, found {:?}", other),
    }

    // 4. actor Worker
    match &program.items[3] {
        obselete::ast::Item::Actor(act) => {
            assert_eq!(act.name, "Worker");
            assert_eq!(act.handlers.len(), 1);
            assert_eq!(act.handlers[0].name, "Work");
            assert!(act.handlers[0].params[0].is_linear);
        }
        other => panic!("expected actor, found {:?}", other),
    }
}

#[test]
fn test_parse_realistic_obselete_full_program() {
    let source = r#"
        @mode concurrent

        actor Server {
            port: i32,
            msg Handle(payload: linear Packet) {
                region session_arena {
                    let mut processed = false;
                    let worker = spawn Worker;
                    send worker, msg;
                    processed = true;
                }
            }
        }

        fn main() -> i32 {
            let s = spawn Server;
            let status = if 10 > 5 {
                1
            } else {
                0
            };
            return status;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = obselete::parse(&tokens).expect("parsing realistic program failed");

    assert_eq!(program.items.len(), 3);

    // 1. Pragma
    match &program.items[0] {
        obselete::ast::Item::ModePragma { mode, .. } => assert_eq!(mode, "concurrent"),
        other => panic!("expected pragma, found {:?}", other),
    }

    // 2. Actor Server
    match &program.items[1] {
        obselete::ast::Item::Actor(act) => {
            assert_eq!(act.name, "Server");
            assert_eq!(act.state.len(), 1);
            assert_eq!(act.state[0].name, "port");
            assert_eq!(act.handlers.len(), 1);
            assert_eq!(act.handlers[0].name, "Handle");
            assert!(act.handlers[0].body.is_some());
        }
        other => panic!("expected actor, found {:?}", other),
    }

    // 3. fn main
    match &program.items[2] {
        obselete::ast::Item::Function(func) => {
            assert_eq!(func.name, "main");
            assert_eq!(func.ret_type, Some(obselete::ast::Type::Named("i32".into())));
            assert_eq!(func.body.stmts.len(), 3);
        }
        other => panic!("expected function, found {:?}", other),
    }
}
