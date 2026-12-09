use obselete::live::{LiveEvent, LiveSession};

#[test]
fn test_live_session_execution_and_time_travel() {
    let mut session = LiveSession::new();

    // 1. Execute variable definition & addition
    let ev1 = session
        .eval_input("fn main() -> i32 { return 20 + 22; }")
        .expect("Live eval failed");
    match ev1 {
        LiveEvent::Result(val) => assert_eq!(val, "Int(42)"),
        other => panic!("expected LiveEvent::Result, got {:?}", other),
    }

    // 2. Timeline must have recorded the state
    assert_eq!(session.timeline_depth(), 1);

    // 3. Rewind time in the Live environment
    let rewind_res = session.rewind();
    assert!(rewind_res.is_ok());
    assert_eq!(session.timeline_depth(), 0);
}

#[test]
fn test_live_session_quantum_telemetry() {
    let mut session = LiveSession::new();

    // Evaluate quantum measurement function definition and verification
    let ev = session
        .eval_input("fn test_quantum(q: qubit) -> bool { return q_measure(q); }")
        .expect("Quantum eval failed");
    match ev {
        LiveEvent::Result(val) => assert_eq!(val, "Bool(true)"),
        other => panic!("expected LiveEvent::Result, got {:?}", other),
    }
}

#[test]
fn test_live_stateful_bindings_and_mutation() {
    let mut session = LiveSession::new();

    assert_eq!(
        session.eval_input("x := 10;").expect("bind x"),
        LiveEvent::Result("Unit".into())
    );
    assert_eq!(
        session.eval_input("y :~ 20;").expect("bind mut y"),
        LiveEvent::Result("Unit".into())
    );
    assert_eq!(
        session.eval_input("y = y + 5;").expect("mutate y"),
        LiveEvent::Result("Unit".into())
    );
    assert_eq!(
        session.eval_input("x + y").expect("eval x + y"),
        LiveEvent::Result("Int(35)".into())
    );

    // Immutable assignment fails without corrupting state
    let err = session
        .eval_input("x = 99;")
        .expect_err("assigning to immutable x must fail");
    assert!(
        err.message.contains("CannotAssignImmutable"),
        "unexpected error: {}",
        err.message
    );
    assert_eq!(
        session.eval_input("x + y").expect("state intact after error"),
        LiveEvent::Result("Int(35)".into())
    );
}

#[test]
fn test_live_accumulates_functions_and_types() {
    let mut session = LiveSession::new();

    match session
        .eval_input("add :: (a: quant, b: quant) => quant { out a + b; }")
        .expect("define add")
    {
        LiveEvent::Defined(msg) => assert!(msg.contains("add")),
        other => panic!("expected Defined, got {:?}", other),
    }

    match session
        .eval_input("form Vec2 { x: quant, y: quant, }")
        .expect("define Vec2")
    {
        LiveEvent::Defined(msg) => assert!(msg.contains("Vec2")),
        other => panic!("expected Defined, got {:?}", other),
    }

    assert_eq!(
        session.eval_input("add(20, 22)").expect("call add"),
        LiveEvent::Result("Int(42)".into())
    );

    // Invalid struct with linear field fails without corrupting state
    assert!(session.eval_input("form Bad { c: @FsCap, }").is_err());
    assert_eq!(
        session.eval_input("add(1, 2)").expect("add still intact"),
        LiveEvent::Result("Int(3)".into())
    );
}

#[test]
fn test_live_rewind_restores_bindings_fns_and_vm_state() {
    let mut session = LiveSession::new();

    session
        .eval_input("fn inc(n: i32) -> i32 { return n + 1; }")
        .expect("define inc");
    session.eval_input("c :~ 10;").expect("bind c");
    session.eval_input("c = inc(c);").expect("mutate c");
    assert_eq!(
        session.eval_input("c").expect("read c"),
        LiveEvent::Result("Int(11)".into())
    );
    assert_eq!(session.timeline_depth(), 4);

    // Rewind "c" eval and "c = inc(c);" mutation -> c is 10 again!
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.eval_input(":step_back"), Ok(LiveEvent::Rewound));
    assert_eq!(
        session.eval_input("c").expect("c restored to 10"),
        LiveEvent::Result("Int(10)".into())
    );

    // Verify :timeline and :inspect
    match session.eval_input(":timeline").expect("timeline") {
        LiveEvent::Timeline(entries) => assert_eq!(entries.len(), 3),
        other => panic!("expected Timeline, got {:?}", other),
    }
    match session.eval_input(":inspect").expect("inspect") {
        LiveEvent::Inspect(info) => {
            assert!(info.contains("inc"));
            assert!(info.contains("c:"));
        }
        other => panic!("expected Inspect, got {:?}", other),
    }

    // Rewind back to genesis
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.timeline_depth(), 0);
    assert!(session.eval_input("inc(1)").is_err());

    // :reset and :exit
    session.eval_input("z := 5;").expect("bind z");
    assert_eq!(session.eval_input(":reset"), Ok(LiveEvent::Reset));
    assert_eq!(session.timeline_depth(), 0);
    assert_eq!(session.eval_input(":exit"), Ok(LiveEvent::Exit));
}

#[test]
fn test_live_genuine_q_measure_and_no_cloning() {
    let mut session = LiveSession::new();

    session.eval_input("q := q_alloc();").expect("q_alloc");
    assert_eq!(
        session.eval_input("q_measure(q)").expect("first measure"),
        LiveEvent::Result("Bool(true)".into())
    );

    // Second measurement violates linear no-cloning theorem
    let err = session
        .eval_input("q_measure(q)")
        .expect_err("second measure must fail");
    assert!(
        err.message.contains("LinearValueUsedAfterMove"),
        "unexpected error: {}",
        err.message
    );

    // Rewind the measurement -> qubit unconsumed and uncollapsed again!
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(
        session
            .eval_input("q_measure(q)")
            .expect("measure after rewind"),
        LiveEvent::Result("Bool(true)".into())
    );

    // |0⟩ state via q_alloc(false)
    let mut session0 = LiveSession::new();
    session0
        .eval_input("q0 := q_alloc(false);")
        .expect("q_alloc(false)");
    assert_eq!(
        session0.eval_input("q_measure(q0)").expect("measure |0>"),
        LiveEvent::Result("Bool(false)".into())
    );

    // Prove no substring hack: passing a string to q_measure fails typechecking
    assert!(session0
        .eval_input("\"not_a_qubit\" >> q_measure")
        .is_err());
}

use obselete::parser::parse_repl_statements;
use obselete::semantic::{
    check_repl_session, check_repl_session_with_obligations, ReplBindingSpec, ReplCheckResult,
};
use obselete::{tokenize, Block, Function, Item, Program, SemType, Span, TypeError, TypeErrorKind};

fn eval_repl_semantic_turn(
    src: &str,
    prior_bindings: &[ReplBindingSpec],
    prior_consumed: &[String],
) -> Result<ReplCheckResult, TypeError> {
    let tokens = tokenize(src).expect("tokenize repl turn");
    let stmts = parse_repl_statements(&tokens).expect("parse repl turn");
    let span = Span::new(0, src.len(), 1, 1);
    let prog = Program {
        items: vec![Item::Function(Function {
            name: "__live_entry".to_string(),
            type_params: Vec::new(),
            params: Vec::new(),
            ret_type: None,
            body: Block { stmts, span },
            doc: None,
            span,
        })],
    };
    check_repl_session(&prog, prior_bindings, prior_consumed, "__live_entry")
}

fn eval_repl_semantic_next(
    src: &str,
    prev: Option<&ReplCheckResult>,
) -> Result<ReplCheckResult, TypeError> {
    let tokens = tokenize(src).expect("tokenize repl turn");
    let stmts = parse_repl_statements(&tokens).expect("parse repl turn");
    let span = Span::new(0, src.len(), 1, 1);
    let prog = Program {
        items: vec![Item::Function(Function {
            name: "__live_entry".to_string(),
            type_params: Vec::new(),
            params: Vec::new(),
            ret_type: None,
            body: Block { stmts, span },
            doc: None,
            span,
        })],
    };
    match prev {
        Some(p) => check_repl_session_with_obligations(
            &prog,
            &p.final_bindings,
            &p.consumed_linear,
            &p.deferred_symbol_checks,
            &p.deferred_borrow_checks,
            "__live_entry",
        ),
        None => check_repl_session_with_obligations(&prog, &[], &[], &[], &[], "__live_entry"),
    }
}

#[test]
fn test_repl_session_typevar_carryover_linear_promotion_and_no_collision() {
    // Case 1: Vec::new() promoted to Vec<Qubit>, scrubbed, then double-use rejected
    let r1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("turn 1 Vec::new()");
    assert_eq!(r1.final_bindings.len(), 1);
    assert!(r1.consumed_linear.is_empty());

    let r2 = eval_repl_semantic_turn("v.push(q_alloc());", &r1.final_bindings, &r1.consumed_linear)
        .expect("turn 2 v.push(q_alloc())");
    assert_eq!(r2.final_bindings.len(), 1);
    assert_eq!(r2.final_bindings[0].name, "v");
    assert_eq!(r2.final_bindings[0].ty, SemType::Vec(Box::new(SemType::Qubit)));
    assert!(r2.consumed_linear.is_empty());

    let r3 = eval_repl_semantic_turn("v >> scrub;", &r2.final_bindings, &r2.consumed_linear)
        .expect("turn 3 v >> scrub");
    assert!(r3.final_bindings.is_empty());
    assert_eq!(r3.consumed_linear, vec!["v".to_string()]);

    let err = eval_repl_semantic_turn("v >> scrub;", &r3.final_bindings, &r3.consumed_linear)
        .expect_err("turn 4 double scrub must fail");
    assert!(
        matches!(&err.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "v"),
        "expected LinearValueUsedAfterMove(v), got {:?}",
        err.kind
    );

    // Case 2: New TypeVar binding `w` in turn 2 must not collide with prior `v` TypeVar ID
    let c2_r1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("c2 turn 1");
    let c2_r2 = eval_repl_semantic_turn(
        "w := Vec::new(); w.push(1); v.push(q_alloc());",
        &c2_r1.final_bindings,
        &c2_r1.consumed_linear,
    )
    .expect("c2 turn 2 independent TypeVars");
    assert_eq!(c2_r2.final_bindings.len(), 2);
    let v_spec = c2_r2
        .final_bindings
        .iter()
        .find(|b| b.name == "v")
        .expect("v binding");
    let w_spec = c2_r2
        .final_bindings
        .iter()
        .find(|b| b.name == "w")
        .expect("w binding");
    assert_eq!(v_spec.ty, SemType::Vec(Box::new(SemType::Qubit)));
    assert!(v_spec.ty.is_linear());
    assert_eq!(w_spec.ty, SemType::Vec(Box::new(SemType::I32)));
    assert!(!w_spec.ty.is_linear());

    // Case 3: Mutable Option::None promoted to Option<Qubit> then overwritten without scrub must fail
    let c3_r1 = eval_repl_semantic_turn("o :~ Option::None;", &[], &[]).expect("c3 turn 1");
    let c3_r2 = eval_repl_semantic_turn(
        "o = Option::Some(q_alloc());",
        &c3_r1.final_bindings,
        &c3_r1.consumed_linear,
    )
    .expect("c3 turn 2");
    assert_eq!(c3_r2.final_bindings.len(), 1);
    assert_eq!(c3_r2.final_bindings[0].name, "o");
    assert_eq!(
        c3_r2.final_bindings[0].ty,
        SemType::Option(Box::new(SemType::Qubit))
    );
    assert!(c3_r2.final_bindings[0].is_mut);

    let c3_err = eval_repl_semantic_turn(
        "o = Option::Some(q_alloc());",
        &c3_r2.final_bindings,
        &c3_r2.consumed_linear,
    )
    .expect_err("c3 turn 3 overwrite unconsumed Option<Qubit> must fail");
    assert!(
        matches!(&c3_err.kind, TypeErrorKind::LinearValueNotConsumed(n) if n == "o"),
        "expected LinearValueNotConsumed(o), got {:?}",
        c3_err.kind
    );
}

#[test]
fn test_repl_session_typevar_carryover_nonlinear_and_shared_var_preservation() {
    // Non-linear carryover across 3 turns
    let r1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("nl turn 1");
    let r2 = eval_repl_semantic_turn("v.push(42);", &r1.final_bindings, &r1.consumed_linear)
        .expect("nl turn 2");
    let r3 = eval_repl_semantic_turn("v.push(99);", &r2.final_bindings, &r2.consumed_linear)
        .expect("nl turn 3");
    assert_eq!(r3.final_bindings.len(), 1);
    assert_eq!(r3.final_bindings[0].ty, SemType::Vec(Box::new(SemType::I32)));
    assert!(r3.consumed_linear.is_empty());

    // Shared TypeVar identity preserved across Fn([TypeVar(0)], TypeVar(0))
    let f1 = eval_repl_semantic_turn("f := |x| => x;", &[], &[]).expect("shared turn 1");
    let f2 = eval_repl_semantic_turn("q := f(q_alloc());", &f1.final_bindings, &f1.consumed_linear)
        .expect("shared turn 2");
    let q_spec = f2
        .final_bindings
        .iter()
        .find(|b| b.name == "q")
        .expect("q binding");
    assert_eq!(q_spec.ty, SemType::Qubit);

    let f3 = eval_repl_semantic_turn("q >> scrub;", &f2.final_bindings, &f2.consumed_linear)
        .expect("shared turn 3 scrub");
    assert!(f3.consumed_linear.contains(&"q".to_string()));

    let f_err = eval_repl_semantic_turn("q >> scrub;", &f3.final_bindings, &f3.consumed_linear)
        .expect_err("shared turn 4 double scrub must fail");
    assert!(
        matches!(&f_err.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "q"),
        "expected LinearValueUsedAfterMove(q), got {:?}",
        f_err.kind
    );
}

#[test]
fn test_repl_session_typevar_cross_turn_move_scrub_and_double_move_uaf() {
    // 1a. Multi-turn alias move -> promote & scrub -> use-after-move across 4 turns
    let a1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("1a turn 1");
    let a2 = eval_repl_semantic_turn("w := v;", &a1.final_bindings, &a1.consumed_linear)
        .expect("1a turn 2");
    let a3 = eval_repl_semantic_turn(
        "w.push(q_alloc()); w >> scrub;",
        &a2.final_bindings,
        &a2.consumed_linear,
    )
    .expect("1a turn 3");
    let a_err = eval_repl_semantic_turn("v >> scrub;", &a3.final_bindings, &a3.consumed_linear)
        .expect_err("1a turn 4 v >> scrub after prior move to w must fail");
    assert!(
        matches!(&a_err.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "v"),
        "expected LinearValueUsedAfterMove(v), got {:?}",
        a_err.kind
    );

    // 1b. Single-turn promote, scrub, and UAF after prior-turn alias move
    let b1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("1b turn 1");
    let b2 = eval_repl_semantic_turn("w := v;", &b1.final_bindings, &b1.consumed_linear)
        .expect("1b turn 2");
    let b_err = eval_repl_semantic_turn(
        "w.push(q_alloc()); w >> scrub; v >> scrub;",
        &b2.final_bindings,
        &b2.consumed_linear,
    )
    .expect_err("1b turn 3 w.push+scrub then v >> scrub must fail");
    assert!(
        matches!(&b_err.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "v"),
        "expected LinearValueUsedAfterMove(v), got {:?}",
        b_err.kind
    );

    // 2. Cross-turn scrub of TypeVar Vec before linear promotion
    let c1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("2 turn 1");
    let c2 = eval_repl_semantic_turn("v >> scrub;", &c1.final_bindings, &c1.consumed_linear)
        .expect("2 turn 2");
    let c_err = eval_repl_semantic_turn(
        "v.push(q_alloc());",
        &c2.final_bindings,
        &c2.consumed_linear,
    )
    .expect_err("2 turn 3 push(q_alloc()) after prior scrub must fail");
    assert!(
        matches!(&c_err.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "v"),
        "expected LinearValueUsedAfterMove(v), got {:?}",
        c_err.kind
    );

    // 3. Cross-turn double-move of TypeVar Vec before linear promotion
    let d1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("3 turn 1");
    let d2 = eval_repl_semantic_turn("w := v; u := v;", &d1.final_bindings, &d1.consumed_linear)
        .expect("3 turn 2");
    let d_err = eval_repl_semantic_turn(
        "v.push(q_alloc());",
        &d2.final_bindings,
        &d2.consumed_linear,
    )
    .expect_err("3 turn 3 push(q_alloc()) after double move must fail");
    assert!(
        matches!(&d_err.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "v"),
        "expected LinearValueUsedAfterMove(v), got {:?}",
        d_err.kind
    );
}

#[test]
fn test_repl_session_typevar_cross_turn_closure_borrow_and_nonlinear_control() {
    // 4. Closure borrows outer TypeVar Vec in turn 1 -> promoted to linear in turn 2
    let c1 = eval_repl_semantic_turn("v := Vec::new(); f := || => v.len();", &[], &[])
        .expect("4 turn 1");
    let c_err = eval_repl_semantic_turn(
        "v.push(q_alloc());",
        &c1.final_bindings,
        &c1.consumed_linear,
    )
    .expect_err("4 turn 2 promoting closure-borrowed TypeVar Vec to linear must fail");
    assert!(
        matches!(&c_err.kind, TypeErrorKind::InvalidCapabilityType(_)),
        "expected InvalidCapabilityType, got {:?}",
        c_err.kind
    );

    // 5. Non-linear control: alias move across turns followed by i32 pushes succeeds
    let nl1 = eval_repl_semantic_turn("v := Vec::new();", &[], &[]).expect("5 turn 1");
    let nl2 = eval_repl_semantic_turn("w := v;", &nl1.final_bindings, &nl1.consumed_linear)
        .expect("5 turn 2");
    let nl3 = eval_repl_semantic_turn(
        "w.push(1); v.push(2);",
        &nl2.final_bindings,
        &nl2.consumed_linear,
    )
    .expect("5 turn 3 non-linear Vec alias control must pass");
    assert_eq!(nl3.final_bindings.len(), 2);
    assert!(nl3.consumed_linear.is_empty());
    assert!(nl3
        .final_bindings
        .iter()
        .all(|b| b.ty == SemType::Vec(Box::new(SemType::I32))));
}

#[test]
fn test_repl_session_empty_placeholder_reset_and_populated_typevar_overwrite() {
    // 1. Empty-placeholder reset across turns passes and double-Some fails
    let o1 = eval_repl_semantic_turn("o :~ Option::None;", &[], &[]).expect("o1");
    let o2 = eval_repl_semantic_turn("o = Option::None;", &o1.final_bindings, &o1.consumed_linear)
        .expect("o2 empty Option::None reset must pass");
    let o3 = eval_repl_semantic_turn(
        "o = Option::Some(q_alloc());",
        &o2.final_bindings,
        &o2.consumed_linear,
    )
    .expect("o3 promote after empty reset must pass");
    let o4 = eval_repl_semantic_turn("o >> scrub;", &o3.final_bindings, &o3.consumed_linear)
        .expect("o4 scrub must pass");
    assert!(o4.consumed_linear.contains(&"o".to_string()));

    let o_double_err = eval_repl_semantic_turn(
        "o = Option::Some(q_alloc());",
        &o3.final_bindings,
        &o3.consumed_linear,
    )
    .expect_err("double Option::Some overwrite without scrub must fail");
    assert!(
        matches!(&o_double_err.kind, TypeErrorKind::LinearValueNotConsumed(n) if n == "o"),
        "expected LinearValueNotConsumed(o), got {:?}",
        o_double_err.kind
    );

    // 2. Populated TypeVar container overwrite across turns (using check_repl_session_with_obligations)
    let p1 = eval_repl_semantic_next("a :~ Option::None; v :~ [a];", None).expect("p1");
    let p2 = eval_repl_semantic_next("v = [Option::None];", Some(&p1)).expect("p2");
    let p_err = eval_repl_semantic_next("a = Option::Some(q_alloc());", Some(&p2))
        .expect_err("overwriting populated [a] with [Option::None] before promote must fail");
    assert!(
        matches!(&p_err.kind, TypeErrorKind::LinearValueNotConsumed(n) if n == "v"),
        "expected LinearValueNotConsumed(v), got {:?}",
        p_err.kind
    );

    // 3. Populated TypeVar container overwritten with empty Vec::new() across turns must fail
    let q1 = eval_repl_semantic_next("a :~ Option::None; v :~ [a];", None).expect("q1");
    let q2 = eval_repl_semantic_next("v = Vec::new();", Some(&q1)).expect("q2");
    let q_err = eval_repl_semantic_next("a = Option::Some(q_alloc());", Some(&q2))
        .expect_err("overwriting populated [a] with Vec::new() before promote must fail");
    assert!(
        matches!(&q_err.kind, TypeErrorKind::LinearValueNotConsumed(n) if n == "v"),
        "expected LinearValueNotConsumed(v), got {:?}",
        q_err.kind
    );
}

#[test]
fn test_repl_loop_if_break_bypass_rejected_and_positive_controls() {
    // R9: if-break in spin across REPL turns -> v = Vec::new() -> promote must reject OBS-E0204
    let r9_1 = eval_repl_semantic_next("cond := true; v :~ Vec::new();", None).expect("r9 turn 1");
    let r9_2 = eval_repl_semantic_next(
        "spin cond { if cond { v.push(Option::None); break; } }",
        Some(&r9_1),
    )
    .expect("r9 turn 2");
    let r9_3 = eval_repl_semantic_next("v = Vec::new();", Some(&r9_2)).expect("r9 turn 3");
    let r9_err = eval_repl_semantic_next("v.push(Option::Some(q_alloc()));", Some(&r9_3))
        .expect_err("R9: REPL if-break push(Option::None) then Vec::new() before promote must fail");
    assert!(
        matches!(&r9_err.kind, TypeErrorKind::LinearValueNotConsumed(n) if n == "v"),
        "expected LinearValueNotConsumed(v), got {:?}",
        r9_err.kind
    );
    let r9_diag = obselete::diagnostics::Diagnostic::from_type_error("repl.obs", "", &r9_err);
    assert_eq!(r9_diag.code, "OBS-E0204");

    // Positive control: spin if-break WITHOUT mutating v allows v = Vec::new() and promote + scrub
    let ok_1 = eval_repl_semantic_next("cond := true; v :~ Vec::new();", None).expect("ok turn 1");
    let ok_2 = eval_repl_semantic_next("spin cond { if cond { break; } }", Some(&ok_1))
        .expect("ok turn 2");
    let ok_3 = eval_repl_semantic_next("v = Vec::new();", Some(&ok_2)).expect("ok turn 3");
    let ok_4 = eval_repl_semantic_next("v.push(Option::Some(q_alloc())); v >> scrub;", Some(&ok_3))
        .expect("if-break without mutation must allow post-loop Vec::new() reassign in REPL");
    assert!(ok_4.consumed_linear.contains(&"v".to_string()));
}

#[test]
fn test_repl_mutable_linear_reassignment_after_scrub_static_parity() {
    // 1. LiveSession end-to-end (runtime + semantic): q :~ q_alloc(); -> q >> scrub; -> q = q_alloc(); -> q >> scrub;
    let mut session = LiveSession::new();
    assert_eq!(
        session.eval_input("q :~ q_alloc();").expect("live q_alloc"),
        LiveEvent::Result("Unit".into())
    );
    assert_eq!(
        session.eval_input("q >> scrub;").expect("live first scrub"),
        LiveEvent::Result("Unit".into())
    );
    let uaf_err = session
        .eval_input("q >> scrub;")
        .expect_err("live UAF before reassign must still fail");
    assert!(
        uaf_err.message.contains("LinearValueUsedAfterMove"),
        "unexpected error: {}",
        uaf_err.message
    );
    assert_eq!(
        session
            .eval_input("q = q_alloc();")
            .expect("live reassign mutable q after scrub"),
        LiveEvent::Result("Unit".into())
    );
    assert_eq!(
        session.eval_input("q >> scrub;").expect("live second scrub"),
        LiveEvent::Result("Unit".into())
    );

    // 2. Semantic REPL: q :~ q_alloc(); -> q >> scrub; -> q = q_alloc(); -> q >> scrub;
    let q1 = eval_repl_semantic_next("q :~ q_alloc();", None).expect("q1");
    let q2 = eval_repl_semantic_next("q >> scrub;", Some(&q1)).expect("q2");
    let q3 = eval_repl_semantic_next("q = q_alloc();", Some(&q2))
        .expect("q3 mutable qubit reassign after scrub must pass");
    let q4 = eval_repl_semantic_next("q >> scrub;", Some(&q3)).expect("q4 second scrub");
    assert!(q4.consumed_linear.contains(&"q".to_string()));

    // 3. Semantic REPL: v :~ Vec::new(); -> v.push(q_alloc()); -> v >> scrub; -> v = Vec::new(); -> v.push(q_alloc()); -> v >> scrub;
    let v1 = eval_repl_semantic_next("v :~ Vec::new();", None).expect("v1");
    let v2 = eval_repl_semantic_next("v.push(q_alloc());", Some(&v1)).expect("v2");
    let v3 = eval_repl_semantic_next("v >> scrub;", Some(&v2)).expect("v3");
    let v4 = eval_repl_semantic_next("v = Vec::new();", Some(&v3))
        .expect("v4 mutable Vec<Qubit> reassign after scrub must pass");
    let v5 = eval_repl_semantic_next("v.push(q_alloc()); v >> scrub;", Some(&v4))
        .expect("v5 reuse reassigned Vec<Qubit> and scrub must pass");
    assert!(v5.consumed_linear.contains(&"v".to_string()));
}

#[test]
fn test_repl_mutable_linear_reassignment_after_scrub() {
    // 1. 4-arg check_repl_session (eval_repl_semantic_turn)
    let q1 = eval_repl_semantic_turn("q :~ q_alloc();", &[], &[]).expect("q1");
    let q2 = eval_repl_semantic_turn("q >> scrub;", &q1.final_bindings, &q1.consumed_linear)
        .expect("q2 scrub");
    assert!(q2.consumed_linear.contains(&"q".to_string()));
    let q_spec = q2
        .final_bindings
        .iter()
        .find(|b| b.name == "q")
        .expect("mutable consumed q stays in final_bindings");
    assert!(q_spec.is_mut);
    assert!(q_spec.consumed);
    assert_eq!(q_spec.ty, SemType::Qubit);

    let q_uaf = eval_repl_semantic_turn("q >> scrub;", &q2.final_bindings, &q2.consumed_linear)
        .expect_err("UAF after scrub must fail");
    assert!(
        matches!(&q_uaf.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "q"),
        "expected LinearValueUsedAfterMove(q), got {:?}",
        q_uaf.kind
    );

    let q3 = eval_repl_semantic_turn("q = q_alloc();", &q2.final_bindings, &q2.consumed_linear)
        .expect("mutable q reassign after scrub must pass");
    assert!(
        !q3.consumed_linear.contains(&"q".to_string()),
        "consumed_linear must clear after reassign"
    );

    let q_unconsumed_overwrite =
        eval_repl_semantic_turn("q = q_alloc();", &q3.final_bindings, &q3.consumed_linear)
            .expect_err("overwriting unconsumed q after re-init must fail");
    assert!(
        matches!(&q_unconsumed_overwrite.kind, TypeErrorKind::LinearValueNotConsumed(n) if n == "q"),
        "expected LinearValueNotConsumed(q), got {:?}",
        q_unconsumed_overwrite.kind
    );

    let q4 = eval_repl_semantic_turn("q >> scrub;", &q3.final_bindings, &q3.consumed_linear)
        .expect("q4 second scrub");
    assert!(q4.consumed_linear.contains(&"q".to_string()));

    // Immutable control
    let qi1 = eval_repl_semantic_turn("qi := q_alloc();", &[], &[]).expect("qi1");
    let qi2 = eval_repl_semantic_turn("qi >> scrub;", &qi1.final_bindings, &qi1.consumed_linear)
        .expect("qi2 scrub");
    assert!(qi2.final_bindings.is_empty());
    assert_eq!(qi2.consumed_linear, vec!["qi".to_string()]);
    let qi_err =
        eval_repl_semantic_turn("qi = q_alloc();", &qi2.final_bindings, &qi2.consumed_linear)
            .expect_err("immutable consumed qi cannot be reassigned");
    assert!(
        matches!(&qi_err.kind, TypeErrorKind::CannotAssignImmutable(n) if n == "qi"),
        "expected CannotAssignImmutable(qi), got {:?}",
        qi_err.kind
    );

    // Vec<Qubit> promoted & scrubbed
    let v1 = eval_repl_semantic_turn("v :~ Vec::new();", &[], &[]).expect("v1");
    let v2 = eval_repl_semantic_turn("v.push(q_alloc());", &v1.final_bindings, &v1.consumed_linear)
        .expect("v2");
    let v3 = eval_repl_semantic_turn("v >> scrub;", &v2.final_bindings, &v2.consumed_linear)
        .expect("v3");
    let v_uaf = eval_repl_semantic_turn(
        "v.push(q_alloc());",
        &v3.final_bindings,
        &v3.consumed_linear,
    )
    .expect_err("v.push directly after scrub must fail UAF");
    assert!(
        matches!(&v_uaf.kind, TypeErrorKind::LinearValueUsedAfterMove(n) if n == "v"),
        "expected LinearValueUsedAfterMove(v), got {:?}",
        v_uaf.kind
    );
    let v_ty_mismatch =
        eval_repl_semantic_turn("v = [42];", &v3.final_bindings, &v3.consumed_linear)
            .expect_err("v = [42] after Vec<Qubit> scrub must fail TypeMismatch");
    assert!(
        matches!(&v_ty_mismatch.kind, TypeErrorKind::TypeMismatch { .. }),
        "expected TypeMismatch, got {:?}",
        v_ty_mismatch.kind
    );
    let v4 = eval_repl_semantic_turn("v = Vec::new();", &v3.final_bindings, &v3.consumed_linear)
        .expect("v4 reassign Vec::new()");
    let v5 = eval_repl_semantic_turn(
        "v.push(q_alloc()); v >> scrub;",
        &v4.final_bindings,
        &v4.consumed_linear,
    )
    .expect("v5 push + scrub");
    assert!(v5.consumed_linear.contains(&"v".to_string()));

    // Unrelated turn preservation
    let u1 = eval_repl_semantic_turn("q :~ q_alloc();", &[], &[]).expect("u1");
    let u2 = eval_repl_semantic_turn("q >> scrub;", &u1.final_bindings, &u1.consumed_linear)
        .expect("u2");
    let u3 = eval_repl_semantic_turn("x := 1;", &u2.final_bindings, &u2.consumed_linear)
        .expect("u3 unrelated turn");
    let u4 = eval_repl_semantic_turn("q = q_alloc();", &u3.final_bindings, &u3.consumed_linear)
        .expect("u4 reassign after unrelated turn");
    eval_repl_semantic_turn("q >> scrub;", &u4.final_bindings, &u4.consumed_linear)
        .expect("u5 scrub");

    // 2. 6-arg check_repl_session_with_obligations (eval_repl_semantic_next) with alias move
    let m1 = eval_repl_semantic_next("v :~ Vec::new();", None).expect("m1");
    let m2 = eval_repl_semantic_next("w := v;", Some(&m1)).expect("m2");
    let m3 = eval_repl_semantic_next("w.push(q_alloc()); w >> scrub;", Some(&m2)).expect("m3");
    let m_w_err = eval_repl_semantic_next("w = Vec::new();", Some(&m3))
        .expect_err("immutable w cannot be reassigned");
    assert!(
        matches!(&m_w_err.kind, TypeErrorKind::CannotAssignImmutable(n) if n == "w"),
        "expected CannotAssignImmutable(w), got {:?}",
        m_w_err.kind
    );
    let m4 = eval_repl_semantic_next("v = Vec::new();", Some(&m3))
        .expect("mutable v moved to w and scrubbed can be re-initialized");
    let m5 = eval_repl_semantic_next("v.push(q_alloc()); v >> scrub;", Some(&m4))
        .expect("re-initialized v push + scrub must succeed");
    assert!(m5.consumed_linear.contains(&"v".to_string()));

    // 3. LiveSession::eval_input runtime q_measure lifecycle + :rewind
    let mut session = LiveSession::new();
    assert_eq!(
        session.eval_input("qm :~ q_alloc();").expect("qm alloc"),
        LiveEvent::Result("Unit".into())
    );
    assert_eq!(
        session
            .eval_input("q_measure(qm)")
            .expect("first q_measure"),
        LiveEvent::Result("Bool(true)".into())
    );
    assert_eq!(
        session
            .eval_input("qm = q_alloc(false);")
            .expect("reassign qm after q_measure"),
        LiveEvent::Result("Unit".into())
    );
    assert_eq!(
        session
            .eval_input("q_measure(qm)")
            .expect("second q_measure"),
        LiveEvent::Result("Bool(false)".into())
    );
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(
        session
            .eval_input("q_measure(qm)")
            .expect("q_measure after rewind of measurement"),
        LiveEvent::Result("Bool(false)".into())
    );
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(
        session
            .eval_input("q_measure(qm)")
            .expect("q_measure after rewind to original q_alloc()"),
        LiveEvent::Result("Bool(true)".into())
    );
}

#[test]
fn test_live_repl_m3_shadowing_composites_and_fnref() {
    let mut session = LiveSession::new();
    assert_eq!(session.eval_input("x := 10;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(session.eval_input("x := 42;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(session.eval_input("x + 1"), Ok(LiveEvent::Result("Int(43)".into())));

    // Persistent form + Vec across REPL turns and rewind
    assert!(matches!(
        session.eval_input("form Counter { val: quant, }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert_eq!(session.eval_input("c :~ Counter { val: 5 };"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(session.eval_input("v :~ [1, 2];"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(session.eval_input("v.push(3);"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(session.eval_input("c.val + v[2]"), Ok(LiveEvent::Result("Int(8)".into())));

    // Top-level fn reading REPL global binding + bare FnRef evaluation
    assert!(matches!(
        session.eval_input("acc :~ 10;"),
        Ok(LiveEvent::Result(_))
    ));
    assert!(matches!(
        session.eval_input("bump :: (d: quant) => quant { out acc + d; }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert_eq!(session.eval_input("bump(12)"), Ok(LiveEvent::Result("Int(22)".into())));
    assert_eq!(session.eval_input("bump"), Ok(LiveEvent::Result("FnRef(\"bump\")".into())));

    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.eval_input("c.val"), Ok(LiveEvent::Result("Int(5)".into())));
}

#[test]
fn test_live_session_single_turn_unmeasured_qubit_tears() {
    let mut sess = LiveSession::new();
    let r = sess.eval_input("q := q_alloc(); tears()").unwrap();
    assert_eq!(r, LiveEvent::Result("Int(1)".into()));
}

#[test]
fn test_live_helper_and_entry_store_global_sync() {
    let mut session = LiveSession::new();
    assert_eq!(
        session.eval_input("acc :~ 10;").expect("bind acc"),
        LiveEvent::Result("Unit".into())
    );
    assert!(matches!(
        session
            .eval_input("inc :: () => quant { acc = acc + 1; out acc; }")
            .expect("define inc"),
        LiveEvent::Defined(_)
    ));
    // Helper mutates global acc; __live_entry reads updated global in same turn and across turns
    assert_eq!(
        session.eval_input("inc(); acc").expect("inc then read acc"),
        LiveEvent::Result("Int(11)".into())
    );
    assert_eq!(
        session.eval_input("acc").expect("acc persisted after helper"),
        LiveEvent::Result("Int(11)".into())
    );
    // Top-level entry fn mutates global acc and syncs back to SessionState.bindings
    assert_eq!(
        session
            .eval_input("apex :: () => quant { acc = acc + 5; out acc; }")
            .expect("apex mutates acc"),
        LiveEvent::Result("Int(16)".into())
    );
    assert_eq!(
        session.eval_input("acc").expect("acc persisted after apex"),
        LiveEvent::Result("Int(16)".into())
    );
    // Rewind restores pre-apex value
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(session.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(
        session.eval_input("acc").expect("acc rewound to 11"),
        LiveEvent::Result("Int(11)".into())
    );
}

#[test]
fn test_live_cross_turn_closures_nested_composites_actors_and_rewind() {
    // 1. REPL 5f: cross-turn closure with empty constants table on invocation turn (no OOB panic)
    let mut s5f = LiveSession::new();
    assert_eq!(s5f.eval_input("acc :~ 10;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(
        s5f.eval_input("f := || => acc + 5;"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert_eq!(s5f.eval_input("f()"), Ok(LiveEvent::Result("Int(15)".into())));

    // 2. REPL 5g: cross-turn closure with non-matching constant at index 0 in later turn
    let mut s5g = LiveSession::new();
    assert_eq!(s5g.eval_input("acc :~ 10;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(
        s5g.eval_input("f := || => acc + 5;"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert_eq!(
        s5g.eval_input("x := 999; f()"),
        Ok(LiveEvent::Result("Int(15)".into()))
    );
    // Rewind "x := 999; f()" and verify f() still produces Int(15)
    assert_eq!(s5g.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(s5g.eval_input("f()"), Ok(LiveEvent::Result("Int(15)".into())));

    // 3. Multi-turn nested closures, top-level fn/impl/form/prism/actor, StoreGlobal, and :rewind
    let mut sess = LiveSession::new();
    assert_eq!(
        sess.eval_input("g_acc :~ 10;"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert!(matches!(
        sess.eval_input("form Pair { a: quant, b: quant, }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert!(matches!(
        sess.eval_input("impl Pair { sum :: (self: Pair) => quant { out self.a + self.b; } }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert!(matches!(
        sess.eval_input("prism Box { Empty, Full(quant), }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert!(matches!(
        sess.eval_input(
            "actor Accum { total: quant, msg add(n: quant) { total = total + n; guard(total == 16, \"expected 16\"); } }"
        ),
        Ok(LiveEvent::Defined(_))
    ));
    assert!(matches!(
        sess.eval_input("bump_global :: (d: quant) => quant { g_acc = g_acc + d; out g_acc; }"),
        Ok(LiveEvent::Defined(_))
    ));
    // Nested closure created in turn T, called to produce inner closure in T+1, inner called in T+2
    assert_eq!(
        sess.eval_input(
            "make := |bias: quant| => |x: quant| => quant { p :~ Pair { a: bias, b: bump_global(x) }; p.b = p.b + 1; b := Box::Full(p.sum()); v := match b { Box::Full(n) => n, Box::Empty => 0 }; act := spawn Accum; send act, add(v); out v + 100; };"
        ),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert_eq!(
        sess.eval_input("runner := make(5);"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    // Clutter turn constants/bindings before invoking inner closure `runner`:
    // g_acc becomes 10 + 0 = 10, p = Pair{5, 11}, p.sum() = 16, Accum::add(16) passes guard, returns 116
    assert_eq!(
        sess.eval_input("noise := 999; label := \"decoy\"; runner(0)"),
        Ok(LiveEvent::Result("Int(116)".into()))
    );
    assert_eq!(
        sess.eval_input("g_acc"),
        Ok(LiveEvent::Result("Int(10)".into()))
    );
    // Rewind reading g_acc and runner(0), re-run runner(0):
    assert_eq!(sess.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    assert_eq!(sess.eval_input(":rewind"), Ok(LiveEvent::Rewound));
    // Re-running runner(0) after rewind returns Int(116)
    assert_eq!(
        sess.eval_input("runner(0)"),
        Ok(LiveEvent::Result("Int(116)".into()))
    );

    // 4. Closure created inside eval_top_level_items (`apex`) persists across turns
    let mut top_sess = LiveSession::new();
    assert_eq!(
        top_sess.eval_input("cb :~ |x: quant| => x;"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert_eq!(
        top_sess.eval_input("apex :: () => quant { cb = |x: quant| => x + 77; out 0; }"),
        Ok(LiveEvent::Result("Int(0)".into()))
    );
    assert_eq!(
        top_sess.eval_input("dummy := 42; cb(10)"),
        Ok(LiveEvent::Result("Int(87)".into()))
    );
}

#[test]
fn test_live_cross_turn_closure_globals_after_immutable_linear_consumption() {
    // Probes 6c / 6d / 6e: consuming immutable linear `q` shifts `a`/`b` in SessionState.bindings;
    // closures created inside top-level `make()` before consumption must still resolve `a`/`b` by name.
    let mut sess = LiveSession::new();
    assert_eq!(sess.eval_input("q := q_alloc();"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(sess.eval_input("a :~ 42;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(sess.eval_input("b :~ 100;"), Ok(LiveEvent::Result("Unit".into())));
    assert!(matches!(
        sess.eval_input(
            "make :: () => fn() => quant { out || => { a = a + 1; out a; }; }"
        ),
        Ok(LiveEvent::Defined(_))
    ));
    assert_eq!(sess.eval_input("f := make();"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(sess.eval_input("f()"), Ok(LiveEvent::Result("Int(43)".into())));
    assert_eq!(sess.eval_input("q_measure(q)"), Ok(LiveEvent::Result("Bool(true)".into())));
    assert_eq!(sess.eval_input("f()"), Ok(LiveEvent::Result("Int(44)".into())));
    assert_eq!(sess.eval_input("a"), Ok(LiveEvent::Result("Int(44)".into())));
    assert_eq!(sess.eval_input("b"), Ok(LiveEvent::Result("Int(100)".into())));

    // :rewind restores pre-f() state (`a == 43`, `b == 100`) and re-execution stays exact
    assert_eq!(sess.eval_input(":rewind"), Ok(LiveEvent::Rewound)); // b
    assert_eq!(sess.eval_input(":rewind"), Ok(LiveEvent::Rewound)); // a
    assert_eq!(sess.eval_input(":rewind"), Ok(LiveEvent::Rewound)); // f()
    assert_eq!(sess.eval_input("a"), Ok(LiveEvent::Result("Int(43)".into())));
    assert_eq!(sess.eval_input("f()"), Ok(LiveEvent::Result("Int(44)".into())));
    assert_eq!(sess.eval_input("b"), Ok(LiveEvent::Result("Int(100)".into())));

    // Probe 6c: read-only closure after `q >> scrub;`
    let mut s_scrub = LiveSession::new();
    assert_eq!(s_scrub.eval_input("q := q_alloc();"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(s_scrub.eval_input("a :~ 42;"), Ok(LiveEvent::Result("Unit".into())));
    assert!(matches!(
        s_scrub.eval_input("make :: () => fn() => quant { out || => a; }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert_eq!(s_scrub.eval_input("f := make();"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(s_scrub.eval_input("f()"), Ok(LiveEvent::Result("Int(42)".into())));
    assert_eq!(s_scrub.eval_input("q >> scrub;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(s_scrub.eval_input("f()"), Ok(LiveEvent::Result("Int(42)".into())));
}

#[test]
fn t5_live_01_cross_turn_actor_spawn_send() {
    let mut s = LiveSession::new();
    assert!(matches!(
        s.eval_input("actor C { count: quant, msg ping() { count += 1; } }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert_eq!(s.eval_input("c := spawn C;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(s.eval_input("send c, ping;"), Ok(LiveEvent::Result("Unit".into())));
}

#[test]
fn t5_live_02_top_level_apex_actor_roundtrip() {
    let mut s = LiveSession::new();
    assert!(matches!(
        s.eval_input("actor Counter { n: quant, msg inc(d: quant) { n += d; } }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert_eq!(s.eval_input("c := spawn Counter;"), Ok(LiveEvent::Result("Unit".into())));
    assert!(matches!(
        s.eval_input("apex :: () => quant { send c, inc(5); out 1; }"),
        Ok(LiveEvent::Defined(_) | LiveEvent::Result(_))
    ));
    assert_eq!(s.eval_input("c_ok := 1;"), Ok(LiveEvent::Result("Unit".into())));
}

#[test]
fn t5_live_03_option_some_expression_eval() {
    let mut s = LiveSession::new();
    assert_eq!(
        s.eval_input("Option::Some(42)"),
        Ok(LiveEvent::Result(
            "Enum { type_name: \"Option\", variant: \"Some\", payload: [Int(42)] }".into()
        ))
    );
}

#[test]
fn t5_live_04_generic_function_definition_and_call() {
    let mut s = LiveSession::new();
    assert!(matches!(
        s.eval_input("id<T> :: (x: T) => T { out x; }"),
        Ok(LiveEvent::Defined(_))
    ));
    assert_eq!(s.eval_input("id(42)"), Ok(LiveEvent::Result("Int(42)".into())));
}

#[test]
fn t5_live_05_scan_loop_in_repl() {
    let mut s = LiveSession::new();
    assert_eq!(s.eval_input("s :~ 0;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(
        s.eval_input("scan i over 0..5 { s += i; }"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert_eq!(s.eval_input("s"), Ok(LiveEvent::Result("Int(10)".into())));
}

#[test]
fn t5_live_06_typed_closure_survives_later_shadowing() {
    let mut s = LiveSession::new();
    assert_eq!(s.eval_input("x := 10;"), Ok(LiveEvent::Result("Unit".into())));
    assert_eq!(
        s.eval_input("f := || => x + 1;"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert_eq!(
        s.eval_input("x := \"boom\";"),
        Ok(LiveEvent::Result("Unit".into()))
    );
    assert_eq!(s.eval_input("f()"), Ok(LiveEvent::Result("Int(11)".into())));
}
