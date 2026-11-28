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
