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

#[test]
fn test_with_process_cap_and_forged_runtime_cap_rejection() {
    use obselete::{compile_to_bytecode, run_vm};
    let proc_src = r#"
        apex :: () => tik {
            with @ProcessCap as pc {
                cwd := os_cwd(pc);
                out cwd.len() > 0;
            }
            out false;
        }
    "#;
    let tokens = tokenize(proc_src).unwrap();
    let program = parse(&tokens).unwrap();
    let typed = check(&program).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let val = run_vm(&bc).unwrap();
    assert_eq!(val, obselete::VmValue::Bool(true));

    // Runtime forgery: @FsCap passed to http_get expects @NetworkCap and must fail at runtime
    use obselete::bytecode::{BytecodeModule, CompiledFunction, OpCode, Value};
    use obselete::capabilities::CapabilityKind;
    use obselete::primordial::HostOp;
    let forged_bc = BytecodeModule {
        constants: vec![Value::Str("http://127.0.0.1:9".into())],
        functions: vec![CompiledFunction {
            name: "main".into(),
            arity: 0,
            instructions: vec![
                OpCode::LoadConst(0),
                OpCode::AllocCap(CapabilityKind::Fs),
                OpCode::HostCall(HostOp::HttpGet, 2),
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
    let err = run_vm(&forged_bc).expect_err("wrong capability kind must fail at runtime");
    assert!(err.message.contains("@NetworkCap"));
}

#[test]
fn test_scrub_capability_rejects_use_after_scrub() {
    let src = r#"
        apex :: () => quant {
            with @FsCap as fc {
                fc >> scrub;
                _ := fs_exists("Cargo.toml", fc);
            }
            out 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    let err = check(&program).expect_err("use after scrub on capability must fail");
    assert!(matches!(err.kind, TypeErrorKind::LinearValueUsedAfterMove(_)));
}

