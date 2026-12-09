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

fn check_obs(src: &str) -> Result<obselete::TypedProgram, obselete::TypeError> {
    let tokens = tokenize(src).expect("lex failed");
    let prog = parse(&tokens).expect("parse failed");
    check(&prog)
}

#[test]
fn test_semantic_loops_break_continue_outside_loop_error() {
    let valid = r#"
        apex :: () => quant {
            acc :~ 0;
            scan i over 1..5 {
                if i == 2 { continue; }
                acc += i;
                if acc > 5 { break; }
            }
            out acc;
        }
    "#;
    assert!(check_obs(valid).is_ok());

    let bad_break = r#"
        apex :: () => quant {
            break;
            out 0;
        }
    "#;
    assert!(check_obs(bad_break).is_err());

    let bad_continue = r#"
        apex :: () => quant {
            continue;
            out 0;
        }
    "#;
    assert!(check_obs(bad_continue).is_err());
}

#[test]
fn test_semantic_canon_axiom_float_aliases_and_i64_min() {
    let valid = r#"
        canon BASE : quant = 40;
        axiom Score = quant;
        apex :: () => Score {
            x : dhar := 2.5;
            y : sink := 4.0;
            prod := x * y;
            min_v := -9223372036854775808;
            guard(prod > 9.0 && min_v < 0, "ok");
            out BASE + 2;
        }
    "#;
    assert!(check_obs(valid).is_ok());

    let bad_canon_assign = r#"
        canon BASE : quant = 40;
        apex :: () => quant {
            BASE = 10;
            out BASE;
        }
    "#;
    assert!(matches!(
        check_obs(bad_canon_assign).unwrap_err().kind,
        TypeErrorKind::CannotAssignImmutable(_)
    ));
}

#[test]
fn test_semantic_form_literal_and_member_access() {
    let valid = r#"
        form Empty {}
        form Inner { v: quant }
        form Outer { inner: Inner }
        apex :: () => quant {
            _ := Empty {};
            o :~ Outer { inner: Inner { v: 42 } };
            o.inner.v = 10;
            out o.inner.v;
        }
    "#;
    assert!(check_obs(valid).is_ok());

    let missing = r#"
        form Point { x: quant, y: quant }
        apex :: () => quant {
            p := Point { x: 1 };
            out p.x;
        }
    "#;
    assert!(check_obs(missing).is_err());

    let unknown_field = r#"
        form Point { x: quant, y: quant }
        apex :: () => quant {
            p := Point { x: 1, y: 2 };
            out p.z;
        }
    "#;
    assert!(check_obs(unknown_field).is_err());

    let bad_assign = r#"
        form Point { x: quant, y: quant }
        apex :: () => quant {
            p :~ Point { x: 1, y: 2 };
            p.x = "bad";
            out 0;
        }
    "#;
    assert!(check_obs(bad_assign).is_err());
}

#[test]
fn test_semantic_impl_prism_exhaustiveness_and_try() {
    let valid = r#"
        form Counter { val: quant }
        impl Counter {
            new :: (v: quant) => Counter { out Counter { val: v }; }
            bump :: (mut self, dx: quant) => quant {
                self.val += dx;
                out self.val;
            }
        }
        prism Shape { Circle(quant), Rect(quant, quant) }
        safe_div :: (a: quant, b: quant) => Result<quant, strand> {
            if b == 0 { out Result::Err("div0"); }
            out Result::Ok(a / b);
        }
        run_div :: (a: quant, b: quant) => Result<quant, strand> {
            v := safe_div(a, b)?;
            out Result::Ok(v + 1);
        }
        apex :: () => quant {
            c :~ Counter::new(10);
            _ := c.bump(5);
            s := Shape::Rect(6, 7);
            a := match s {
                Shape::Circle(r) => r,
                Shape::Rect(w, h) => w * h,
            };
            out match run_div(a, 2) {
                Result::Ok(x) => x,
                Result::Err(_) => 0,
            };
        }
    "#;
    assert!(check_obs(valid).is_ok());

    let non_exhaustive = r#"
        prism Color { Red, Green, Blue }
        apex :: () => quant {
            c := Color::Red;
            out match c {
                Color::Red => 1,
                Color::Green => 2,
            };
        }
    "#;
    assert!(check_obs(non_exhaustive).is_err());

    let bad_try_ctx = r#"
        make_err :: () => Result<quant, strand> { out Result::Err("err"); }
        apex :: () => quant {
            v := make_err()?;
            out v;
        }
    "#;
    assert!(check_obs(bad_try_ctx).is_err());

    let immut_self_call = r#"
        form Counter { val: quant }
        impl Counter {
            bump :: (mut self, dx: quant) => quant {
                self.val += dx;
                out self.val;
            }
        }
        apex :: () => quant {
            c := Counter { val: 1 };
            out c.bump(2);
        }
    "#;
    assert!(matches!(
        check_obs(immut_self_call).unwrap_err().kind,
        TypeErrorKind::CannotAssignImmutable(_)
    ));
}

#[test]
fn test_semantic_arrays_generics_closures_and_sound_calls() {
    let valid = r#"
        apply :: (f: fn(quant) => quant, x: quant) => quant { out f(x); }
        apex :: () => quant {
            base := 40;
            f := |n: quant| => quant { out base + n; };
            v : Vec<quant> :~ vec_new();
            vec_push(v, apply(f, 2));
            m : Map<strand, quant> :~ map_new();
            map_insert(m, "k", vec_get(v, 0));
            out match map_get(m, "k") {
                Option::Some(val) => val,
                Option::None => 0,
            };
        }
    "#;
    assert!(check_obs(valid).is_ok());

    let bad_vec = r#"
        apex :: () => quant {
            v : Vec<quant> :~ vec_new();
            vec_push(v, "wrong");
            out 0;
        }
    "#;
    assert!(check_obs(bad_vec).is_err());

    let wrong_arity = r#"
        add :: (a: quant, b: quant) => quant { out a + b; }
        apex :: () => quant { out add(1); }
    "#;
    assert!(check_obs(wrong_arity).is_err());

    let wrong_param = r#"
        inc :: (a: quant) => quant { out a + 1; }
        apex :: () => quant { out inc("bad"); }
    "#;
    assert!(check_obs(wrong_param).is_err());

    let if_mismatch = r#"
        apex :: () => quant {
            x := if true { 1 } else { "no" };
            out 0;
        }
    "#;
    assert!(check_obs(if_mismatch).is_err());

    let if_no_else = r#"
        apex :: () => quant {
            x := if true { 1 };
            out 0;
        }
    "#;
    assert!(check_obs(if_no_else).is_err());
}

#[test]
fn test_semantic_chained_canon_lowering_and_vm_execution() {
    let src = r#"
        canon A : quant = 10;
        canon B : quant = A + 5;
        canon C : quant = B + B;
        apex :: () => quant {
            A := 999;
            _ := A;
            out B + C;
        }
    "#;
    let typed = check_obs(src).expect("chained canon should check cleanly");
    let bc = obselete::compile_to_bytecode(&typed).expect("compile_to_bytecode should succeed");
    let val = obselete::run_vm(&bc).expect("run_vm should succeed");
    assert_eq!(val, obselete::VmValue::Int(45));

    // Redefined cyclic canon must terminate cleanly without stack overflow
    let cyclic = r#"
        canon A : quant = 10;
        canon A : quant = A + 5;
        apex :: () => quant {
            out A;
        }
    "#;
    let _ = check_obs(cyclic).expect("cyclic canon check should terminate cleanly");
}

#[test]
fn test_semantic_match_pattern_qualifier_mismatch() {
    let bad1 = r#"
        prism Shape { Circle(quant), Point }
        prism Other { Circle(quant), Point }
        apex :: () => quant {
            s := Shape::Circle(1);
            out match s {
                Other::Circle(n) => n,
                _ => 0,
            };
        }
    "#;
    assert!(check_obs(bad1).is_err());

    let bad2 = r#"
        prism Shape { Circle(quant), Point }
        prism Other { Circle(quant), Point }
        apex :: () => quant {
            s := Shape::Point;
            out match s {
                Other::Point => 1,
                _ => 0,
            };
        }
    "#;
    assert!(check_obs(bad2).is_err());

    let bad3 = r#"
        apex :: () => quant {
            o := Option::Some(1);
            out match o {
                Result::Some(n) => n,
                Option::None => 0,
            };
        }
    "#;
    assert!(check_obs(bad3).is_err());

    let bad4 = r#"
        apex :: () => quant {
            o := Option::Some(1);
            out match o {
                Result::None => 0,
                _ => 1,
            };
        }
    "#;
    assert!(check_obs(bad4).is_err());
}

#[test]
fn test_semantic_path_call_mut_self_enforced() {
    let immut = r#"
        form Counter { val: quant }
        impl Counter {
            bump :: (mut self, dx: quant) => quant {
                self.val += dx;
                out self.val;
            }
        }
        apex :: () => quant {
            c := Counter { val: 1 };
            out Counter::bump(c, 2);
        }
    "#;
    assert!(matches!(
        check_obs(immut).unwrap_err().kind,
        TypeErrorKind::CannotAssignImmutable(_)
    ));

    let mutable = r#"
        form Counter { val: quant }
        impl Counter {
            bump :: (mut self, dx: quant) => quant {
                self.val += dx;
                out self.val;
            }
        }
        apex :: () => quant {
            c :~ Counter { val: 1 };
            out Counter::bump(c, 2);
        }
    "#;
    assert!(check_obs(mutable).is_ok());
}

#[test]
fn test_semantic_local_fn_var_shadows_top_level_fn() {
    let param_shadow = r#"
        compute :: (x: quant) => quant { out x + 1; }
        run_it :: (compute: fn(quant) => strand) => strand {
            out compute(10);
        }
        apex :: () => quant {
            _ := run_it(|x: quant| => strand { out "ok"; });
            out 0;
        }
    "#;
    assert!(check_obs(param_shadow).is_ok());

    let local_shadow = r#"
        compute :: (x: quant) => quant { out x + 1; }
        apex :: () => strand {
            compute := |x: quant| => strand { out "ok"; };
            out compute(5);
        }
    "#;
    assert!(check_obs(local_shadow).is_ok());

    let non_callable_shadow = r#"
        compute :: (x: quant) => quant { out x + 1; }
        apex :: () => quant {
            compute := 42;
            out compute(1);
        }
    "#;
    assert!(check_obs(non_callable_shadow).is_err());
}

#[test]
fn test_semantic_actor_spawn_and_send_validation() {
    let valid = r#"
        actor Ping {
            count: quant,
            msg hit(n: quant) {
                count = count + n;
            }
        }
        apex :: () => quant {
            p := spawn Ping;
            send p, hit(5);
            out 1;
        }
    "#;
    assert!(check_obs(valid).is_ok());

    let bad_target = r#"
        actor Ping {
            count: quant,
            msg hit(n: quant) {
                count = count + n;
            }
        }
        apex :: () => quant {
            x := 42;
            send x, hit(5);
            out 0;
        }
    "#;
    let err = check_obs(bad_target).expect_err("send on non-actor must fail");
    assert!(matches!(err.kind, TypeErrorKind::TypeMismatch { .. }));

    let unknown_handler = r#"
        actor Ping {
            count: quant,
            msg hit(n: quant) {
                count = count + n;
            }
        }
        apex :: () => quant {
            p := spawn Ping;
            send p, missing(5);
            out 0;
        }
    "#;
    assert!(check_obs(unknown_handler).is_err());

    let wrong_arg_type = r#"
        actor Ping {
            count: quant,
            msg hit(n: quant) {
                count = count + n;
            }
        }
        apex :: () => quant {
            p := spawn Ping;
            send p, hit("bad");
            out 0;
        }
    "#;
    assert!(check_obs(wrong_arg_type).is_err());
}

#[test]
fn test_semantic_send_fallback_payload_and_zero_arg_priority() {
    // 1. Cross-actor call fallback type mismatch (I32 vs Str) must fail statically
    let call_mismatch = r#"
        actor ActorB {
            msg bar(s: strand) {
                n := s.len();
                guard(n >= 0, "bar len");
            }
        }
        foo :: (x: quant) => quant { out x + 100; }
        apex :: () => quant {
            b := spawn ActorB;
            send b, foo(7);
            out 0;
        }
    "#;
    let err = check_obs(call_mismatch).expect_err("send fallback with mismatched return type must fail");
    assert!(matches!(err.kind, TypeErrorKind::TypeMismatch { .. }));

    // 2. Raw literal payload type mismatch must fail statically
    let raw_mismatch = r#"
        actor ActorB {
            msg bar(s: strand) {}
        }
        apex :: () => quant {
            b := spawn ActorB;
            send b, 42;
            out 0;
        }
    "#;
    let err = check_obs(raw_mismatch).expect_err("raw payload type mismatch must fail");
    assert!(matches!(err.kind, TypeErrorKind::TypeMismatch { .. }));

    // 3. Raw payload to empty / 0-arg / 2-arg first handler actor must fail statically
    let empty_target = r#"
        actor Empty {}
        apex :: () => quant {
            e := spawn Empty;
            send e, 42;
            out 0;
        }
    "#;
    assert!(check_obs(empty_target).is_err());

    let zero_arg_first = r#"
        actor Zero { msg ping() {} }
        apex :: () => quant {
            z := spawn Zero;
            send z, 42;
            out 0;
        }
    "#;
    assert!(check_obs(zero_arg_first).is_err());

    let two_arg_first = r#"
        actor Pair { msg pair(a: quant, b: quant) {} }
        apex :: () => quant {
            p := spawn Pair;
            send p, 42;
            out 0;
        }
    "#;
    assert!(check_obs(two_arg_first).is_err());

    // 4. Unparenthesized top-level fn ident sent to 1-arg quant handler must fail (Fn vs I32)
    let fn_ref_mismatch = r#"
        actor ActorB { msg bar(x: quant) {} }
        foo :: () => quant { out 99; }
        apex :: () => quant {
            b := spawn ActorB;
            send b, foo;
            out 0;
        }
    "#;
    let err = check_obs(fn_ref_mismatch).expect_err("unparenthesized fn ref sent to quant handler must fail");
    assert!(matches!(err.kind, TypeErrorKind::TypeMismatch { .. }));

    // 5. Valid fallback call matching 1-arg first handler type succeeds
    let valid_fallback = r#"
        actor ActorB { msg bar(x: quant) {} }
        foo :: (x: quant) => quant { out x + 100; }
        apex :: () => quant {
            b := spawn ActorB;
            send b, foo(7);
            out 0;
        }
    "#;
    assert!(check_obs(valid_fallback).is_ok());

    // 6. Bare 0-arg handler invocation succeeds even when top-level fn shares the name
    let bare_zero_arg = r#"
        actor ActorA {
            hits: quant,
            msg other(x: quant) {}
            msg foo() { hits = hits + 1; }
        }
        foo :: () => quant { out 99; }
        apex :: () => quant {
            a := spawn ActorA;
            send a, foo;
            out 0;
        }
    "#;
    assert!(check_obs(bare_zero_arg).is_ok());
}

#[test]
fn t5_sem_01_generic_form_field_instantiation() {
    let ok_src = r#"
        form Box<T> { val: T }
        apex :: () => quant {
            b := Box { val: 42 };
            out b.val;
        }
    "#;
    let typed = check_obs(ok_src).expect("generic Box<T> field read must pass");
    let bc = obselete::compile_to_bytecode(&typed).unwrap();
    assert_eq!(obselete::run_vm(&bc).unwrap(), obselete::VmValue::Int(42));

    let bad_src = r#"
        form Pair<T> { a: T, b: T }
        apex :: () => quant {
            p := Pair { a: 1, b: "oops" };
            out p.a;
        }
    "#;
    let err = check_obs(bad_src).expect_err("heterogeneous Pair<T> fields must fail");
    assert!(
        matches!(err.kind, TypeErrorKind::TypeMismatch { .. }),
        "unexpected err: {:?}",
        err
    );
}

#[test]
fn t5_sem_02_malformed_float_literal_rejected_in_check() {
    let src = "apex :: () => single { x := 1e; out x; }\n";
    let err = check_obs(src).expect_err("malformed float 1e must fail check");
    assert!(format!("{:?}", err).contains("invalid float literal"), "got: {:?}", err);
}

#[test]
fn t5_sem_03_non_exhaustive_match_on_struct_and_bool_rejected() {
    let struct_match = r#"
        form Pt { x: quant }
        apex :: () => quant {
            p := Pt { x: 1 };
            out match p { };
        }
    "#;
    let err1 = check_obs(struct_match).expect_err("empty match on struct must fail check");
    assert!(format!("{:?}", err1).contains("non-exhaustive match"), "got: {:?}", err1);

    let bool_match = r#"
        apex :: () => quant {
            out match true { true => 1 };
        }
    "#;
    let err2 = check_obs(bool_match).expect_err("partial bool match must fail check");
    assert!(format!("{:?}", err2).contains("non-exhaustive match"), "got: {:?}", err2);
}

#[test]
fn t5_sem_04_closure_returning_struct_lit() {
    let src = r#"
        form Item { v: quant }
        apex :: () => quant {
            mk := || => Item { v: 42 };
            it := mk();
            out it.v;
        }
    "#;
    let typed = check_obs(src).expect("closure returning StructLit must typecheck");
    let bc = obselete::compile_to_bytecode(&typed).unwrap();
    assert_eq!(obselete::run_vm(&bc).unwrap(), obselete::VmValue::Int(42));
}

#[test]
fn t5_sem_05_width_edges_u64_max_and_i64_min() {
    let ok_u64 = r#"
        apex :: () => bool {
            x := 18446744073709551615u64;
            y := -9223372036854775808i64;
            out (x == 18446744073709551615u64) && (y < 0i64);
        }
    "#;
    let typed = check_obs(ok_u64).expect("u64::MAX and i64::MIN must typecheck");
    let bc = obselete::compile_to_bytecode(&typed).unwrap();
    assert_eq!(obselete::run_vm(&bc).unwrap(), obselete::VmValue::Bool(true));

    let bad_pos = "apex :: () => i64 { x := 9223372036854775808; out x; }\n";
    let err = check_obs(bad_pos).expect_err("positive 9223372036854775808 must overflow check");
    assert!(format!("{:?}", err).contains("out of range"), "got: {:?}", err);
}
