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

#[test]
fn test_parse_loops_const_type_alias() {
    let source = r#"
        canon BASE : quant = 40;
        axiom Score = quant;

        apex :: () => Score {
            acc :~ BASE;
            scan i over 1..6 {
                if (i % 2) == 0 {
                    continue;
                }
                acc += i;
            }
            spin acc < 100 {
                acc = (acc & 255) | ((1 << 2) ^ 1);
                break;
            }
            out acc;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = obselete::parse(&tokens).expect("parsing failed");
    assert_eq!(program.items.len(), 3);
    assert!(matches!(program.items[0], obselete::ast::Item::Const(_)));
    assert!(matches!(
        program.items[1],
        obselete::ast::Item::TypeDecl(obselete::ast::TypeDecl::Alias { .. })
    ));
    if let obselete::ast::Item::Function(f) = &program.items[2] {
        assert!(matches!(f.body.stmts[1], obselete::ast::Stmt::For { .. }));
        assert!(matches!(f.body.stmts[2], obselete::ast::Stmt::While { .. }));
    } else {
        panic!("expected function");
    }
}

#[test]
fn test_parse_pipe_call_precedence() {
    let tokens = tokenize("4 >> step_a(1) >> step_b(2)").expect("lexing failed");
    let expr = parse_expr(&tokens).expect("parsing failed");
    match expr.kind {
        ExprKind::Call { callee, args } => {
            assert!(matches!(callee.kind, ExprKind::Ident(ref s) if s == "step_b"));
            assert_eq!(args.len(), 2);
            assert!(matches!(args[1].kind, ExprKind::Int { ref raw, .. } if raw == "2"));
            match &args[0].kind {
                ExprKind::Call {
                    callee: inner_callee,
                    args: inner_args,
                } => {
                    assert!(matches!(inner_callee.kind, ExprKind::Ident(ref s) if s == "step_a"));
                    assert_eq!(inner_args.len(), 2);
                    assert!(matches!(inner_args[0].kind, ExprKind::Int { ref raw, .. } if raw == "4"));
                    assert!(matches!(inner_args[1].kind, ExprKind::Int { ref raw, .. } if raw == "1"));
                }
                other => panic!("expected inner call, found {:?}", other),
            }
        }
        other => panic!("expected outer call, found {:?}", other),
    }
}

#[test]
fn test_parse_form_impl_prism_match_try() {
    let source = r#"
        form Point { x: quant, y: quant }
        prism Shape { Circle(quant), Rect(quant, quant), Unit }
        impl Point {
            new :: (x: quant, y: quant) => Point {
                out Point { x: x, y: y };
            }
            bump :: (mut self, dx: quant) => quant {
                self.x += dx;
                out self.x;
            }
        }
        apply_op :: (p: mut Point, s: Shape) => Result<quant, strand> {
            v := parse_pos(p.x)?;
            out match s {
                Shape::Circle(r) => {
                    p.x = r;
                    Result::Ok(v + r)
                },
                _ => Result::Ok(v),
            };
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = obselete::parse(&tokens).expect("parsing failed");
    assert_eq!(program.items.len(), 4);
    assert!(matches!(program.items[2], obselete::ast::Item::Impl(_)));
}

#[test]
fn test_parse_arrays_closures_and_nested_generics() {
    let source = r#"
        apply :: (f: fn(quant) => quant, items: Vec<Result<quant, strand>>) => quant {
            arr :~ [10, 20, 30];
            empty := [];
            arr[1] = 32;
            g := |n: quant| => quant { out n + 1; };
            h := || => 42;
            m : Map<strand, Option<Vec<quant>>> :~ map_new();
            out f(arr[1]) + g(1) + h();
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = obselete::parse(&tokens).expect("parsing nested generics & closures failed");
    assert_eq!(program.items.len(), 1);
    if let obselete::ast::Item::Function(f) = &program.items[0] {
        assert!(matches!(
            f.params[0].ty,
            obselete::ast::Type::Function { .. }
        ));
        assert!(matches!(
            f.params[1].ty,
            obselete::ast::Type::Generic { ref name, .. } if name == "Vec"
        ));
    } else {
        panic!("expected function");
    }
}

#[test]
fn test_parse_use_qualified_paths_and_json_roundtrip() {
    let source = r#"
        /// Module docstring
        use "./helper.obs";
        use "./other.obs" as h;
        use vault::math;
        use vault::strand as st;

        apex :: () => quant {
            x := h::compute(1);
            y := math::abs_val(-2);
            out x + y;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = obselete::parse(&tokens).expect("parsing failed");
    assert_eq!(program.items.len(), 5);
    let json = obselete::ast::program_to_json(&program, "test.obs", source);
    let items = json.get("items").and_then(|v| v.as_array()).expect("items array");
    assert_eq!(items.len(), 5);
    assert_eq!(items[0].get("kind").and_then(|v| v.as_str()), Some("use"));
    assert_eq!(items[2].get("target").and_then(|v| v.as_str()), Some("vault::math"));
}

#[test]
fn test_parse_recovering_blocks_paths_local_canon_and_doc_comments() {
    let source = r#"
        form Point { x: quant }
        prism Res { Ok(quant), Err(strand) }
        impl Point {
            ping :: (x: quant) => quant {
                out x;
            }
        }
        make_ok :: (v: quant) => Res {
            /// comment inside body
            Point::ping(v);
            /// doc before local canon
            canon OFFSET : quant = 42;
            Res::Ok(v + OFFSET)
        }
        trailing_doc :: () => quant {
            out 0;
            /// trailing doc before brace
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let strict_prog = obselete::parse(&tokens).expect("strict parse failed");
    let (rec_prog, errs) = obselete::parse_recovering(&tokens);
    assert!(errs.is_empty(), "expected 0 recovery errors, got {:?}", errs);
    assert_eq!(rec_prog.items.len(), 5);
    assert_eq!(rec_prog, strict_prog);
}

#[test]
fn test_parse_recovering_missing_rbrace_recovery_and_generic_fn() {
    let source = r#"
        first :: () => quant {
            x := 1;
        /// doc for second
        second :: () => quant {
            out 2;
        }
        third :: () => quant {
            y := 3;
        id<T> :: (v: T) => T {
            out v;
        }
        fourth :: () => quant {
            z := 4;
        canon G : quant = 9;
        fifth :: () => quant {
            out G;
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let (prog, errs) = obselete::parse_recovering(&tokens);
    assert_eq!(errs.len(), 3, "expected 3 Expected RBrace errors, got {:?}", errs);
    for err in &errs {
        assert!(err.message.contains("Expected RBrace"), "unexpected error: {:?}", err);
    }
    assert_eq!(prog.items.len(), 6, "expected 6 items, got {:?}", prog.items);
    if let obselete::ast::Item::Function(second) = &prog.items[1] {
        assert_eq!(second.name, "second");
        assert_eq!(second.doc.as_deref(), Some("doc for second"));
    } else {
        panic!("expected second function at index 1");
    }
    if let obselete::ast::Item::Function(id_fn) = &prog.items[3] {
        assert_eq!(id_fn.name, "id");
        assert_eq!(id_fn.type_params, vec!["T".to_string()]);
    } else {
        panic!("expected id function at index 3");
    }
    if let obselete::ast::Item::Function(fourth) = &prog.items[4] {
        assert_eq!(fourth.name, "fourth");
        assert_eq!(fourth.body.stmts.len(), 2);
    } else {
        panic!("expected fourth function at index 4");
    }

    // Also test synchronize_stmt recovery across broken statements before Point::ping(1); and missing RBrace + id<T>
    let sync_src = r#"
        bad_then_path :: () => quant {
            x := ;
            Point::ping(1);
            out 0;
        }
        bad_then_missing_rbrace :: () => quant {
            x := ;
        id<T> :: (v: T) => T {
            out v;
        }
    "#;
    let sync_tokens = tokenize(sync_src).expect("lexing failed");
    let (sync_prog, sync_errs) = obselete::parse_recovering(&sync_tokens);
    assert_eq!(sync_prog.items.len(), 3);
    assert!(
        sync_errs.iter().any(|e| e.message.contains("Expected RBrace")),
        "expected Expected RBrace error in {:?}",
        sync_errs
    );
    if let obselete::ast::Item::Function(f0) = &sync_prog.items[0] {
        assert_eq!(f0.body.stmts.len(), 2, "Point::ping(1) and out 0 should be recovered");
    } else {
        panic!("expected first function");
    }
}

#[test]
fn test_parse_impl_nested_generic_target() {
    let source = r#"
        impl Box<Vec<T>> {
            len :: (self) => quant { out 0; }
        }
        impl<T> Box<Vec<T>> {
            get :: (self) => quant { out 1; }
        }
        impl mod::Box<Option<Vec<quant>>> {
            ping :: () => quant { out 2; }
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let strict_prog = obselete::parse(&tokens).expect("strict parse failed");
    let (rec_prog, errs) = obselete::parse_recovering(&tokens);
    assert!(errs.is_empty(), "expected 0 errors, got {:?}", errs);
    assert_eq!(rec_prog, strict_prog);
    assert_eq!(rec_prog.items.len(), 3);

    match &rec_prog.items[0] {
        obselete::ast::Item::Impl(imp0) => {
            assert_eq!(imp0.target, "Box");
            assert!(imp0.type_params.is_empty());
        }
        other => panic!("expected Impl, got {:?}", other),
    }
    match &rec_prog.items[1] {
        obselete::ast::Item::Impl(imp1) => {
            assert_eq!(imp1.target, "Box");
            assert_eq!(imp1.type_params, vec!["T".to_string()]);
        }
        other => panic!("expected Impl, got {:?}", other),
    }
    match &rec_prog.items[2] {
        obselete::ast::Item::Impl(imp2) => {
            assert_eq!(imp2.target, "mod::Box");
            assert!(imp2.type_params.is_empty());
        }
        other => panic!("expected Impl, got {:?}", other),
    }
}

#[test]
fn t5_parser_01_contextual_actor_module_name_in_use_expr_type() {
    let src = r#"
        use vault::actor;
        use vault::actor as act;
        use "./helper.obs" as h;

        worker :: (x: actor::ActorHandle) => quant {
            y := act::route_actor_envelope(1, 2, 3);
            out y + x.actor_id;
        }
    "#;
    let tokens = tokenize(src).expect("lexing failed");
    let prog = obselete::parse(&tokens).expect("parsing contextual actor module path failed");
    assert_eq!(prog.items.len(), 4);
}
