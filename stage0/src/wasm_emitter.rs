use crate::ast::{Expr, ExprKind, Stmt};
use crate::types::TypedProgram;

#[derive(Debug)]
pub enum WasmError {
    NoMainFunction,
    UnsupportedExpression(String),
}

pub fn encode_u_leb128(mut value: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
    buf
}

pub fn encode_i_leb128(mut value: i64) -> Vec<u8> {
    let mut buf = Vec::new();
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        let sign_bit = (byte & 0x40) != 0;
        if (value == 0 && !sign_bit) || (value == -1 && sign_bit) {
            buf.push(byte);
            break;
        } else {
            buf.push(byte | 0x80);
        }
    }
    buf
}

fn emit_section(id: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(id);
    out.extend(encode_u_leb128(payload.len()));
    out.extend_from_slice(payload);
    out
}

pub fn emit_wasm(program: &TypedProgram) -> Result<Vec<u8>, WasmError> {
    let main_fn = program
        .functions
        .iter()
        .find(|f| f.name == "main" || f.name == "nexus" || f.name == "apex")
        .ok_or(WasmError::NoMainFunction)?;

    let mut wasm = Vec::new();
    // 1. Magic & Version Header
    wasm.extend_from_slice(&[0x00, 0x61, 0x73, 0x6D]); // \0asm
    wasm.extend_from_slice(&[0x01, 0x00, 0x00, 0x00]); // version 1

    // 2. Type Section (Section 1)
    // functype: () -> i32: 0x60, params: 0, results: 1, 0x7F (i32)
    let mut type_payload = Vec::new();
    type_payload.extend(encode_u_leb128(1)); // 1 type
    type_payload.push(0x60); // func form
    type_payload.push(0x00); // 0 params
    type_payload.push(0x01); // 1 result
    type_payload.push(0x7F); // i32
    wasm.extend(emit_section(1, &type_payload));

    // 3. Function Section (Section 3)
    // List of type indices for functions: [0]
    let mut func_payload = Vec::new();
    func_payload.extend(encode_u_leb128(1)); // 1 function
    func_payload.extend(encode_u_leb128(0)); // type index 0
    wasm.extend(emit_section(3, &func_payload));

    // 4. Export Section (Section 7)
    // Export name "main", kind 0 (func), func index 0
    let mut export_payload = Vec::new();
    export_payload.extend(encode_u_leb128(1)); // 1 export
    let name_bytes = b"main";
    export_payload.extend(encode_u_leb128(name_bytes.len()));
    export_payload.extend_from_slice(name_bytes);
    export_payload.push(0x00); // func export
    export_payload.extend(encode_u_leb128(0)); // func index 0
    wasm.extend(emit_section(7, &export_payload));

    // 5. Code Section (Section 10)
    // Function body bytecode
    let mut code_body = Vec::new();
    code_body.extend(encode_u_leb128(0)); // 0 local declarations

    // Compile statements
    for stmt in &main_fn.body.stmts {
        match stmt {
            Stmt::Return { value: Some(expr), .. } => {
                emit_wasm_expr(expr, &mut code_body)?;
            }
            Stmt::Expr { expr, .. } => {
                emit_wasm_expr(expr, &mut code_body)?;
                code_body.push(0x1A); // drop
            }
            _ => {}
        }
    }
    code_body.push(0x0B); // end instruction

    let mut code_payload = Vec::new();
    code_payload.extend(encode_u_leb128(1)); // 1 function body
    code_payload.extend(encode_u_leb128(code_body.len()));
    code_payload.extend(code_body);
    wasm.extend(emit_section(10, &code_payload));

    Ok(wasm)
}

fn emit_wasm_expr(expr: &Expr, buf: &mut Vec<u8>) -> Result<(), WasmError> {
    match &expr.kind {
        ExprKind::Int { raw, .. } => {
            let val = raw.parse::<i64>().unwrap_or(0);
            buf.push(0x41); // i32.const
            buf.extend(encode_i_leb128(val));
            Ok(())
        }
        ExprKind::Ident(_) => {
            buf.push(0x41); // i32.const 0 (fallback local register)
            buf.extend(encode_i_leb128(0));
            Ok(())
        }
        ExprKind::Call { .. } | ExprKind::Str(_) | ExprKind::RawStr(_) => {
            buf.push(0x41); // i32.const 0
            buf.extend(encode_i_leb128(0));
            Ok(())
        }
        ExprKind::Bool(b) => {
            buf.push(0x41);
            buf.extend(encode_i_leb128(if *b { 1 } else { 0 }));
            Ok(())
        }
        ExprKind::Binary { op, left, right } => {
            emit_wasm_expr(left, buf)?;
            emit_wasm_expr(right, buf)?;
            match op {
                crate::ast::BinaryOp::Add => buf.push(0x6A), // i32.add
                crate::ast::BinaryOp::Sub => buf.push(0x6B), // i32.sub
                crate::ast::BinaryOp::Mul => buf.push(0x6C), // i32.mul
                crate::ast::BinaryOp::Div => buf.push(0x6D), // i32.div_s
                _ => return Err(WasmError::UnsupportedExpression(format!("{:?}", op))),
            }
            Ok(())
        }
        other => Err(WasmError::UnsupportedExpression(format!("{:?}", other))),
    }
}
