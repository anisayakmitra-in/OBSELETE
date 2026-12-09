use obselete::{check, compile_to_bytecode, parse, tokenize, Vm};

#[test]
fn test_time_travel_step_forward_and_rewind_step_back() {
    let source = r#"
        fn main() -> i32 {
            let mut x = 10;
            x = x + 5;
            x = x * 2;
            return x;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().expect("vm initialization failed");

    // Execute multiple steps forward
    let mut steps = 0;
    while steps < 8 {
        vm.step_forward().expect("step forward failed");
        steps += 1;
    }

    let mid_stack = vm.get_stack().to_vec();
    let mid_ip = vm.get_current_ip();

    // Take 3 more steps forward
    for _ in 0..3 {
        vm.step_forward().expect("step forward failed");
    }

    assert_ne!(vm.get_current_ip(), mid_ip);

    // Now Time-Travel: step back 3 times!
    for _ in 0..3 {
        vm.step_back().expect("step back failed");
    }

    // Must match the exact previous state!
    assert_eq!(vm.get_current_ip(), mid_ip);
    assert_eq!(vm.get_stack(), &mid_stack);
}

#[test]
fn test_time_travel_genesis_error_on_empty_history() {
    let source = r#"
        fn main() -> i32 {
            return 42;
        }
    "#;

    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().expect("vm initialization failed");

    let err = vm.step_back().expect_err("should error at genesis state");
    assert!(err.message.contains("genesis") || err.message.contains("empty"));
}

#[test]
fn test_time_travel_step_back_restores_heap_composites_and_loops() {
    let source = r#"
        form Boxed { val: quant }
        apex :: () => quant {
            v :~ [1, 2];
            v.push(3);
            b :~ Boxed { val: 10 };
            b.val = b.val + v[2];
            i :~ 0;
            while i < 4 {
                b.val = b.val + i;
                i = i + 1;
            }
            out b.val;
        }
    "#;
    let tokens = tokenize(source).unwrap();
    let program = parse(&tokens).unwrap();
    let typed = check(&program).unwrap();
    let bytecode = compile_to_bytecode(&typed).unwrap();

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().unwrap();

    let mut total_steps = 0usize;
    let mut midpoint_cycles = 0u64;
    let mut midpoint_stack = Vec::new();
    let mut midpoint_ip = 0usize;
    while vm.step_forward().unwrap().is_none() {
        total_steps += 1;
        if total_steps == 12 {
            midpoint_cycles = vm.cycle_count;
            midpoint_stack = vm.get_stack().to_vec();
            midpoint_ip = vm.get_current_ip();
        }
    }
    assert!(total_steps > 15);
    let steps_back = (total_steps + 1) - 12;
    for _ in 0..steps_back {
        vm.step_back().unwrap();
    }
    assert_eq!(vm.cycle_count, midpoint_cycles);
    assert_eq!(vm.get_current_ip(), midpoint_ip);
    assert_eq!(vm.get_stack(), &midpoint_stack);

    let final_val = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(final_val, obselete::VmValue::Int(19));
}

#[test]
fn test_time_travel_step_back_across_calls_with_cap_and_actors() {
    let source = r#"
        actor Worker {
            acc: quant,
            msg add(x: quant) {
                acc = acc + x;
            }
        }
        helper :: (a: quant) => quant {
            out a * 3;
        }
        apex :: () => quant {
            with @FsCap as _fs {
                w := spawn Worker;
                send w, add(4);
            }
            out helper(7);
        }
    "#;
    let tokens = tokenize(source).unwrap();
    let program = parse(&tokens).unwrap();
    let typed = check(&program).unwrap();
    let bytecode = compile_to_bytecode(&typed).unwrap();

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().unwrap();

    let mut steps = 0usize;
    while vm.step_forward().unwrap().is_none() {
        steps += 1;
    }
    assert!(steps > 5);
    for _ in 0..5 {
        vm.step_back().unwrap();
    }
    let val = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(val, obselete::VmValue::Int(21));
}

#[test]
fn test_time_travel_step_back_call_value_and_callable_field() {
    use obselete::bytecode::{BytecodeModule, CompiledFunction, OpCode, Value};
    use obselete::VmValue;

    let source = r#"
        form Handler {
            cb: fn(quant) => quant,
            fn_cb: fn(quant) => quant,
        }
        triple :: (x: quant) => quant {
            loc := x * 3;
            out loc;
        }
        apply :: (f: fn(quant) => quant, x: quant) => quant {
            out f(x);
        }
        apex :: () => quant {
            bias := 5;
            clos := |x: quant| => quant {
                tmp := x * 2;
                out tmp + bias;
            };
            h := Handler {
                cb: |x: quant| => quant {
                    tmp := x + bias;
                    out tmp * 2;
                },
                fn_cb: triple,
            };
            a := apply(clos, 10);
            b := h.cb(7);
            c := h.fn_cb(4);
            out a * 10000 + b * 100 + c;
        }
    "#;
    let tokens = tokenize(source).unwrap();
    let program = parse(&tokens).unwrap();
    let typed = check(&program).unwrap();
    let bytecode = compile_to_bytecode(&typed).unwrap();

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().unwrap();

    let mut total_steps = 0usize;
    let mut snapshots: Vec<(u64, usize, Vec<VmValue>)> = Vec::new();
    while vm.step_forward().unwrap().is_none() {
        snapshots.push((vm.cycle_count, vm.get_current_ip(), vm.get_stack().to_vec()));
        total_steps += 1;
    }
    assert!(total_steps > 10);

    // Step back all the way to genesis, checking exact stack & ip at every step!
    for idx in (0..total_steps).rev() {
        vm.step_back().unwrap();
        let (exp_cycles, exp_ip, exp_stack) = &snapshots[idx];
        assert_eq!(vm.cycle_count, *exp_cycles);
        assert_eq!(vm.get_current_ip(), *exp_ip);
        assert_eq!(vm.get_stack(), exp_stack.as_slice());
    }
    // One more step_back rewinds the final step back to genesis
    vm.step_back().unwrap();
    assert!(vm.step_back().is_err(), "must be at genesis");

    // Replay forward from genesis and confirm exact result:
    // a = 10*2 + 5 = 25; b = (7 + 5)*2 = 24; c = 4*3 = 12 => 252412
    let replayed = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(replayed, VmValue::Int(252_412));

    // Verify CallMethod Closure arm rejects mismatched arity cleanly
    let bad_arity_bc = BytecodeModule {
        constants: vec![Value::Str("cb".into())],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::MakeClosure(0, 0),
                OpCode::AllocStruct(0),
                OpCode::LoadConst(0),
                OpCode::LoadConst(0),
                OpCode::CallMethod(0, 2),
                OpCode::Return,
            ],
            num_locals: 0,
            qubit_param_slots: Vec::new(),
        }],
        closures: vec![std::sync::Arc::new(CompiledFunction {
            name: "__closure_0".into(),
            arity: 1,
            instructions: vec![OpCode::LoadLocal(0), OpCode::Return],
            num_locals: 1,
            qubit_param_slots: Vec::new(),
        })],
        struct_templates: vec![("Handler".into(), vec!["cb".into()])],
        actors: Vec::new(),
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    let mut bad_vm = Vm::new(&bad_arity_bc);
    let err = bad_vm
        .run()
        .expect_err("CallMethod closure arity mismatch must error");
    assert!(
        err.message.contains("expects 1 argument(s), got 2"),
        "unexpected error: {}",
        err.message
    );
}

#[test]
fn test_time_travel_step_back_actors_to_genesis_and_replay() {
    let source = r#"
        actor Worker {
            acc: quant,
            msg add(v: quant) {
                acc = acc + v;
            }
        }
        apex :: () => quant {
            w := spawn Worker;
            send w, add(10);
            send w, add(32);
            out 99;
        }
    "#;
    let tokens = tokenize(source).unwrap();
    let program = parse(&tokens).unwrap();
    let typed = check(&program).unwrap();
    let bytecode = compile_to_bytecode(&typed).unwrap();

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().unwrap();
    let mut steps = 0usize;
    while vm.step_forward().unwrap().is_none() {
        steps += 1;
        assert!(steps < 10_000);
    }
    for _ in 0..=steps {
        vm.step_back().unwrap();
    }
    assert!(vm.step_back().is_err(), "genesis must error");
    let replayed = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(replayed, obselete::VmValue::Int(99));
}

#[test]
fn test_time_travel_bodyless_actor_handler_step_back() {
    let source = r#"
        actor Iface {
            msg ping(x: quant)
        }
        actor Worker {
            acc: quant,
            msg add(x: quant) {
                acc = acc + x;
                guard(acc == 10, "worker acc expected 10");
            }
        }
        apex :: () => quant {
            i := spawn Iface;
            w := spawn Worker;
            send i, ping(1);
            send i, ping(2);
            send w, add(10);
            out 42;
        }
    "#;
    let tokens = tokenize(source).unwrap();
    let program = parse(&tokens).unwrap();
    let typed = check(&program).unwrap();
    let bytecode = compile_to_bytecode(&typed).unwrap();

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().unwrap();
    while vm.step_forward().unwrap().is_none() {}
    while vm.step_back().is_ok() {}
    let final_val = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(final_val, obselete::VmValue::Int(42));
}

#[test]
fn test_time_travel_bodyless_actor_qubit_scrub_step_back_and_replay() {
    use obselete::VmValue;

    let source = r#"
        actor Sink {
            msg drop_q(q: qubit)
        }
        actor Reporter {
            msg check() {
                guard(tears() == 0, "tears must be 0 after bodyless pop");
            }
        }
        apex :: () => quant {
            s := spawn Sink;
            r := spawn Reporter;
            q := q_alloc();
            send s, drop_q(q);
            send r, check();
            out 77;
        }
    "#;
    let tokens = tokenize(source).unwrap();
    let program = parse(&tokens).unwrap();
    let typed = check(&program).unwrap();
    let bytecode = compile_to_bytecode(&typed).unwrap();

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().unwrap();
    let mut total_steps = 0usize;
    let mut snapshots: Vec<(u64, usize, Vec<VmValue>)> = Vec::new();
    while vm.step_forward().unwrap().is_none() {
        snapshots.push((vm.cycle_count, vm.get_current_ip(), vm.get_stack().to_vec()));
        total_steps += 1;
    }
    assert!(total_steps > 5);

    for idx in (0..total_steps).rev() {
        vm.step_back().unwrap();
        let (exp_cycles, exp_ip, exp_stack) = &snapshots[idx];
        assert_eq!(vm.cycle_count, *exp_cycles);
        assert_eq!(vm.get_current_ip(), *exp_ip);
        assert_eq!(vm.get_stack(), exp_stack.as_slice());
    }
    vm.step_back().unwrap();
    assert!(vm.step_back().is_err(), "must be at genesis");

    let replayed = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(replayed, VmValue::Int(77));
}

#[test]
fn t5_tt_01_actor_and_loop_step_back_and_replay_exact() {
    let source = r#"
        actor Tally {
            total: quant,
            msg add(v: quant) {
                total += v;
            }
        }

        apex :: () => quant {
            a := spawn Tally;
            acc :~ 0;
            scan i over 1..5 {
                acc += i;
                send a, add(i);
            }
            out acc + leaks();
        }
    "#;
    let tokens = tokenize(source).expect("lexing failed");
    let program = parse(&tokens).expect("parsing failed");
    let typed = check(&program).expect("type checking failed");
    let bytecode = compile_to_bytecode(&typed).expect("codegen failed");

    let mut vm = Vm::new(&bytecode);
    vm.init_entry().expect("init");
    let mut snapshots = Vec::new();
    while vm.step_forward().expect("step forward").is_none() {
        snapshots.push((vm.get_current_ip(), vm.get_stack().to_vec()));
    }
    for (exp_ip, exp_stack) in snapshots.iter().rev() {
        vm.step_back().expect("step back");
        assert_eq!(vm.get_current_ip(), *exp_ip);
        assert_eq!(vm.get_stack(), exp_stack.as_slice());
    }
    vm.step_back().expect("step back to genesis");
    let replayed = loop {
        if let Some(v) = vm.step_forward().expect("replay forward") {
            break v;
        }
    };
    assert_eq!(replayed, obselete::VmValue::Int(10));
}
