use obselete::{check, parse, tokenize};
use obselete::wasm_emitter::emit_wasm;
use obselete::native_emitter::emit_pe_exe;

#[test]
fn test_emit_wasm_binary_from_scratch() {
    let src = r#"
        fn main() -> i32 {
            return 42;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();

    let wasm_bytes = emit_wasm(&typed).expect("Wasm emission failed");

    // 1. Check WebAssembly Magic number: \0asm
    assert_eq!(&wasm_bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
    // 2. Check Wasm Version: 1
    assert_eq!(&wasm_bytes[4..8], &[0x01, 0x00, 0x00, 0x00]);
    // 3. Must contain sections (length > 8)
    assert!(wasm_bytes.len() > 20);
}

#[test]
fn test_emit_pe_exe_binary_from_scratch() {
    let src = r#"
        fn main() -> i32 {
            return 42;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();

    let exe_bytes = emit_pe_exe(&typed).expect("PE .exe emission failed");

    // 1. Check DOS Header Magic: "MZ"
    assert_eq!(&exe_bytes[0..2], b"MZ");
    // 2. Check e_lfanew pointer to PE header at offset 0x3C
    let pe_offset = u32::from_le_bytes(exe_bytes[0x3C..0x40].try_into().unwrap()) as usize;
    assert!(pe_offset > 0x40);
    // 3. Check PE Signature: "PE\0\0"
    assert_eq!(&exe_bytes[pe_offset..pe_offset + 4], b"PE\0\0");
    // 4. Check Machine Type x86_64: 0x8664
    assert_eq!(&exe_bytes[pe_offset + 4..pe_offset + 6], &[0x64, 0x86]);
}
