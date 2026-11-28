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
