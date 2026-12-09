use obselete::{check, compile_to_bytecode, parse, run_vm, tokenize, TypeErrorKind, Vm, VmValue};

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

#[test]
fn test_vm_genuine_q_alloc_and_q_measure_execution() {
    let src_one = r#"
        apex :: () => tik {
            q := q_alloc();
            out q_measure(q);
        }
    "#;
    let tokens = tokenize(src_one).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let val = run_vm(&bc).unwrap();
    assert_eq!(val, VmValue::Bool(true));

    let src_zero = r#"
        apex :: () => tik {
            q := q_alloc(bhool);
            out q_measure(q);
        }
    "#;
    let tokens0 = tokenize(src_zero).unwrap();
    let ast0 = parse(&tokens0).unwrap();
    let typed0 = check(&ast0).unwrap();
    let bc0 = compile_to_bytecode(&typed0).unwrap();
    let val0 = run_vm(&bc0).unwrap();
    assert_eq!(val0, VmValue::Bool(false));

    // Verify Vm::step_back rewinds collapsed_qubits
    let mut vm = Vm::new(&bc);
    vm.init_entry().unwrap();
    assert!(vm.quantum_state().1.is_empty());
    while vm.quantum_state().1.is_empty() {
        if vm.step_forward().unwrap().is_some() {
            break;
        }
    }
    assert_eq!(vm.quantum_state().1.len(), 1);
    vm.step_back().unwrap();
    assert_eq!(vm.quantum_state().1.len(), 0);
}

#[test]
fn test_vm_actor_ping_chain_fifo_and_cascade() {
    let src = r#"
        actor StageB {
            total: quant,
            msg push_val(v: quant) {
                total = total * 10 + v;
                guard(total == 2 || total == 23, "fifo order broken");
            }
        }
        actor StageA {
            next_id: quant,
            msg relay(b: StageB, v: quant) {
                send b, push_val(v);
            }
        }
        apex :: () => quant {
            b := spawn StageB;
            a := spawn StageA;
            send b, push_val(2);
            send a, relay(b, 3);
            out 42;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let val = run_vm(&bc).unwrap();
    assert_eq!(val, VmValue::Int(42));
}

#[test]
fn test_vm_qubit_superposition_double_measure_and_scrub() {
    let super_src = r#"
        apex :: () => quant {
            q := q_alloc();
            m := q_measure(q);
            leaked := tears();
            if m { out leaked + 1; } else { out leaked + 2; }
        }
    "#;
    let tokens = tokenize(super_src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    assert_eq!(res, VmValue::Int(1));

    let scrub_src = r#"
        apex :: () => quant {
            q1 := q_alloc(true);
            q2 := q_alloc();
            before := tears();
            q1 >> scrub;
            after_one := tears();
            q2 >> scrub;
            after_two := tears();
            out before * 100 + after_one * 10 + after_two;
        }
    "#;
    let tokens2 = tokenize(scrub_src).unwrap();
    let ast2 = parse(&tokens2).unwrap();
    let typed2 = check(&ast2).unwrap();
    let bc2 = compile_to_bytecode(&typed2).unwrap();
    let res2 = run_vm(&bc2).unwrap();
    assert_eq!(res2, VmValue::Int(210));

    // Double-measurement of the same runtime qubit id at VM level must fail
    use obselete::bytecode::{BytecodeModule, CompiledFunction, OpCode, Value};
    use obselete::primordial::PrimordialOp;
    let double_bc = BytecodeModule {
        constants: vec![Value::Bool(true)],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::LoadConst(0),
                OpCode::Primordial(PrimordialOp::QAlloc, 1),
                OpCode::Dup,
                OpCode::Primordial(PrimordialOp::QMeasure, 1),
                OpCode::Pop,
                OpCode::Primordial(PrimordialOp::QMeasure, 1),
                OpCode::Return,
            ],
            num_locals: 0,
            qubit_param_slots: Vec::new(),
        }],
        closures: Vec::new(),
        struct_templates: Vec::new(),
        actors: Vec::new(),
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    let err = run_vm(&double_bc).expect_err("double measure in VM must error");
    assert!(err.message.to_lowercase().contains("collapsed") || err.message.to_lowercase().contains("already"));

    // Use-after-scrub qubit at VM level must fail
    let uas_qubit_bc = BytecodeModule {
        constants: Vec::new(),
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::Primordial(PrimordialOp::QAlloc, 0),
                OpCode::Dup,
                OpCode::Primordial(PrimordialOp::Lethes, 1),
                OpCode::Pop,
                OpCode::Primordial(PrimordialOp::QMeasure, 1),
                OpCode::Return,
            ],
            num_locals: 0,
            qubit_param_slots: Vec::new(),
        }],
        closures: Vec::new(),
        struct_templates: Vec::new(),
        actors: Vec::new(),
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    let err_uas = run_vm(&uas_qubit_bc).expect_err("use-after-scrub qubit must error");
    assert!(
        err_uas.message.contains("zeroized") || err_uas.message.contains("scrub"),
        "unexpected error: {}",
        err_uas.message
    );
}

#[test]
fn test_vm_scrub_enum_and_map_linear_and_step_back() {
    use obselete::bytecode::{BytecodeModule, CompiledFunction, OpCode, Value};
    use obselete::primordial::PrimordialOp;

    // 1. Option::Some(q_alloc()) >> scrub leaves tears() == 0
    let enum_src = r#"
        apex :: () => quant {
            o := Option::Some(q_alloc());
            before := tears();
            o >> scrub;
            after := tears();
            out before * 10 + after;
        }
    "#;
    let tokens = tokenize(enum_src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    assert_eq!(run_vm(&bc).unwrap(), VmValue::Int(10));

    // 2. Use-after-scrub when a qubit wrapped in Option::Some is scrubbed then extracted & measured
    let uas_enum_bc = BytecodeModule {
        constants: vec![Value::Str("Option".into()), Value::Str("Some".into())],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::Primordial(PrimordialOp::QAlloc, 0),
                OpCode::MakeEnum(0, 1, 1),
                OpCode::Dup,
                OpCode::Primordial(PrimordialOp::Lethes, 1),
                OpCode::Pop,
                OpCode::ExtractEnumField(0),
                OpCode::Primordial(PrimordialOp::QMeasure, 1),
                OpCode::Return,
            ],
            num_locals: 0,
            qubit_param_slots: Vec::new(),
        }],
        closures: Vec::new(),
        struct_templates: Vec::new(),
        actors: Vec::new(),
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    let err = run_vm(&uas_enum_bc).expect_err("use-after-scrub through Enum must error");
    assert!(
        err.message.contains("zeroized") || err.message.contains("scrub"),
        "unexpected error: {}",
        err.message
    );

    // 3. Map containing linear Qubit: scrub zeroes tears(), step_back() restores Map + live count
    let map_src = r#"
        apex :: () => quant {
            m :~ Map::new();
            m.insert("k", q_alloc());
            before := tears();
            m >> scrub;
            after := tears();
            out before * 10 + after;
        }
    "#;
    let tokens_m = tokenize(map_src).unwrap();
    let ast_m = parse(&tokens_m).unwrap();
    let typed_m = check(&ast_m).unwrap();
    let bc_m = compile_to_bytecode(&typed_m).unwrap();
    let mut vm = Vm::new(&bc_m);
    vm.init_entry().unwrap();
    let mut steps = 0usize;
    while vm.step_forward().unwrap().is_none() {
        steps += 1;
    }
    assert!(steps > 4);
    for _ in 0..steps {
        vm.step_back().unwrap();
    }
    let replayed = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(replayed, VmValue::Int(10));

    // 4. Cyclic self-referential Map containing a Qubit does not infinite-loop on scrub
    let cyclic_map_bc = BytecodeModule {
        constants: vec![Value::Str("self".into()), Value::Str("q".into())],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::AllocMap,
                OpCode::StoreLocal(0),
                OpCode::LoadLocal(0),
                OpCode::LoadConst(0),
                OpCode::LoadLocal(0),
                OpCode::IndexSet,
                OpCode::Pop,
                OpCode::LoadLocal(0),
                OpCode::LoadConst(1),
                OpCode::Primordial(PrimordialOp::QAlloc, 0),
                OpCode::IndexSet,
                OpCode::Pop,
                OpCode::LoadLocal(0),
                OpCode::Primordial(PrimordialOp::Lethes, 1),
                OpCode::Pop,
                OpCode::Primordial(PrimordialOp::Tears, 0),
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
    assert_eq!(run_vm(&cyclic_map_bc).unwrap(), VmValue::Int(0));
}

#[test]
fn test_vm_try_unwrap_drains_ready_actors_and_step_back() {
    let ok_src = r#"
        actor Worker {
            total: quant,
            msg bump(x: quant) {
                total = total + x;
                guard(total == 5, "actor_bump_failed");
            }
        }
        helper :: () => Option<quant> {
            out Option::None;
        }
        apex :: () => Option<quant> {
            w := spawn Worker;
            send w, bump(5);
            v := helper()?;
            out Option::Some(v);
        }
    "#;
    let tokens = tokenize(ok_src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let mut vm = Vm::new(&bc);
    vm.init_entry().unwrap();
    let mut steps = 0usize;
    let res = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
        steps += 1;
    };
    assert_eq!(
        res,
        VmValue::Enum {
            type_name: "Option".to_string(),
            variant: "None".to_string(),
            payload: Vec::new(),
        }
    );
    for _ in 0..=steps {
        vm.step_back().unwrap();
    }
    let replayed = loop {
        if let Some(v) = vm.step_forward().unwrap() {
            break v;
        }
    };
    assert_eq!(replayed, res);

    // Unforgeable check: actor handler runs after apex early-returns via `?`
    let marker_src = r#"
        actor Marker {
            flag: quant,
            msg trip(x: quant) {
                guard(x == 0, "actor_ran_on_try_unwrap");
            }
        }
        helper :: () => Option<quant> {
            out Option::None;
        }
        apex :: () => Option<quant> {
            m := spawn Marker;
            send m, trip(1);
            v := helper()?;
            out Option::Some(v);
        }
    "#;
    let tokens2 = tokenize(marker_src).unwrap();
    let ast2 = parse(&tokens2).unwrap();
    let typed2 = check(&ast2).unwrap();
    let bc2 = compile_to_bytecode(&typed2).unwrap();
    let err = run_vm(&bc2).expect_err("queued actor must drain on TryUnwrap early return");
    assert!(
        err.message.contains("actor_ran_on_try_unwrap"),
        "unexpected error: {}",
        err.message
    );
}

#[test]
fn test_vm_bodyless_actor_handler_scrubs_qubit_and_wrapped_linear_args() {
    // 1. Direct qubit sent to bodyless actor handler must be scrubbed before Reporter runs
    let src = r#"
        actor Sink {
            msg drop_q(q: qubit)
        }
        actor Reporter {
            msg check() {
                guard(tears() == 0, "tears must be 0 after bodyless handler drops qubit");
            }
        }
        apex :: () => quant {
            s := spawn Sink;
            r := spawn Reporter;
            q := q_alloc();
            send s, drop_q(q);
            send r, check();
            out 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    assert_eq!(run_vm(&bc).unwrap(), VmValue::Int(0));

    // 2. Qubit & Cap inside heap Vec/Map/Enum sent to bodyless handler are recursively scrubbed
    use obselete::bytecode::{
        ActorHandlerInfo, ActorTemplate, BytecodeModule, CompiledFunction, OpCode, Value,
    };
    use obselete::capabilities::CapabilityKind;
    use obselete::primordial::PrimordialOp;

    let wrapped_bc = BytecodeModule {
        constants: vec![
            Value::Str("drop_wrapped".into()),
            Value::Str("check".into()),
            Value::Str("Option".into()),
            Value::Str("Some".into()),
            Value::Int(0),
            Value::Str("wrapped linear leak".into()),
        ],
        functions: vec![
            // fn 0: main
            CompiledFunction {
                name: "main".into(),
                arity: 0,
                instructions: vec![
                    OpCode::SpawnActor(0),
                    OpCode::StoreLocal(0),
                    OpCode::LoadLocal(0),
                    OpCode::Primordial(PrimordialOp::QAlloc, 0),
                    OpCode::MakeEnum(2, 3, 1),
                    OpCode::AllocCap(CapabilityKind::Fs),
                    OpCode::AllocVec(2),
                    OpCode::SendMsg(0, 1),
                    OpCode::Pop,
                    OpCode::LoadLocal(0),
                    OpCode::SendMsg(1, 0),
                    OpCode::Return,
                ],
                num_locals: 1,
                qubit_param_slots: Vec::new(),
            },
            // fn 1: Actor::check -> guard(tears() == 0, "wrapped linear leak")
            CompiledFunction {
                name: "__actor_Sink__check".into(),
                arity: 0,
                instructions: vec![
                    OpCode::Primordial(PrimordialOp::Tears, 0),
                    OpCode::LoadConst(4),
                    OpCode::Equal,
                    OpCode::LoadConst(5),
                    OpCode::Primordial(PrimordialOp::Lament, 2),
                    OpCode::Return,
                ],
                num_locals: 0,
                qubit_param_slots: Vec::new(),
            },
        ],
        closures: Vec::new(),
        struct_templates: Vec::new(),
        actors: vec![ActorTemplate {
            name: "Sink".into(),
            field_names: Vec::new(),
            default_fields: Vec::new(),
            handlers: vec![
                ActorHandlerInfo {
                    name: "drop_wrapped".into(),
                    fn_idx: None,
                    arity: 1,
                },
                ActorHandlerInfo {
                    name: "check".into(),
                    fn_idx: Some(1),
                    arity: 0,
                },
            ],
        }],
        entry_point: Some(0),
        repl_global_names: Vec::new(),
    };
    assert_eq!(run_vm(&wrapped_bc).unwrap(), VmValue::Unit);
}

