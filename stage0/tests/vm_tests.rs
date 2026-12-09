use obselete::{check, compile_to_bytecode, parse, run_vm, tokenize, VmValue};

#[test]
fn test_vm_arithmetic_evaluation() {
    let source = r#"
        fn main() -> i32 {
            return 40 + 2;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");
    let result = run_vm(&bytecode).expect("execution failed");

    assert_eq!(result, VmValue::Int(42));
}

#[test]
fn test_vm_complex_arithmetic_precedence() {
    let source = r#"
        fn main() -> i32 {
            return (10 * 4) + (6 / 2) - 1;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");
    let result = run_vm(&bytecode).expect("execution failed");

    assert_eq!(result, VmValue::Int(42));
}

#[test]
fn test_vm_locals_and_mutability() {
    let source = r#"
        fn main() -> i32 {
            let x = 10;
            let mut y = 20;
            y = y + 5;
            return x + y;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");
    let result = run_vm(&bytecode).expect("execution failed");

    assert_eq!(result, VmValue::Int(35));
}

#[test]
fn test_vm_if_else_branching() {
    let source_then = r#"
        fn main() -> i32 {
            let mut score = 50;
            if score > 40 {
                score = score * 2;
            } else {
                score = 0;
            }
            return score;
        }
    "#;
    let tokens = tokenize(source_then).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");
    let result = run_vm(&bytecode).expect("execution failed");
    assert_eq!(result, VmValue::Int(100));

    let source_else = r#"
        fn main() -> i32 {
            let mut score = 20;
            if score > 40 {
                score = score * 2;
            } else {
                score = 10;
            }
            return score;
        }
    "#;
    let tokens = tokenize(source_else).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");
    let result = run_vm(&bytecode).expect("execution failed");
    assert_eq!(result, VmValue::Int(10));
}

#[test]
fn test_vm_function_calls_with_args_and_return() {
    let source = r#"
        fn add(a: i32, b: i32) -> i32 {
            return a + b;
        }

        fn square(x: i32) -> i32 {
            return x * x;
        }

        fn main() -> i32 {
            let sum = add(3, 4);
            let sq = square(sum);
            return sq + 1;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");
    let result = run_vm(&bytecode).expect("execution failed");

    assert_eq!(result, VmValue::Int(50));
}

#[test]
fn test_vm_recursive_function_execution() {
    let source = r#"
        fn fib(n: i32) -> i32 {
            if n <= 1 {
                return n;
            } else {
                return fib(n - 1) + fib(n - 2);
            }
        }

        fn main() -> i32 {
            return fib(6);
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");
    let result = run_vm(&bytecode).expect("execution failed");

    assert_eq!(result, VmValue::Int(8));
}

fn eval_vm_src(source: &str) -> Result<VmValue, String> {
    let tokens = tokenize(source).map_err(|e| format!("lex: {:?}", e))?;
    let program = parse(&tokens).map_err(|e| format!("parse: {}", e.message))?;
    let typed = check(&program).map_err(|e| format!("type: {:?}", e.kind))?;
    let bytecode = compile_to_bytecode(&typed).map_err(|e| format!("codegen: {}", e.message))?;
    run_vm(&bytecode).map_err(|e| e.message)
}

#[test]
fn test_vm_m3_float_and_string_operations() {
    let val = eval_vm_src(
        r#"
        apex :: () => tik {
            x := 1.5;
            y := 2.5;
            sum := x + y;
            diff := y - x;
            prod := sum * 2.0;
            greeting := "hello" + " " + "world";
            out sum == 4.0 && diff == 1.0 && prod == 8.0 && greeting == "hello world" && !(greeting == "other");
        }
        "#,
    )
    .expect("float and string ops should succeed");
    assert_eq!(val, VmValue::Bool(true));
}

#[test]
fn test_vm_m3_int_bases_and_checked_overflow_errors() {
    let ok = eval_vm_src(
        r#"
        apex :: () => quant {
            h := 0x1a_2b;
            b := 0b1101_0010;
            o := 0o755;
            out (h & 0xff) + (b | 1) + (o ^ 7);
        }
        "#,
    )
    .expect("int bases and bitwise should succeed");
    assert_eq!(ok, VmValue::Int((0x1a2b & 0xff) + (0b1101_0010 | 1) + (0o755 ^ 7)));

    let ov = eval_vm_src(
        r#"
        apex :: () => quant {
            big := 9223372036854775807;
            out big + 1;
        }
        "#,
    )
    .expect_err("i64 overflow must return clean VmError");
    assert!(ov.to_lowercase().contains("overflow"));

    let min_div = eval_vm_src(
        r#"
        apex :: () => quant {
            m := -9223372036854775808;
            out m / -1;
        }
        "#,
    )
    .expect_err("i64::MIN / -1 must return clean VmError");
    assert!(min_div.to_lowercase().contains("overflow"));

    let div_zero = eval_vm_src(
        r#"
        apex :: () => quant {
            x := 10;
            out x / 0;
        }
        "#,
    )
    .expect_err("div by zero must return clean VmError");
    assert!(div_zero.to_lowercase().contains("zero"));
}

#[test]
fn test_vm_m3_loops_break_continue_and_50k_iterations() {
    let val = eval_vm_src(
        r#"
        apex :: () => quant {
            acc :~ 0;
            i :~ 0;
            spin {
                i = i + 1;
                if i == 3 { continue; }
                if i > 6 { break; }
                acc = acc + i;
            }
            for_sum :~ 0;
            scan k in 1..5 {
                if k == 2 { continue; }
                for_sum = for_sum + k;
            }
            out acc * 100 + for_sum;
        }
        "#,
    )
    .expect("spin/scan/break/continue should succeed");
    // acc = 1 + 2 + 4 + 5 + 6 = 18; for_sum = 1 + 3 + 4 = 8
    assert_eq!(val, VmValue::Int(1808));

    let big_loop = eval_vm_src(
        r#"
        apex :: () => quant {
            sum :~ 0;
            i :~ 0;
            while i < 50000 {
                sum = sum + 1;
                i = i + 1;
            }
            out sum;
        }
        "#,
    )
    .expect("50k iteration loop must succeed");
    assert_eq!(big_loop, VmValue::Int(50_000));
}

#[test]
fn test_vm_m3_structs_impl_enums_match_and_try() {
    let val = eval_vm_src(
        r#"
        form Counter { val: quant }
        impl Counter {
            bump :: (mut self, dx: quant) => quant {
                self.val = self.val + dx;
                out self.val;
            }
        }
        prism Step {
            Add(quant),
            Done,
        }
        apply_step :: (s: Step) => Result<quant, strand> {
            out match s {
                Step::Add(n) => Result::Ok(n * 2),
                Step::Done => Result::Err("done"),
            };
        }
        helper :: () => Result<quant, strand> {
            x := apply_step(Step::Add(21))?;
            out Result::Ok(x);
        }
        apex :: () => quant {
            c :~ Counter { val: 10 };
            v := c.bump(5);
            out match helper() {
                Result::Ok(n) => n + v,
                Result::Err(_) => -1,
            };
        }
        "#,
    )
    .expect("struct/impl/enum/match/? should succeed");
    assert_eq!(val, VmValue::Int(57));
}

#[test]
fn test_vm_m3_composites_closures_and_deep_recursion() {
    let val = eval_vm_src(
        r#"
        apply_fn :: (f: fn(quant) => quant, x: quant) => quant {
            out f(x);
        }
        rec_sum :: (n: quant) => quant {
            if n <= 0 { out 0; }
            out 1 + rec_sum(n - 1);
        }
        apex :: () => quant {
            v :~ [10, 20];
            v.push(30);
            m :~ Map::new();
            m.insert("k", 7);
            mv := match m.get("k") {
                Option::Some(val) => val,
                Option::None => 0,
            };
            bias := 5;
            adder := |x: quant| => quant { out x + bias; };
            out apply_fn(adder, v[2] + mv) + rec_sum(200);
        }
        "#,
    )
    .expect("composites, closures, and deep recursion must succeed");
    assert_eq!(val, VmValue::Int(30 + 7 + 5 + 200));
}

#[test]
fn test_vm_rejects_forged_actor_and_forged_or_scrubbed_caps() {
    use obselete::bytecode::{BytecodeModule, CompiledFunction, OpCode, Value};
    use obselete::capabilities::{CapKind, CapabilityKind};
    use obselete::primordial::{HostOp, PrimordialOp};
    use obselete::Vm;

    // 1. Send to forged ActorId(999)
    let forged_actor_bc = BytecodeModule {
        constants: vec![Value::Str("ping".into())],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::LoadLocal(0),
                OpCode::SendMsg(0, 0),
                OpCode::Return,
            ],
            num_locals: 1,
            qubit_param_slots: Vec::new(),
        }],
        closures: Vec::new(),
        struct_templates: Vec::new(),
        actors: Vec::new(),
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    let mut vm1 = Vm::new(&forged_actor_bc);
    let err1 = vm1
        .run_with_locals(vec![VmValue::ActorId(999)])
        .expect_err("forged actor id must be rejected");
    assert!(
        err1.message.contains("invalid or dead actor"),
        "got: {}",
        err1.message
    );

    // 2. Scrubbed Cap passed to HostOp::FsRead
    let scrubbed_cap_bc = BytecodeModule {
        constants: vec![Value::Str("Cargo.toml".into())],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::AllocCap(CapabilityKind::Fs),
                OpCode::StoreLocal(0),
                OpCode::LoadLocal(0),
                OpCode::Primordial(PrimordialOp::Lethes, 1),
                OpCode::Pop,
                OpCode::LoadLocal(0),
                OpCode::LoadConst(0),
                OpCode::HostCall(HostOp::FsRead, 2),
                OpCode::Return,
            ],
            num_locals: 1,
            qubit_param_slots: Vec::new(),
        }],
        closures: Vec::new(),
        struct_templates: Vec::new(),
        actors: Vec::new(),
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    let mut vm2 = Vm::new(&scrubbed_cap_bc);
    let err2 = vm2.run().expect_err("scrubbed @FsCap must be rejected");
    assert!(err2.message.contains("scrubbed"), "got: {}", err2.message);

    // 3. Forged Cap ID 999
    let forged_cap_bc = BytecodeModule {
        constants: vec![Value::Str("Cargo.toml".into())],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::LoadLocal(0),
                OpCode::LoadConst(0),
                OpCode::HostCall(HostOp::FsRead, 2),
                OpCode::Return,
            ],
            num_locals: 1,
            qubit_param_slots: Vec::new(),
        }],
        closures: Vec::new(),
        struct_templates: Vec::new(),
        actors: Vec::new(),
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    let mut vm3 = Vm::new(&forged_cap_bc);
    let err3 = vm3
        .run_with_locals(vec![VmValue::Cap {
            id: 999,
            kind: CapKind::Fs,
        }])
        .expect_err("forged cap id must be rejected");
    assert!(
        err3.message.contains("unknown capability"),
        "got: {}",
        err3.message
    );
}

#[test]
fn test_vm_with_cap_break_and_continue_unwinds_tears() {
    let continue_val = eval_vm_src(
        r#"
        apex :: () => quant {
            i :~ 0;
            while i < 3 {
                i = i + 1;
                with @FsCap as fs {
                    if i == 2 {
                        continue;
                    }
                }
            }
            guard(tears() == 0, "tears must be 0 after continue inside with @FsCap");
            out tears();
        }
        "#,
    )
    .expect("continue inside with @FsCap must unwind cap");
    assert_eq!(continue_val, VmValue::Int(0));

    let scan_val = eval_vm_src(
        r#"
        apex :: () => quant {
            scan i in 0..5 {
                with @FsCap as fs {
                    if i == 1 { continue; }
                    if i == 3 { break; }
                }
            }
            guard(tears() == 0, "tears must be 0 after break/continue inside with @FsCap");
            out tears();
        }
        "#,
    )
    .expect("scan break/continue inside with @FsCap must unwind cap");
    assert_eq!(scan_val, VmValue::Int(0));
}

#[test]
fn test_vm_cyclic_struct_display_and_json_no_stack_overflow() {
    let val = eval_vm_src(
        r#"
        form Node {
            val: quant,
            next: Option<Node>,
        }
        apex :: () => strand {
            n :~ Node { val: 1, next: Option::None };
            n.next = Option::Some(n);
            s := to_str(n);
            j := json_stringify(n);
            guard(s.contains("<cycle>") && j.contains("<cycle>"), "expected cycle marker");
            out s;
        }
        "#,
    )
    .expect("cyclic struct to_str and json_stringify must not overflow stack");
    match val {
        VmValue::Str(s) => assert!(s.contains("<cycle>"), "got: {}", s),
        other => panic!("expected Str, found {:?}", other),
    }
}

#[test]
fn test_vm_send_scoped_handler_vs_colliding_fn_call() {
    let val = eval_vm_src(
        r#"
        actor Alpha {
            hits: quant,
            msg work(n: quant) {
                hits = hits + n;
                guard(hits == 5, "Alpha::work expected 5");
            }
        }
        actor Beta {
            total: quant,
            msg receive(v: quant) {
                total = total + v;
                guard(total == 107, "Beta::receive expected 107");
            }
        }
        work :: (x: quant) => quant {
            out x + 100;
        }
        relay_beta :: (b: Beta) => quant {
            send b, work(7);
            out 1;
        }
        apex :: () => quant {
            a := spawn Alpha;
            b := spawn Beta;
            send a, work(5);
            out relay_beta(b);
        }
        "#,
    )
    .expect("scoped Send must invoke Alpha::work and pass fn work(7) payload to Beta::receive");
    assert_eq!(val, VmValue::Int(1));
}

#[test]
fn test_vm_send_zero_arg_second_handler_beats_top_level_fn() {
    let val = eval_vm_src(
        r#"
        actor ActorA {
            hits: quant,
            other_val: quant,
            msg other(x: quant) {
                other_val = x;
                guard(false, "BUG: send a, foo routed to ActorA::other instead of ActorA::foo");
            }
            msg foo() {
                hits = hits + 1;
            }
            msg check_hits(exp: quant) {
                guard(hits == exp, "ActorA::foo 0-arg handler hit count mismatch");
            }
        }
        foo :: () => quant {
            out 99;
        }
        apex :: () => quant {
            a := spawn ActorA;
            send a, foo();
            send a, foo;
            send a, check_hits(2);
            out 0;
        }
        "#,
    )
    .expect("0-arg second handler must beat top-level fn foo on bare send");
    assert_eq!(val, VmValue::Int(0));
}

#[test]
fn test_vm_send_local_var_precedes_zero_arg_handler_for_raw_payload() {
    let val = eval_vm_src(
        r#"
        actor Receiver {
            got: quant,
            msg take(x: quant) {
                got = x;
            }
            msg val() {
                guard(false, "local var must take precedence over 0-arg handler on bare send");
            }
            msg verify(exp: quant) {
                guard(got == exp, "Receiver::take did not receive local var payload");
            }
        }
        apex :: () => quant {
            r := spawn Receiver;
            val := 42;
            send r, val;
            send r, verify(42);
            out 0;
        }
        "#,
    )
    .expect("local variable must still be sent as raw payload to first handler");
    assert_eq!(val, VmValue::Int(0));
}

#[test]
fn test_vm_diamond_dag_equality_linear_time_deep_and_asymmetric_cycles() {
    // 1. Depth-26 diamond DAG equality must complete in linear time (< 500ms, vs ~10s O(2^26))
    let start = std::time::Instant::now();
    let dag26 = eval_vm_src(
        r#"
        form Dag {
            v: quant,
            l: Option<Dag>,
            r: Option<Dag>,
        }
        make_dag :: (depth: quant) => Dag {
            cur :~ Dag { v: 1, l: Option::None, r: Option::None };
            i :~ 0;
            while i < depth {
                nxt := Dag { v: i, l: Option::Some(cur), r: Option::Some(cur) };
                cur = nxt;
                i = i + 1;
            }
            out cur;
        }
        apex :: () => tik {
            a := make_dag(26);
            b := make_dag(26);
            out a == b && !(a != b);
        }
        "#,
    )
    .expect("depth-26 diamond dag eq should succeed");
    assert_eq!(dag26, VmValue::Bool(true));
    assert!(
        start.elapsed().as_millis() < 500,
        "diamond DAG equality regressed to non-linear time: {:?}",
        start.elapsed()
    );

    // 2. Depth-300 diamond DAG (>256 nesting depth) must still return true without depth cutoff
    let dag300 = eval_vm_src(
        r#"
        form Dag {
            v: quant,
            l: Option<Dag>,
            r: Option<Dag>,
        }
        make_dag :: (depth: quant) => Dag {
            cur :~ Dag { v: 1, l: Option::None, r: Option::None };
            i :~ 0;
            while i < depth {
                nxt := Dag { v: i, l: Option::Some(cur), r: Option::Some(cur) };
                cur = nxt;
                i = i + 1;
            }
            out cur;
        }
        apex :: () => tik {
            a := make_dag(300);
            b := make_dag(300);
            out a == b;
        }
        "#,
    )
    .expect("depth-300 diamond dag eq should succeed");
    assert_eq!(dag300, VmValue::Bool(true));

    // 3. Asymmetric cycles & unequal DAGs (bisimilar true vs non-bisimilar false)
    let cycles = eval_vm_src(
        r#"
        form Node {
            val: quant,
            next: Option<Node>,
        }
        apex :: () => tik {
            // 2-cycle (1 -> 1 -> ...) vs 1-cycle (1 -> 1 -> ...) => bisimilar true
            a1 :~ Node { val: 1, next: Option::None };
            a2 :~ Node { val: 1, next: Option::Some(a1) };
            a1.next = Option::Some(a2);

            c :~ Node { val: 1, next: Option::None };
            d :~ Node { val: 1, next: Option::None };
            d.next = Option::Some(d);
            c.next = Option::Some(d);

            // 2-cycle (1 -> 2 -> 1 -> ...) vs (1 -> 2 -> 2 -> ...) => false
            x1 :~ Node { val: 1, next: Option::None };
            x2 :~ Node { val: 2, next: Option::Some(x1) };
            x1.next = Option::Some(x2);

            y1 :~ Node { val: 1, next: Option::None };
            y2 :~ Node { val: 2, next: Option::None };
            y2.next = Option::Some(y2);
            y1.next = Option::Some(y2);

            out (a1 == c) && (x1 != y1) && !(x1 == y1);
        }
        "#,
    )
    .expect("asymmetric cycle equality should succeed");
    assert_eq!(cycles, VmValue::Bool(true));
}

fn run_t5_obs(src: &str) -> Result<VmValue, String> {
    let tokens = tokenize(src).map_err(|e| format!("{:?}", e))?;
    let program = parse(&tokens).map_err(|e| format!("{:?}", e))?;
    let typed = check(&program).map_err(|e| format!("{:?}", e))?;
    let bytecode = compile_to_bytecode(&typed).map_err(|e| format!("{:?}", e))?;
    run_vm(&bytecode).map_err(|e| format!("{:?}", e))
}

#[test]
fn t5_vm_01_nested_literal_pattern_in_match() {
    let src = r#"
        apex :: () => quant {
            x := Option::Some(1);
            out match x {
                Option::Some(1) => 42,
                Option::Some(_) => 10,
                Option::None => 0,
            };
        }
    "#;
    let res = run_t5_obs(src).expect("nested literal match pattern must succeed");
    assert_eq!(res, VmValue::Int(42));
}

#[test]
fn t5_vm_02_struct_vec_field_index_assign_and_clean_runtime_errors() {
    let vec_field_src = r#"
        form Holder { items: Vec<quant> }
        apex :: () => quant {
            h :~ Holder { items: [10, 20] };
            h.items[1] = 42;
            out h.items[1];
        }
    "#;
    assert_eq!(run_t5_obs(vec_field_src).unwrap(), VmValue::Int(42));

    let error_cases = [
        "apex :: () => quant { out 1 % 0; }\n",
        "apex :: () => quant { out 1 << 64; }\n",
        "apex :: () => quant { out 1 << -1; }\n",
        "apex :: () => quant { v :~ Vec::new(); out v.pop(); }\n",
        "apex :: () => quant { v := [10, 20]; out v[5]; }\n",
        "apex :: () => strand { out str_slice(\"abc\", -1, 2); }\n",
        "apex :: () => bool { _ := json_parse(\"{bad}\"); out true; }\n",
        "apex :: () => quant { _ := crypto_random_bytes(-1); out 0; }\n",
    ];
    for case in error_cases {
        let err = run_t5_obs(case).expect_err(&format!("expected clean VM error for: {}", case));
        assert!(!err.is_empty());
    }
}

