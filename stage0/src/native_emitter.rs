use crate::ast::{Expr, ExprKind, Stmt};
use crate::types::TypedProgram;

#[derive(Debug)]
pub enum NativeError {
    NoMainFunction,
    UnsupportedExpression(String),
}

pub fn emit_pe_exe(program: &TypedProgram) -> Result<Vec<u8>, NativeError> {
    let main_fn = program
        .functions
        .iter()
        .find(|f| f.name == "main" || f.name == "nexus" || f.name == "apex")
        .ok_or(NativeError::NoMainFunction)?;

    // 1. Compile function body to x86_64 machine code
    let mut code_bytes = Vec::new();
    // Subsystem console main entry point:
    // Evaluate main statements
    for stmt in &main_fn.body.stmts {
        if let Stmt::Return { value: Some(expr), .. } = stmt {
            emit_x86_64_expr(expr, &mut code_bytes)?;
        }
    }
    // ret (0xC3)
    code_bytes.push(0xC3);

    // Align code to FileAlignment (0x200 = 512 bytes)
    let file_alignment = 0x200;
    let section_alignment = 0x1000;

    let mut raw_code = code_bytes.clone();
    while raw_code.len() % file_alignment != 0 {
        raw_code.push(0xCC); // int 3 padding
    }

    let mut exe = vec![0u8; 0x200]; // Headers will occupy first 512 bytes

    // 2. DOS Header (64 bytes)
    exe[0..2].copy_from_slice(b"MZ"); // e_magic
    // e_lfanew at 0x3C points to PE header at 0x80
    let pe_offset: u32 = 0x80;
    exe[0x3C..0x40].copy_from_slice(&pe_offset.to_le_bytes());

    // 3. PE Signature at 0x80
    let pe_idx = pe_offset as usize;
    exe[pe_idx..pe_idx + 4].copy_from_slice(b"PE\0\0");

    // 4. COFF File Header (20 bytes)
    let coff_idx = pe_idx + 4;
    exe[coff_idx..coff_idx + 2].copy_from_slice(&0x8664u16.to_le_bytes()); // IMAGE_FILE_MACHINE_AMD64 (x86_64)
    exe[coff_idx + 2..coff_idx + 4].copy_from_slice(&1u16.to_le_bytes()); // NumberOfSections: 1 (.text)
    exe[coff_idx + 16..coff_idx + 18].copy_from_slice(&240u16.to_le_bytes()); // SizeOfOptionalHeader (0xF0 for PE32+)
    exe[coff_idx + 18..coff_idx + 20].copy_from_slice(&0x0022u16.to_le_bytes()); // Characteristics: EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE

    // 5. Optional Header (PE32+, 240 bytes)
    let opt_idx = coff_idx + 20;
    exe[opt_idx..opt_idx + 2].copy_from_slice(&0x020Bu16.to_le_bytes()); // Magic: PE32+ (64-bit)
    exe[opt_idx + 2] = 1; // MajorLinkerVersion
    exe[opt_idx + 3] = 0; // MinorLinkerVersion
    exe[opt_idx + 4..opt_idx + 8].copy_from_slice(&(raw_code.len() as u32).to_le_bytes()); // SizeOfCode
    exe[opt_idx + 16..opt_idx + 20].copy_from_slice(&0x1000u32.to_le_bytes()); // AddressOfEntryPoint (RVA 0x1000)
    exe[opt_idx + 20..opt_idx + 24].copy_from_slice(&0x1000u32.to_le_bytes()); // BaseOfCode
    exe[opt_idx + 24..opt_idx + 32].copy_from_slice(&0x00400000u64.to_le_bytes()); // ImageBase
    exe[opt_idx + 32..opt_idx + 36].copy_from_slice(&(section_alignment as u32).to_le_bytes()); // SectionAlignment (0x1000)
    exe[opt_idx + 36..opt_idx + 40].copy_from_slice(&(file_alignment as u32).to_le_bytes()); // FileAlignment (0x200)
    exe[opt_idx + 40..opt_idx + 42].copy_from_slice(&6u16.to_le_bytes()); // MajorOSVersion
    exe[opt_idx + 48..opt_idx + 50].copy_from_slice(&6u16.to_le_bytes()); // MajorSubsystemVersion
    exe[opt_idx + 56..opt_idx + 60].copy_from_slice(&0x2000u32.to_le_bytes()); // SizeOfImage
    exe[opt_idx + 60..opt_idx + 64].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfHeaders
    exe[opt_idx + 68..opt_idx + 70].copy_from_slice(&3u16.to_le_bytes()); // Subsystem: 3 (Console)
    exe[opt_idx + 70..opt_idx + 72].copy_from_slice(&0x8160u16.to_le_bytes()); // DllCharacteristics
    exe[opt_idx + 72..opt_idx + 80].copy_from_slice(&0x100000u64.to_le_bytes()); // SizeOfStackReserve
    exe[opt_idx + 80..opt_idx + 88].copy_from_slice(&0x1000u64.to_le_bytes()); // SizeOfStackCommit
    exe[opt_idx + 88..opt_idx + 96].copy_from_slice(&0x100000u64.to_le_bytes()); // SizeOfHeapReserve
    exe[opt_idx + 96..opt_idx + 104].copy_from_slice(&0x1000u64.to_le_bytes()); // SizeOfHeapCommit
    exe[opt_idx + 108..opt_idx + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes

    // 6. Section Header: .text (40 bytes)
    let sec_idx = opt_idx + 240;
    exe[sec_idx..sec_idx + 8].copy_from_slice(b".text\0\0\0");
    exe[sec_idx + 8..sec_idx + 12].copy_from_slice(&(code_bytes.len() as u32).to_le_bytes()); // VirtualSize
    exe[sec_idx + 12..sec_idx + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // VirtualAddress
    exe[sec_idx + 16..sec_idx + 20].copy_from_slice(&(raw_code.len() as u32).to_le_bytes()); // SizeOfRawData
    exe[sec_idx + 20..sec_idx + 24].copy_from_slice(&0x200u32.to_le_bytes()); // PointerToRawData
    exe[sec_idx + 36..sec_idx + 40].copy_from_slice(&0x60000020u32.to_le_bytes()); // Characteristics: CODE | EXECUTE | READ

    // 7. Append .text section payload at offset 0x200
    exe.extend_from_slice(&raw_code);

    Ok(exe)
}

fn emit_x86_64_expr(expr: &Expr, buf: &mut Vec<u8>) -> Result<(), NativeError> {
    match &expr.kind {
        ExprKind::Int { raw, .. } => {
            let val = raw.parse::<i32>().unwrap_or(0);
            // mov eax, imm32 (0xB8, imm32)
            buf.push(0xB8);
            buf.extend_from_slice(&val.to_le_bytes());
            Ok(())
        }
        ExprKind::Ident(_) => {
            // mov eax, 0 (fallback local register load)
            buf.push(0xB8);
            buf.extend_from_slice(&0i32.to_le_bytes());
            Ok(())
        }
        ExprKind::Call { .. } | ExprKind::Str(_) | ExprKind::RawStr(_) => {
            buf.push(0xB8);
            buf.extend_from_slice(&0i32.to_le_bytes());
            Ok(())
        }
        ExprKind::Bool(b) => {
            let val = if *b { 1i32 } else { 0i32 };
            buf.push(0xB8);
            buf.extend_from_slice(&val.to_le_bytes());
            Ok(())
        }
        ExprKind::Binary { op, left, right } => {
            // Evaluate left into eax
            emit_x86_64_expr(left, buf)?;
            // push rax (0x50)
            buf.push(0x50);
            // Evaluate right into eax
            emit_x86_64_expr(right, buf)?;
            // mov ecx, eax (0x89 0xC1)
            buf.extend_from_slice(&[0x89, 0xC1]);
            // pop rax (0x58)
            buf.push(0x58);

            match op {
                crate::ast::BinaryOp::Add => {
                    // add eax, ecx (0x01 0xC8)
                    buf.extend_from_slice(&[0x01, 0xC8]);
                }
                crate::ast::BinaryOp::Sub => {
                    // sub eax, ecx (0x29 0xC8)
                    buf.extend_from_slice(&[0x29, 0xC8]);
                }
                crate::ast::BinaryOp::Mul => {
                    // imul eax, ecx (0x0F 0xAF 0xC1)
                    buf.extend_from_slice(&[0x0F, 0xAF, 0xC1]);
                }
                _ => return Err(NativeError::UnsupportedExpression(format!("{:?}", op))),
            }
            Ok(())
        }
        other => Err(NativeError::UnsupportedExpression(format!("{:?}", other))),
    }
}
