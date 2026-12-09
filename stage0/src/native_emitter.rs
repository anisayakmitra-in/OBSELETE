use crate::ast::{BinaryOp, Block, Expr, ExprKind, Stmt, UnaryOp};
use crate::types::{SemType, TypedFunction, TypedProgram};
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub enum NativeError {
    NoMainFunction,
    UnsupportedExpression(String),
    UnsupportedStatement(String),
    Codegen(String),
}

const IMAGE_BASE: u64 = 0x0000_0001_4000_0000;
const FILE_ALIGNMENT: usize = 0x200;
const SECTION_ALIGNMENT: usize = 0x1000;
const TEXT_RVA: u32 = 0x1000;

fn align_up_usize(val: usize, align: usize) -> usize {
    (val + align - 1) & !(align - 1)
}

fn align_up_u32(val: u32, align: u32) -> u32 {
    (val + align - 1) & !(align - 1)
}

fn parse_int_literal(raw: &str) -> i64 {
    let clean = raw.replace('_', "");
    if let Some(hex) = clean.strip_prefix("0x").or_else(|| clean.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).unwrap_or(0) as i64
    } else if let Some(bin) = clean.strip_prefix("0b").or_else(|| clean.strip_prefix("0B")) {
        u64::from_str_radix(bin, 2).unwrap_or(0) as i64
    } else if let Some(oct) = clean.strip_prefix("0o").or_else(|| clean.strip_prefix("0O")) {
        u64::from_str_radix(oct, 8).unwrap_or(0) as i64
    } else {
        clean
            .parse::<i64>()
            .or_else(|_| clean.parse::<u64>().map(|u| u as i64))
            .unwrap_or(0)
    }
}

fn parse_neg_int_literal(raw: &str) -> i64 {
    let clean = raw.replace('_', "");
    if clean.starts_with("0x")
        || clean.starts_with("0X")
        || clean.starts_with("0b")
        || clean.starts_with("0B")
        || clean.starts_with("0o")
        || clean.starts_with("0O")
    {
        parse_int_literal(raw).wrapping_neg()
    } else {
        format!("-{}", clean)
            .parse::<i64>()
            .unwrap_or_else(|_| (clean.parse::<u64>().unwrap_or(0) as i64).wrapping_neg())
    }
}

fn is_str_ast_ty(ty: &crate::ast::Type) -> bool {
    matches!(
        ty,
        crate::ast::Type::Named(n)
            if matches!(n.as_str(), "strand" | "String" | "string" | "hunk" | "still")
    )
}

fn is_str_expr(expr: &Expr, str_vars: &HashSet<String>, str_fns: &HashSet<String>) -> bool {
    match &expr.kind {
        ExprKind::Str(_) | ExprKind::RawStr(_) => true,
        ExprKind::Ident(n) => str_vars.contains(n),
        ExprKind::Call { callee, .. } => {
            if let ExprKind::Ident(n) = &callee.kind {
                str_fns.contains(n.as_str())
                    || matches!(
                        n.as_str(),
                        "achlys" | "acheron" | "erebus" | "cocytus" | "elegy" | "noir" | "wept"
                    )
            } else {
                false
            }
        }
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            then_branch.stmts.last().is_some_and(|s| {
                matches!(s, Stmt::Expr { expr: e, .. } if is_str_expr(e, str_vars, str_fns))
            }) || else_branch.as_ref().is_some_and(|eb| {
                eb.stmts.last().is_some_and(|s| {
                    matches!(s, Stmt::Expr { expr: e, .. } if is_str_expr(e, str_vars, str_fns))
                })
            })
        }
        ExprKind::Block(b) => b.stmts.last().is_some_and(|s| {
            matches!(s, Stmt::Expr { expr: e, .. } if is_str_expr(e, str_vars, str_fns))
        }),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy)]
enum IatSlot {
    ExitProcess = 0x48,
    GetStdHandle = 0x50,
    WriteFile = 0x58,
}

#[derive(Debug, Clone)]
enum TextPatch {
    CallFn {
        disp_off: usize,
        target: String,
    },
    JmpTarget {
        disp_off: usize,
        target_off: usize,
    },
    RdataLea {
        disp_off: usize,
        rdata_off: u32,
    },
    IatCall {
        disp_off: usize,
        slot: IatSlot,
    },
}

struct AsmBuilder {
    code: Vec<u8>,
    rdata: Vec<u8>,
    interned: HashMap<String, u32>,
    fn_offsets: HashMap<String, usize>,
    patches: Vec<TextPatch>,
}

impl AsmBuilder {
    fn new() -> Self {
        let mut b = Self {
            code: Vec::new(),
            rdata: Vec::new(),
            interned: HashMap::new(),
            fn_offsets: HashMap::new(),
            patches: Vec::new(),
        };
        b.intern_string("\n");
        b.intern_string("achlys#0");
        b
    }

    fn intern_string(&mut self, s: &str) -> u32 {
        if let Some(&off) = self.interned.get(s) {
            return off;
        }
        let off = self.rdata.len() as u32;
        let bytes = s.as_bytes();
        self.rdata
            .extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        self.rdata.extend_from_slice(bytes);
        self.rdata.push(0);
        while !self.rdata.len().is_multiple_of(8) {
            self.rdata.push(0);
        }
        self.interned.insert(s.to_string(), off);
        off
    }

    fn emit_mov_rbp_disp32_rax(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x48, 0x89, 0x85]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_rax_rbp_disp32(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x48, 0x8B, 0x85]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_rbp_disp32_rcx(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x48, 0x89, 0x8D]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_rbp_disp32_rdx(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x48, 0x89, 0x95]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_rbp_disp32_r8(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x4C, 0x89, 0x85]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_rbp_disp32_r9(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x4C, 0x89, 0x8D]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_rcx_rbp_disp32(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x48, 0x8B, 0x8D]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_rdx_rbp_disp32(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x48, 0x8B, 0x95]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_r8_rbp_disp32(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x4C, 0x8B, 0x85]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_mov_r9_rbp_disp32(&mut self, disp: i32) {
        self.code.extend_from_slice(&[0x4C, 0x8B, 0x8D]);
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn emit_call_iat(&mut self, slot: IatSlot) {
        self.code.extend_from_slice(&[0xFF, 0x15]);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.patches.push(TextPatch::IatCall { disp_off, slot });
    }

    fn emit_call_fn(&mut self, name: &str) {
        self.code.push(0xE8);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.patches.push(TextPatch::CallFn {
            disp_off,
            target: name.to_string(),
        });
    }

    fn emit_lea_rax_rdata(&mut self, rdata_off: u32) {
        self.code.extend_from_slice(&[0x48, 0x8D, 0x05]);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.patches.push(TextPatch::RdataLea {
            disp_off,
            rdata_off,
        });
    }

    fn emit_lea_rcx_rdata(&mut self, rdata_off: u32) {
        self.code.extend_from_slice(&[0x48, 0x8D, 0x0D]);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.patches.push(TextPatch::RdataLea {
            disp_off,
            rdata_off,
        });
    }

    fn emit_jmp_placeholder(&mut self) -> usize {
        self.code.push(0xE9);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        disp_off
    }

    fn emit_jz_placeholder(&mut self) -> usize {
        self.code.extend_from_slice(&[0x0F, 0x84]);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        disp_off
    }

    fn emit_jnz_placeholder(&mut self) -> usize {
        self.code.extend_from_slice(&[0x0F, 0x85]);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        disp_off
    }

    fn patch_rel32_here(&mut self, disp_off: usize) {
        let target_off = self.code.len();
        let rel = (target_off as isize - (disp_off as isize + 4)) as i32;
        self.code[disp_off..disp_off + 4].copy_from_slice(&rel.to_le_bytes());
    }

    fn emit_stubs(&mut self, entry_fn: &str) {
        // _start at TEXT_RVA + 0
        self.code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x28]); // sub rsp, 0x28
        self.emit_call_fn(entry_fn);
        self.code.extend_from_slice(&[0x89, 0xC1]); // mov ecx, eax
        self.emit_call_iat(IatSlot::ExitProcess);
        self.code.push(0xCC); // int3

        // __obs_print(rcx = buf_ptr, rdx = len)
        let print_off = self.code.len();
        self.fn_offsets
            .insert("__obs_print".to_string(), print_off);
        self.code.push(0x55); // push rbp
        self.code.extend_from_slice(&[0x48, 0x89, 0xE5]); // mov rbp, rsp
        self.code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x40]); // sub rsp, 0x40
        self.code.extend_from_slice(&[0x48, 0x89, 0x4D, 0xF8]); // mov [rbp - 8], rcx
        self.code.extend_from_slice(&[0x48, 0x89, 0x55, 0xF0]); // mov [rbp - 16], rdx
        self.code.extend_from_slice(&[0xB9, 0xF5, 0xFF, 0xFF, 0xFF]); // mov ecx, -11
        self.emit_call_iat(IatSlot::GetStdHandle);
        self.code.extend_from_slice(&[0x48, 0x89, 0xC1]); // mov rcx, rax
        self.code.extend_from_slice(&[0x48, 0x8B, 0x55, 0xF8]); // mov rdx, [rbp - 8]
        self.code.extend_from_slice(&[0x4C, 0x8B, 0x45, 0xF0]); // mov r8, [rbp - 16]
        self.code.extend_from_slice(&[0x4C, 0x8D, 0x4D, 0xE8]); // lea r9, [rbp - 24]
        self.code
            .extend_from_slice(&[0x48, 0xC7, 0x44, 0x24, 0x20, 0x00, 0x00, 0x00, 0x00]); // mov qword [rsp+32], 0
        self.emit_call_iat(IatSlot::WriteFile);
        self.code.extend_from_slice(&[0x48, 0x89, 0xEC, 0x5D, 0xC3]);

        // __obs_println(rcx = str_obj_ptr)
        let println_off = self.code.len();
        self.fn_offsets
            .insert("__obs_println".to_string(), println_off);
        self.code.push(0x55);
        self.code.extend_from_slice(&[0x48, 0x89, 0xE5]);
        self.code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x30]); // 48B
        self.code.extend_from_slice(&[0x48, 0x89, 0x4D, 0xF8]); // mov [rbp - 8], rcx
        self.code.extend_from_slice(&[0x48, 0x8B, 0x11]); // mov rdx, [rcx]
        self.code.extend_from_slice(&[0x48, 0x83, 0xC1, 0x08]); // add rcx, 8
        self.emit_call_fn("__obs_print");
        let nl_off = self.intern_string("\n");
        self.emit_lea_rcx_rdata(nl_off);
        self.code.extend_from_slice(&[0x48, 0x8B, 0x11]); // mov rdx, [rcx]
        self.code.extend_from_slice(&[0x48, 0x83, 0xC1, 0x08]); // add rcx, 8
        self.emit_call_fn("__obs_print");
        self.code.extend_from_slice(&[0x48, 0x89, 0xEC, 0x5D, 0xC3]);

        // __obs_print_str(rcx = str_obj_ptr)
        let print_str_off = self.code.len();
        self.fn_offsets
            .insert("__obs_print_str".to_string(), print_str_off);
        self.code.extend_from_slice(&[0x48, 0x8B, 0x11]); // mov rdx, [rcx]
        self.code.extend_from_slice(&[0x48, 0x83, 0xC1, 0x08]); // add rcx, 8
        self.code.push(0xE9);
        let disp_off = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.patches.push(TextPatch::JmpTarget {
            disp_off,
            target_off: print_off,
        });

        // __obs_trap()
        let trap_off = self.code.len();
        self.fn_offsets
            .insert("__obs_trap".to_string(), trap_off);
        self.code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x28]);
        self.code.extend_from_slice(&[0xB9, 0x01, 0x00, 0x00, 0x00]); // mov ecx, 1
        self.emit_call_iat(IatSlot::ExitProcess);
        self.code.push(0xCC);
    }
}

struct LoopPatchCtx {
    break_jmps: Vec<usize>,
    continue_jmps: Vec<usize>,
    continue_target: Option<usize>,
}

struct NativeFnCtx {
    locals: HashMap<String, i32>, // name -> rbp displacement (negative)
    str_vars: HashSet<String>,
    str_fns: HashSet<String>,
    next_slot_bytes: usize,
    max_extra_outgoing: usize,
    return_jmps: Vec<usize>,
    loops: Vec<LoopPatchCtx>,
}

impl NativeFnCtx {
    fn new(str_fns: HashSet<String>) -> Self {
        Self {
            locals: HashMap::new(),
            str_vars: HashSet::new(),
            str_fns,
            next_slot_bytes: 0,
            max_extra_outgoing: 0,
            return_jmps: Vec::new(),
            loops: Vec::new(),
        }
    }

    fn alloc_slot(&mut self) -> i32 {
        self.next_slot_bytes += 8;
        -(self.next_slot_bytes as i32)
    }

    fn alloc_var(&mut self, name: String) -> i32 {
        let disp = self.alloc_slot();
        self.locals.insert(name, disp);
        disp
    }
}

fn compile_native_function(
    func: &TypedFunction,
    str_fns: &HashSet<String>,
    asm: &mut AsmBuilder,
) -> Result<(), NativeError> {
    let fn_off = asm.code.len();
    asm.fn_offsets.insert(func.name.clone(), fn_off);

    // Prologue: push rbp; mov rbp, rsp; sub rsp, imm32
    asm.code.push(0x55);
    asm.code.extend_from_slice(&[0x48, 0x89, 0xE5]);
    asm.code.extend_from_slice(&[0x48, 0x81, 0xEC]);
    let frame_size_off = asm.code.len();
    asm.code.extend_from_slice(&0u32.to_le_bytes());

    let mut ctx = NativeFnCtx::new(str_fns.clone());

    // Spill incoming Win64 params
    for (idx, param) in func.params.iter().enumerate() {
        let disp = ctx.alloc_var(param.name.clone());
        if is_str_ast_ty(&param.ty) {
            ctx.str_vars.insert(param.name.clone());
        }
        match idx {
            0 => asm.emit_mov_rbp_disp32_rcx(disp),
            1 => asm.emit_mov_rbp_disp32_rdx(disp),
            2 => asm.emit_mov_rbp_disp32_r8(disp),
            3 => asm.emit_mov_rbp_disp32_r9(disp),
            k => {
                let caller_disp = (48 + (k - 4) * 8) as i32;
                asm.code.extend_from_slice(&[0x48, 0x8B, 0x85]); // mov rax, [rbp + disp32]
                asm.code.extend_from_slice(&caller_disp.to_le_bytes());
                asm.emit_mov_rbp_disp32_rax(disp);
            }
        }
    }

    // Default return value 0 in rax in case void/implicit exit
    asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]); // xor rax, rax

    compile_native_block(&func.body, false, &mut ctx, asm)?;

    // Patch all return jumps to epilogue
    let epilogue_off = asm.code.len();
    for jmp_off in ctx.return_jmps {
        let rel = (epilogue_off as isize - (jmp_off as isize + 4)) as i32;
        asm.code[jmp_off..jmp_off + 4].copy_from_slice(&rel.to_le_bytes());
    }

    // Epilogue
    asm.code.extend_from_slice(&[0x48, 0x89, 0xEC, 0x5D, 0xC3]);

    // Patch frame size: locals/temps + 32B shadow + extra outgoing args, aligned to 16
    let outgoing = 32 + ctx.max_extra_outgoing * 8;
    let total_frame = align_up_usize(ctx.next_slot_bytes + outgoing, 16).max(32) as u32;
    asm.code[frame_size_off..frame_size_off + 4].copy_from_slice(&total_frame.to_le_bytes());

    Ok(())
}

fn compile_native_block(
    block: &Block,
    value_needed: bool,
    ctx: &mut NativeFnCtx,
    asm: &mut AsmBuilder,
) -> Result<(), NativeError> {
    if block.stmts.is_empty() {
        return Ok(());
    }
    let saved_locals = ctx.locals.clone();
    let saved_str_vars = ctx.str_vars.clone();
    let last_idx = block.stmts.len() - 1;
    for (idx, stmt) in block.stmts.iter().enumerate() {
        if value_needed && idx == last_idx
            && let Stmt::Expr { expr, .. } = stmt
        {
            compile_native_expr(expr, ctx, asm)?;
            ctx.locals = saved_locals;
            ctx.str_vars = saved_str_vars;
            return Ok(());
        }
        compile_native_stmt(stmt, ctx, asm)?;
    }
    ctx.locals = saved_locals;
    ctx.str_vars = saved_str_vars;
    Ok(())
}

fn compile_native_stmt(
    stmt: &Stmt,
    ctx: &mut NativeFnCtx,
    asm: &mut AsmBuilder,
) -> Result<(), NativeError> {
    match stmt {
        Stmt::Let { name, ty, value, .. } => {
            let is_str = ty.as_ref().is_some_and(is_str_ast_ty)
                || value
                    .as_ref()
                    .is_some_and(|v| is_str_expr(v, &ctx.str_vars, &ctx.str_fns));
            if let Some(expr) = value {
                compile_native_expr(expr, ctx, asm)?;
            } else {
                asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]);
            }
            let disp = ctx.alloc_var(name.clone());
            if is_str {
                ctx.str_vars.insert(name.clone());
            } else {
                ctx.str_vars.remove(name);
            }
            asm.emit_mov_rbp_disp32_rax(disp);
            Ok(())
        }
        Stmt::Return { value, .. } => {
            if let Some(expr) = value {
                compile_native_expr(expr, ctx, asm)?;
            } else {
                asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]);
            }
            let jmp_off = asm.emit_jmp_placeholder();
            ctx.return_jmps.push(jmp_off);
            Ok(())
        }
        Stmt::Expr { expr, .. } => {
            compile_native_expr(expr, ctx, asm)?;
            Ok(())
        }
        Stmt::While { cond, body, .. } => {
            let loop_head = asm.code.len();
            ctx.loops.push(LoopPatchCtx {
                break_jmps: Vec::new(),
                continue_jmps: Vec::new(),
                continue_target: Some(loop_head),
            });

            compile_native_expr(cond, ctx, asm)?;
            asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax, rax
            let exit_jz = asm.emit_jz_placeholder();
            if let Some(top) = ctx.loops.last_mut() {
                top.break_jmps.push(exit_jz);
            }

            compile_native_block(body, false, ctx, asm)?;

            let back_jmp = asm.emit_jmp_placeholder();
            let rel = (loop_head as isize - (back_jmp as isize + 4)) as i32;
            asm.code[back_jmp..back_jmp + 4].copy_from_slice(&rel.to_le_bytes());

            let lctx = ctx.loops.pop().unwrap();
            for bj in lctx.break_jmps {
                asm.patch_rel32_here(bj);
            }
            Ok(())
        }
        Stmt::For {
            var, iter, body, ..
        } => {
            let (start_expr, end_expr) = match &iter.kind {
                ExprKind::Range { start, end } => (start.as_ref(), end.as_ref()),
                _ => {
                    return Err(NativeError::UnsupportedStatement(
                        "for/scan in PE32+ requires a..b range".into(),
                    ));
                }
            };
            let saved_locals = ctx.locals.clone();
            let saved_str_vars = ctx.str_vars.clone();
            let var_disp = ctx.alloc_var(var.clone());
            ctx.str_vars.remove(var);
            let end_disp = ctx.alloc_slot();
            compile_native_expr(start_expr, ctx, asm)?;
            asm.emit_mov_rbp_disp32_rax(var_disp);
            compile_native_expr(end_expr, ctx, asm)?;
            asm.emit_mov_rbp_disp32_rax(end_disp);

            let loop_head = asm.code.len();
            ctx.loops.push(LoopPatchCtx {
                break_jmps: Vec::new(),
                continue_jmps: Vec::new(),
                continue_target: None,
            });

            asm.emit_mov_rax_rbp_disp32(var_disp);
            asm.emit_mov_rcx_rbp_disp32(end_disp);
            asm.code.extend_from_slice(&[0x48, 0x39, 0xC8]); // cmp rax, rcx
            // jge exit (0F 8D rel32)
            asm.code.extend_from_slice(&[0x0F, 0x8D]);
            let exit_jge = asm.code.len();
            asm.code.extend_from_slice(&0i32.to_le_bytes());
            if let Some(top) = ctx.loops.last_mut() {
                top.break_jmps.push(exit_jge);
            }

            compile_native_block(body, false, ctx, asm)?;

            let step_off = asm.code.len();
            if let Some(top) = ctx.loops.last() {
                for &cj in &top.continue_jmps {
                    let rel = (step_off as isize - (cj as isize + 4)) as i32;
                    asm.code[cj..cj + 4].copy_from_slice(&rel.to_le_bytes());
                }
            }
            asm.emit_mov_rax_rbp_disp32(var_disp);
            asm.code.extend_from_slice(&[0x48, 0x83, 0xC0, 0x01]); // add rax, 1
            asm.emit_mov_rbp_disp32_rax(var_disp);

            let back_jmp = asm.emit_jmp_placeholder();
            let rel = (loop_head as isize - (back_jmp as isize + 4)) as i32;
            asm.code[back_jmp..back_jmp + 4].copy_from_slice(&rel.to_le_bytes());

            let lctx = ctx.loops.pop().unwrap();
            for bj in lctx.break_jmps {
                asm.patch_rel32_here(bj);
            }
            ctx.locals = saved_locals;
            ctx.str_vars = saved_str_vars;
            Ok(())
        }
        Stmt::Break { .. } => {
            let jmp_off = asm.emit_jmp_placeholder();
            let top = ctx
                .loops
                .last_mut()
                .ok_or_else(|| NativeError::UnsupportedStatement("break outside loop".into()))?;
            top.break_jmps.push(jmp_off);
            Ok(())
        }
        Stmt::Continue { .. } => {
            let jmp_off = asm.emit_jmp_placeholder();
            let top = ctx
                .loops
                .last_mut()
                .ok_or_else(|| NativeError::UnsupportedStatement("continue outside loop".into()))?;
            if let Some(target) = top.continue_target {
                let rel = (target as isize - (jmp_off as isize + 4)) as i32;
                asm.code[jmp_off..jmp_off + 4].copy_from_slice(&rel.to_le_bytes());
            } else {
                top.continue_jmps.push(jmp_off);
            }
            Ok(())
        }
        Stmt::WithCap { binding, body, .. } => {
            let saved_locals = ctx.locals.clone();
            let saved_str_vars = ctx.str_vars.clone();
            let disp = ctx.alloc_var(binding.clone());
            ctx.str_vars.remove(binding);
            asm.code.extend_from_slice(&[0x48, 0xC7, 0xC0, 0x01, 0x00, 0x00, 0x00]); // mov rax, 1
            asm.emit_mov_rbp_disp32_rax(disp);
            compile_native_block(body, false, ctx, asm)?;
            ctx.locals = saved_locals;
            ctx.str_vars = saved_str_vars;
            Ok(())
        }
        Stmt::Region { body, .. } => compile_native_block(body, false, ctx, asm),
    }
}

fn compile_native_expr(
    expr: &Expr,
    ctx: &mut NativeFnCtx,
    asm: &mut AsmBuilder,
) -> Result<(), NativeError> {
    match &expr.kind {
        ExprKind::Int { raw, .. } => {
            let val = parse_int_literal(raw);
            asm.code.extend_from_slice(&[0x48, 0xB8]); // movabs rax, imm64
            asm.code.extend_from_slice(&val.to_le_bytes());
            Ok(())
        }
        ExprKind::Bool(b) => {
            let val: i64 = if *b { 1 } else { 0 };
            asm.code.extend_from_slice(&[0x48, 0xB8]);
            asm.code.extend_from_slice(&val.to_le_bytes());
            Ok(())
        }
        ExprKind::Str(s) | ExprKind::RawStr(s) => {
            let off = asm.intern_string(s);
            asm.emit_lea_rax_rdata(off);
            Ok(())
        }
        ExprKind::Ident(name) => {
            let disp = ctx.locals.get(name).copied().ok_or_else(|| {
                NativeError::UnsupportedExpression(format!(
                    "unbound identifier '{}' in PE32+ codegen",
                    name
                ))
            })?;
            asm.emit_mov_rax_rbp_disp32(disp);
            Ok(())
        }
        ExprKind::Unary { op, expr: inner } => {
            if *op == UnaryOp::Neg
                && let ExprKind::Int { raw, .. } = &inner.kind
            {
                let val = parse_neg_int_literal(raw);
                asm.code.extend_from_slice(&[0x48, 0xB8]); // movabs rax, imm64
                asm.code.extend_from_slice(&val.to_le_bytes());
                return Ok(());
            }
            compile_native_expr(inner, ctx, asm)?;
            match op {
                UnaryOp::Neg => {
                    asm.code.extend_from_slice(&[0x48, 0xF7, 0xD8]); // neg rax
                }
                UnaryOp::Not => {
                    asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax, rax
                    asm.code.extend_from_slice(&[0x0F, 0x94, 0xC0]); // sete al
                    asm.code.extend_from_slice(&[0x48, 0x0F, 0xB6, 0xC0]); // movzx rax, al
                }
            }
            Ok(())
        }
        ExprKind::Binary { op, left, right } => match op {
            BinaryOp::Assign
            | BinaryOp::AddAssign
            | BinaryOp::SubAssign
            | BinaryOp::MulAssign
            | BinaryOp::DivAssign
            | BinaryOp::RemAssign => {
                let name = match &left.kind {
                    ExprKind::Ident(n) => n,
                    _ => {
                        return Err(NativeError::UnsupportedExpression(
                            "unsupported assignment target in PE32+".into(),
                        ));
                    }
                };
                let disp = ctx.locals.get(name).copied().ok_or_else(|| {
                    NativeError::UnsupportedExpression(format!(
                        "assignment to unbound variable '{}'",
                        name
                    ))
                })?;
                if *op == BinaryOp::Assign {
                    compile_native_expr(right, ctx, asm)?;
                    if is_str_expr(right, &ctx.str_vars, &ctx.str_fns) {
                        ctx.str_vars.insert(name.clone());
                    }
                    asm.emit_mov_rbp_disp32_rax(disp);
                    return Ok(());
                }
                if ctx.str_vars.contains(name)
                    || is_str_expr(right, &ctx.str_vars, &ctx.str_fns)
                {
                    return Err(NativeError::UnsupportedExpression(
                        "string concatenation/arithmetic is not supported in PE32+ codegen".into(),
                    ));
                }
                compile_native_expr(right, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x89, 0xC1]); // mov rcx, rax
                asm.emit_mov_rax_rbp_disp32(disp);
                let inner_op = match op {
                    BinaryOp::AddAssign => BinaryOp::Add,
                    BinaryOp::SubAssign => BinaryOp::Sub,
                    BinaryOp::MulAssign => BinaryOp::Mul,
                    BinaryOp::DivAssign => BinaryOp::Div,
                    BinaryOp::RemAssign => BinaryOp::Rem,
                    _ => unreachable!(),
                };
                emit_x64_binop(&inner_op, asm)?;
                asm.emit_mov_rbp_disp32_rax(disp);
                Ok(())
            }
            BinaryOp::And => {
                compile_native_expr(left, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax, rax
                let jz_false = asm.emit_jz_placeholder();
                compile_native_expr(right, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]);
                asm.code.extend_from_slice(&[0x0F, 0x95, 0xC0]); // setne al
                asm.code.extend_from_slice(&[0x48, 0x0F, 0xB6, 0xC0]);
                let jmp_end = asm.emit_jmp_placeholder();
                asm.patch_rel32_here(jz_false);
                asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]); // xor rax, rax
                asm.patch_rel32_here(jmp_end);
                Ok(())
            }
            BinaryOp::Or => {
                compile_native_expr(left, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]);
                let jnz_true = asm.emit_jnz_placeholder();
                compile_native_expr(right, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]);
                asm.code.extend_from_slice(&[0x0F, 0x95, 0xC0]); // setne al
                asm.code.extend_from_slice(&[0x48, 0x0F, 0xB6, 0xC0]);
                let jmp_end = asm.emit_jmp_placeholder();
                asm.patch_rel32_here(jnz_true);
                asm.code.extend_from_slice(&[0x48, 0xC7, 0xC0, 0x01, 0x00, 0x00, 0x00]); // mov rax, 1
                asm.patch_rel32_here(jmp_end);
                Ok(())
            }
            _ => {
                if is_str_expr(left, &ctx.str_vars, &ctx.str_fns)
                    || is_str_expr(right, &ctx.str_vars, &ctx.str_fns)
                {
                    return Err(NativeError::UnsupportedExpression(format!(
                        "string binary op {:?} is not supported in PE32+ codegen",
                        op
                    )));
                }
                let lhs_slot = ctx.alloc_slot();
                compile_native_expr(left, ctx, asm)?;
                asm.emit_mov_rbp_disp32_rax(lhs_slot);
                compile_native_expr(right, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x89, 0xC1]); // mov rcx, rax (RHS)
                asm.emit_mov_rax_rbp_disp32(lhs_slot); // rax = LHS
                emit_x64_binop(op, asm)
            }
        },
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            compile_native_expr(cond, ctx, asm)?;
            asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]);
            let jz_else = asm.emit_jz_placeholder();
            compile_native_block(then_branch, true, ctx, asm)?;
            if let Some(eb) = else_branch {
                let jmp_end = asm.emit_jmp_placeholder();
                asm.patch_rel32_here(jz_else);
                compile_native_block(eb, true, ctx, asm)?;
                asm.patch_rel32_here(jmp_end);
            } else {
                asm.patch_rel32_here(jz_else);
            }
            Ok(())
        }
        ExprKind::Block(b) => compile_native_block(b, true, ctx, asm),
        ExprKind::Call { callee, args } => compile_native_call(callee, args, ctx, asm),
        other => Err(NativeError::UnsupportedExpression(format!("{:?}", other))),
    }
}

fn emit_x64_binop(op: &BinaryOp, asm: &mut AsmBuilder) -> Result<(), NativeError> {
    match op {
        BinaryOp::Add => asm.code.extend_from_slice(&[0x48, 0x01, 0xC8]), // add rax, rcx
        BinaryOp::Sub => asm.code.extend_from_slice(&[0x48, 0x29, 0xC8]), // sub rax, rcx
        BinaryOp::Mul => asm.code.extend_from_slice(&[0x48, 0x0F, 0xAF, 0xC1]), // imul rax, rcx
        BinaryOp::Div => {
            // if rcx == 0 trap
            asm.code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx, rcx
            asm.code.extend_from_slice(&[0x75, 0x05]); // jnz +5
            asm.emit_call_fn("__obs_trap");
            asm.code.extend_from_slice(&[0x48, 0x99]); // cqo
            asm.code.extend_from_slice(&[0x48, 0xF7, 0xF9]); // idiv rcx
        }
        BinaryOp::Rem => {
            asm.code.extend_from_slice(&[0x48, 0x85, 0xC9]);
            asm.code.extend_from_slice(&[0x75, 0x05]);
            asm.emit_call_fn("__obs_trap");
            asm.code.extend_from_slice(&[0x48, 0x99]); // cqo
            asm.code.extend_from_slice(&[0x48, 0xF7, 0xF9]); // idiv rcx
            asm.code.extend_from_slice(&[0x48, 0x89, 0xD0]); // mov rax, rdx
        }
        BinaryOp::BitAnd => asm.code.extend_from_slice(&[0x48, 0x21, 0xC8]), // and rax, rcx
        BinaryOp::BitOr => asm.code.extend_from_slice(&[0x48, 0x09, 0xC8]),  // or rax, rcx
        BinaryOp::BitXor => asm.code.extend_from_slice(&[0x48, 0x31, 0xC8]), // xor rax, rcx
        BinaryOp::Shl => asm.code.extend_from_slice(&[0x48, 0xD3, 0xE0]),    // shl rax, cl
        BinaryOp::Eq => {
            asm.code.extend_from_slice(&[0x48, 0x39, 0xC8]);
            asm.code.extend_from_slice(&[0x0F, 0x94, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
        }
        BinaryOp::NotEq => {
            asm.code.extend_from_slice(&[0x48, 0x39, 0xC8]);
            asm.code.extend_from_slice(&[0x0F, 0x95, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
        }
        BinaryOp::Lt => {
            asm.code.extend_from_slice(&[0x48, 0x39, 0xC8]);
            asm.code.extend_from_slice(&[0x0F, 0x9C, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
        }
        BinaryOp::LtEq => {
            asm.code.extend_from_slice(&[0x48, 0x39, 0xC8]);
            asm.code.extend_from_slice(&[0x0F, 0x9E, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
        }
        BinaryOp::Gt => {
            asm.code.extend_from_slice(&[0x48, 0x39, 0xC8]);
            asm.code.extend_from_slice(&[0x0F, 0x9F, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
        }
        BinaryOp::GtEq => {
            asm.code.extend_from_slice(&[0x48, 0x39, 0xC8]);
            asm.code.extend_from_slice(&[0x0F, 0x9D, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
        }
        _ => {
            return Err(NativeError::UnsupportedExpression(format!(
                "unsupported binary op {:?} in PE32+",
                op
            )));
        }
    }
    Ok(())
}

fn compile_native_call(
    callee: &Expr,
    args: &[Expr],
    ctx: &mut NativeFnCtx,
    asm: &mut AsmBuilder,
) -> Result<(), NativeError> {
    let name = match &callee.kind {
        ExprKind::Ident(n) => n.as_str(),
        _ => {
            return Err(NativeError::UnsupportedExpression(format!(
                "unsupported callee {:?} in PE32+",
                callee
            )));
        }
    };

    match name {
        "io_println" => {
            if let Some(arg) = args.first() {
                compile_native_expr(arg, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x89, 0xC1]); // mov rcx, rax
                asm.emit_call_fn("__obs_println");
            }
            asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]);
            Ok(())
        }
        "io_print" => {
            if let Some(arg) = args.first() {
                compile_native_expr(arg, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x89, 0xC1]); // mov rcx, rax
                asm.emit_call_fn("__obs_print_str");
            }
            asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]);
            Ok(())
        }
        "guard" | "lament" => {
            if let Some(cond) = args.first() {
                compile_native_expr(cond, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x85, 0xC0]);
                asm.code.extend_from_slice(&[0x75, 0x05]); // jnz +5
                asm.emit_call_fn("__obs_trap");
            }
            asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]);
            Ok(())
        }
        "scrub" | "lethes" | "reclaim" | "ash" | "mem.reclaim" | "tears" | "leaks"
        | "mem.leaks" | "lost" | "sin" => {
            for a in args {
                compile_native_expr(a, ctx, asm)?;
            }
            asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]);
            Ok(())
        }
        "nyx" => {
            asm.code.extend_from_slice(&[0xB8, 0x39, 0x05, 0x00, 0x00]); // mov eax, 1337
            Ok(())
        }
        "cycles" | "pain" | "cpu.cycles" => {
            asm.code.extend_from_slice(&[0xB8, 0x01, 0x00, 0x00, 0x00]); // mov eax, 1
            Ok(())
        }
        "achlys" | "acheron" | "erebus" | "cocytus" | "elegy" | "noir" | "wept" => {
            for a in args {
                compile_native_expr(a, ctx, asm)?;
            }
            let off = asm.intern_string("achlys#0");
            asm.emit_lea_rax_rdata(off);
            Ok(())
        }
        "str_len" => {
            if let Some(arg) = args.first() {
                compile_native_expr(arg, ctx, asm)?;
                asm.code.extend_from_slice(&[0x48, 0x8B, 0x00]); // mov rax, [rax]
            } else {
                asm.code.extend_from_slice(&[0x48, 0x31, 0xC0]);
            }
            Ok(())
        }
        _ => {
            if args.len() > 4 {
                ctx.max_extra_outgoing = ctx.max_extra_outgoing.max(args.len() - 4);
            }
            let mut arg_slots = Vec::with_capacity(args.len());
            for a in args {
                let slot = ctx.alloc_slot();
                compile_native_expr(a, ctx, asm)?;
                asm.emit_mov_rbp_disp32_rax(slot);
                arg_slots.push(slot);
            }
            for (idx, &slot) in arg_slots.iter().enumerate() {
                match idx {
                    0 => asm.emit_mov_rcx_rbp_disp32(slot),
                    1 => asm.emit_mov_rdx_rbp_disp32(slot),
                    2 => asm.emit_mov_r8_rbp_disp32(slot),
                    3 => asm.emit_mov_r9_rbp_disp32(slot),
                    k => {
                        asm.emit_mov_rax_rbp_disp32(slot);
                        let stack_off = (32 + (k - 4) * 8) as i32;
                        asm.code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24]); // mov [rsp + disp32], rax
                        asm.code.extend_from_slice(&stack_off.to_le_bytes());
                    }
                }
            }
            asm.emit_call_fn(name);
            Ok(())
        }
    }
}

fn build_idata(idata_rva: u32) -> Vec<u8> {
    // Exact 0xA2-byte .idata section importing kernel32.dll: ExitProcess, GetStdHandle, WriteFile
    let mut idata = vec![0u8; 0xA2];

    let ilt_rva = idata_rva + 0x28;
    let iat_rva = idata_rva + 0x48;
    let dll_name_rva = idata_rva + 0x68;
    let hint_exit_rva = (idata_rva + 0x78) as u64;
    let hint_std_rva = (idata_rva + 0x86) as u64;
    let hint_write_rva = (idata_rva + 0x96) as u64;

    // 0x00..0x14: IMAGE_IMPORT_DESCRIPTOR
    idata[0x00..0x04].copy_from_slice(&ilt_rva.to_le_bytes());
    idata[0x0C..0x10].copy_from_slice(&dll_name_rva.to_le_bytes());
    idata[0x10..0x14].copy_from_slice(&iat_rva.to_le_bytes());

    // 0x28..0x48: ILT
    idata[0x28..0x30].copy_from_slice(&hint_exit_rva.to_le_bytes());
    idata[0x30..0x38].copy_from_slice(&hint_std_rva.to_le_bytes());
    idata[0x38..0x40].copy_from_slice(&hint_write_rva.to_le_bytes());

    // 0x48..0x68: IAT
    idata[0x48..0x50].copy_from_slice(&hint_exit_rva.to_le_bytes());
    idata[0x50..0x58].copy_from_slice(&hint_std_rva.to_le_bytes());
    idata[0x58..0x60].copy_from_slice(&hint_write_rva.to_le_bytes());

    // 0x68..0x78: kernel32.dll
    idata[0x68..0x74].copy_from_slice(b"kernel32.dll");
    // 0x78..0x86: [0,0] + ExitProcess\0
    idata[0x7A..0x86].copy_from_slice(b"ExitProcess\0");
    // 0x86..0x96: [0,0] + GetStdHandle\0
    idata[0x88..0x95].copy_from_slice(b"GetStdHandle\0");
    // 0x96..0xA2: [0,0] + WriteFile\0
    idata[0x98..0xA2].copy_from_slice(b"WriteFile\0");

    idata
}

pub fn emit_pe_exe(program: &TypedProgram) -> Result<Vec<u8>, NativeError> {
    let entry_fn = program
        .functions
        .iter()
        .find(|f| matches!(f.name.as_str(), "main" | "nexus" | "apex"))
        .ok_or(NativeError::NoMainFunction)?
        .name
        .clone();

    let str_fns: HashSet<String> = program
        .functions
        .iter()
        .filter(|f| matches!(f.ret_type, SemType::Str))
        .map(|f| f.name.clone())
        .collect();

    let mut asm = AsmBuilder::new();
    asm.emit_stubs(&entry_fn);

    for func in &program.functions {
        compile_native_function(func, &str_fns, &mut asm)?;
    }

    if asm.rdata.is_empty() {
        asm.rdata.resize(16, 0);
    }

    let text_vsize = asm.code.len() as u32;
    let text_raw_len = align_up_usize(asm.code.len(), FILE_ALIGNMENT);
    let rdata_rva = TEXT_RVA + align_up_u32(text_vsize, SECTION_ALIGNMENT as u32);
    let rdata_vsize = asm.rdata.len() as u32;
    let rdata_raw_len = align_up_usize(asm.rdata.len(), FILE_ALIGNMENT);

    let idata_rva = rdata_rva + align_up_u32(rdata_vsize, SECTION_ALIGNMENT as u32);
    let idata_bytes = build_idata(idata_rva);
    let idata_vsize = idata_bytes.len() as u32;
    let idata_raw_len = align_up_usize(idata_bytes.len(), FILE_ALIGNMENT);

    // Resolve all patches in .text
    for patch in asm.patches {
        match patch {
            TextPatch::CallFn { disp_off, target } => {
                let target_off = asm.fn_offsets.get(&target).copied().ok_or_else(|| {
                    NativeError::UnsupportedExpression(format!(
                        "undefined call target '{}' in PE32+",
                        target
                    ))
                })?;
                let rel = (target_off as isize - (disp_off as isize + 4)) as i32;
                asm.code[disp_off..disp_off + 4].copy_from_slice(&rel.to_le_bytes());
            }
            TextPatch::JmpTarget {
                disp_off,
                target_off,
            } => {
                let rel = (target_off as isize - (disp_off as isize + 4)) as i32;
                asm.code[disp_off..disp_off + 4].copy_from_slice(&rel.to_le_bytes());
            }
            TextPatch::RdataLea {
                disp_off,
                rdata_off,
            } => {
                let target_rva = (rdata_rva + rdata_off) as i64;
                let rip_next_rva = (TEXT_RVA as usize + disp_off + 4) as i64;
                let disp = (target_rva - rip_next_rva) as i32;
                asm.code[disp_off..disp_off + 4].copy_from_slice(&disp.to_le_bytes());
            }
            TextPatch::IatCall { disp_off, slot } => {
                let target_rva = (idata_rva + slot as u32) as i64;
                let rip_next_rva = (TEXT_RVA as usize + disp_off + 4) as i64;
                let disp = (target_rva - rip_next_rva) as i32;
                asm.code[disp_off..disp_off + 4].copy_from_slice(&disp.to_le_bytes());
            }
        }
    }

    let mut text_raw = asm.code;
    text_raw.resize(text_raw_len, 0xCC);
    let mut rdata_raw = asm.rdata;
    rdata_raw.resize(rdata_raw_len, 0x00);
    let mut idata_raw = idata_bytes;
    idata_raw.resize(idata_raw_len, 0x00);

    let text_raw_ptr: u32 = 0x200;
    let rdata_raw_ptr = text_raw_ptr + text_raw.len() as u32;
    let idata_raw_ptr = rdata_raw_ptr + rdata_raw.len() as u32;
    let size_of_image = idata_rva + align_up_u32(idata_vsize, SECTION_ALIGNMENT as u32);
    let size_of_init_data = (rdata_raw.len() + idata_raw.len()) as u32;

    let mut exe = vec![0u8; 0x200];
    exe[0..2].copy_from_slice(b"MZ");
    let pe_offset: u32 = 0x80;
    exe[0x3C..0x40].copy_from_slice(&pe_offset.to_le_bytes());

    let pe_idx = pe_offset as usize;
    exe[pe_idx..pe_idx + 4].copy_from_slice(b"PE\0\0");

    // COFF File Header
    let coff_idx = pe_idx + 4;
    exe[coff_idx..coff_idx + 2].copy_from_slice(&0x8664u16.to_le_bytes()); // AMD64
    exe[coff_idx + 2..coff_idx + 4].copy_from_slice(&3u16.to_le_bytes()); // 3 sections
    exe[coff_idx + 16..coff_idx + 18].copy_from_slice(&240u16.to_le_bytes()); // SizeOfOptionalHeader
    exe[coff_idx + 18..coff_idx + 20].copy_from_slice(&0x0022u16.to_le_bytes()); // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE

    // Optional Header (PE32+)
    let opt_idx = coff_idx + 20;
    exe[opt_idx..opt_idx + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
    exe[opt_idx + 2] = 1;
    exe[opt_idx + 3] = 0;
    exe[opt_idx + 4..opt_idx + 8].copy_from_slice(&(text_raw.len() as u32).to_le_bytes());
    exe[opt_idx + 8..opt_idx + 12].copy_from_slice(&size_of_init_data.to_le_bytes());
    exe[opt_idx + 16..opt_idx + 20].copy_from_slice(&TEXT_RVA.to_le_bytes()); // AddressOfEntryPoint
    exe[opt_idx + 20..opt_idx + 24].copy_from_slice(&TEXT_RVA.to_le_bytes()); // BaseOfCode
    exe[opt_idx + 24..opt_idx + 32].copy_from_slice(&IMAGE_BASE.to_le_bytes());
    exe[opt_idx + 32..opt_idx + 36].copy_from_slice(&(SECTION_ALIGNMENT as u32).to_le_bytes());
    exe[opt_idx + 36..opt_idx + 40].copy_from_slice(&(FILE_ALIGNMENT as u32).to_le_bytes());
    exe[opt_idx + 40..opt_idx + 42].copy_from_slice(&6u16.to_le_bytes());
    exe[opt_idx + 48..opt_idx + 50].copy_from_slice(&6u16.to_le_bytes());
    exe[opt_idx + 56..opt_idx + 60].copy_from_slice(&size_of_image.to_le_bytes());
    exe[opt_idx + 60..opt_idx + 64].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfHeaders
    exe[opt_idx + 68..opt_idx + 70].copy_from_slice(&3u16.to_le_bytes()); // Console
    exe[opt_idx + 70..opt_idx + 72].copy_from_slice(&0x8100u16.to_le_bytes()); // TERMINAL_SERVER_AWARE | NX_COMPAT
    exe[opt_idx + 72..opt_idx + 80].copy_from_slice(&0x100000u64.to_le_bytes());
    exe[opt_idx + 80..opt_idx + 88].copy_from_slice(&0x1000u64.to_le_bytes());
    exe[opt_idx + 88..opt_idx + 96].copy_from_slice(&0x100000u64.to_le_bytes());
    exe[opt_idx + 96..opt_idx + 104].copy_from_slice(&0x1000u64.to_le_bytes());
    exe[opt_idx + 108..opt_idx + 112].copy_from_slice(&16u32.to_le_bytes());

    // Data Directory 1: Import Table
    exe[opt_idx + 120..opt_idx + 124].copy_from_slice(&idata_rva.to_le_bytes());
    exe[opt_idx + 124..opt_idx + 128].copy_from_slice(&40u32.to_le_bytes());
    // Data Directory 12: IAT
    exe[opt_idx + 208..opt_idx + 212].copy_from_slice(&(idata_rva + 0x48).to_le_bytes());
    exe[opt_idx + 212..opt_idx + 216].copy_from_slice(&32u32.to_le_bytes());

    // Section Headers (3 x 40B starting at 0x188 -> ends at 0x200 exact)
    let sec0 = opt_idx + 240;
    write_section_hdr(
        &mut exe[sec0..sec0 + 40],
        b".text\0\0\0",
        text_vsize,
        TEXT_RVA,
        text_raw.len() as u32,
        text_raw_ptr,
        0x60000020,
    );
    let sec1 = sec0 + 40;
    write_section_hdr(
        &mut exe[sec1..sec1 + 40],
        b".rdata\0\0",
        rdata_vsize,
        rdata_rva,
        rdata_raw.len() as u32,
        rdata_raw_ptr,
        0x40000040,
    );
    let sec2 = sec1 + 40;
    write_section_hdr(
        &mut exe[sec2..sec2 + 40],
        b".idata\0\0",
        idata_vsize,
        idata_rva,
        idata_raw.len() as u32,
        idata_raw_ptr,
        0xC0000040,
    );

    exe.extend_from_slice(&text_raw);
    exe.extend_from_slice(&rdata_raw);
    exe.extend_from_slice(&idata_raw);

    Ok(exe)
}

fn write_section_hdr(
    dst: &mut [u8],
    name: &[u8; 8],
    vsize: u32,
    rva: u32,
    raw_size: u32,
    raw_ptr: u32,
    characteristics: u32,
) {
    dst[0..8].copy_from_slice(name);
    dst[8..12].copy_from_slice(&vsize.to_le_bytes());
    dst[12..16].copy_from_slice(&rva.to_le_bytes());
    dst[16..20].copy_from_slice(&raw_size.to_le_bytes());
    dst[20..24].copy_from_slice(&raw_ptr.to_le_bytes());
    dst[36..40].copy_from_slice(&characteristics.to_le_bytes());
}
