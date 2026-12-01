use crate::types::SemType;
use crate::vm::{VmError, VmValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimordialOp {
    Achlys,
    Nyx,
    Moros,
    Lethes,
    Oizys,
    Acheron,
    Penthos,
    Hypnos,
    Luctus,
    Erebus,
    Oneiros,
    Cocytus,
    Void,
    Mourn,
    Elegy,
    Noir,
    Ash,
    Lament,
    Morbid,
    Cry,
    Fall,
    Lost,
    Pain,
    Fade,
    Wept,
    Tears,
    Sin,
    Chaos,
}

pub fn lookup_primordial(name: &str) -> Option<(PrimordialOp, SemType)> {
    match name {
        "achlys" => Some((PrimordialOp::Achlys, SemType::Str)),
        "nyx" => Some((PrimordialOp::Nyx, SemType::I32)),
        "moros" => Some((PrimordialOp::Moros, SemType::Unit)),
        "lethes" | "scrub" => Some((PrimordialOp::Lethes, SemType::I32)),
        "oizys" => Some((PrimordialOp::Oizys, SemType::Unit)),
        "acheron" => Some((PrimordialOp::Acheron, SemType::Str)),
        "penthos" => Some((PrimordialOp::Penthos, SemType::Unit)),
        "hypnos" => Some((PrimordialOp::Hypnos, SemType::Unit)),
        "luctus" => Some((PrimordialOp::Luctus, SemType::Unit)),
        "erebus" => Some((PrimordialOp::Erebus, SemType::Str)),
        "oneiros" => Some((PrimordialOp::Oneiros, SemType::Unit)),
        "cocytus" => Some((PrimordialOp::Cocytus, SemType::Str)),
        "void" => Some((PrimordialOp::Void, SemType::Unit)),
        "mourn" => Some((PrimordialOp::Mourn, SemType::Unit)),
        "elegy" => Some((PrimordialOp::Elegy, SemType::Str)),
        "noir" => Some((PrimordialOp::Noir, SemType::Str)),
        "ash" | "reclaim" | "mem.reclaim" => Some((PrimordialOp::Ash, SemType::I32)),
        "lament" | "guard" => Some((PrimordialOp::Lament, SemType::Unit)),
        "morbid" => Some((PrimordialOp::Morbid, SemType::Unit)),
        "cry" => Some((PrimordialOp::Cry, SemType::Unit)),
        "fall" => Some((PrimordialOp::Fall, SemType::Unit)),
        "lost" => Some((PrimordialOp::Lost, SemType::Bool)),
        "pain" | "cycles" | "cpu.cycles" => Some((PrimordialOp::Pain, SemType::I32)),
        "fade" => Some((PrimordialOp::Fade, SemType::Unit)),
        "wept" => Some((PrimordialOp::Wept, SemType::Str)),
        "tears" | "leaks" | "mem.leaks" => Some((PrimordialOp::Tears, SemType::I32)),
        "sin" => Some((PrimordialOp::Sin, SemType::Bool)),
        "chaos" => Some((PrimordialOp::Chaos, SemType::I32)),
        _ => None,
    }
}

pub fn execute_primordial(
    op: PrimordialOp,
    args: &[VmValue],
    cycle_count: u64,
    frame_depth: usize,
    ip: usize,
    stack_len: usize,
    history_len: usize,
) -> Result<VmValue, VmError> {
    match op {
        PrimordialOp::Achlys => {
            let seed = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                Some(VmValue::Int(i)) => i.to_string(),
                _ => "achlys_shroud".to_string(),
            };
            let mut hash: u64 = 0xcbf29ce484222325;
            for b in seed.as_bytes() {
                hash ^= *b as u64;
                hash = hash.wrapping_mul(0x100000001b3);
            }
            Ok(VmValue::Str(format!("achlys#{:016x}", hash)))
        }
        PrimordialOp::Nyx => {
            use std::time::{SystemTime, UNIX_EPOCH};
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0xdeadbeef);
            let mut x = nanos ^ (cycle_count.wrapping_mul(0x517cc1b727220a95));
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let val = ((x as i64).abs() % 1_000_000_007) + 1;
            Ok(VmValue::Int(val))
        }
        PrimordialOp::Moros => {
            let msg = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                Some(VmValue::Int(i)) => format!("doom code {}", i),
                _ => "inescapable doom encountered".to_string(),
            };
            Err(VmError::new(format!("CHTHONIC DOOM (moros): {}", msg)))
        }
        PrimordialOp::Lethes => {
            Ok(VmValue::Int(0))
        }
        PrimordialOp::Oizys => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Acheron => {
            let target = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                Some(VmValue::Int(i)) => format!("syscall_{}", i),
                _ => "gateway".to_string(),
            };
            Ok(VmValue::Str(format!("acheron://boundary/{}", target)))
        }
        PrimordialOp::Penthos => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Hypnos => {
            let ms = match args.first() {
                Some(VmValue::Int(i)) => (*i).clamp(0, 500) as u64,
                _ => 0,
            };
            if ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
            Ok(VmValue::Unit)
        }
        PrimordialOp::Luctus => {
            let msg = match args.first() {
                Some(VmValue::Str(s)) => s.as_str(),
                _ => "diagnostic warning",
            };
            eprintln!("[LUCTUS WARNING]: {}", msg);
            Ok(VmValue::Unit)
        }
        PrimordialOp::Erebus => {
            Ok(VmValue::Str("erebus://dark_sandbox_v1".to_string()))
        }
        PrimordialOp::Oneiros => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Cocytus => {
            Ok(VmValue::Str(format!("cocytus#frames:depth_{}_ip_{}", frame_depth, ip)))
        }
        PrimordialOp::Void => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Mourn => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Elegy => {
            let event = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                _ => "telemetry_span".to_string(),
            };
            Ok(VmValue::Str(format!("elegy://span/{}", event)))
        }
        PrimordialOp::Noir => {
            Ok(VmValue::Str("noir#0".to_string()))
        }
        PrimordialOp::Ash => {
            Ok(VmValue::Int(stack_len as i64))
        }
        PrimordialOp::Lament => {
            let ok = match args.first() {
                Some(VmValue::Bool(b)) => *b,
                Some(VmValue::Int(i)) => *i != 0,
                _ => true,
            };
            if !ok {
                let msg = match args.get(1) {
                    Some(VmValue::Str(s)) => s.clone(),
                    _ => "sovereign invariant shattered".to_string(),
                };
                return Err(VmError::new(format!("LAMENTATION: {}", msg)));
            }
            Ok(VmValue::Unit)
        }
        PrimordialOp::Morbid => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Cry => {
            let msg = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                Some(VmValue::Int(i)) => i.to_string(),
                _ => "".to_string(),
            };
            eprintln!("[CRY]: {}", msg);
            Ok(VmValue::Unit)
        }
        PrimordialOp::Fall => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Lost => {
            let is_lost = match args.first() {
                Some(VmValue::Unit) => true,
                Some(VmValue::Int(0)) => true,
                Some(VmValue::Bool(false)) => true,
                None => true,
                _ => false,
            };
            Ok(VmValue::Bool(is_lost))
        }
        PrimordialOp::Pain => {
            Ok(VmValue::Int(cycle_count as i64))
        }
        PrimordialOp::Fade => {
            Ok(VmValue::Unit)
        }
        PrimordialOp::Wept => {
            Ok(VmValue::Str(format!("wept#checkpoint_{}", history_len)))
        }
        PrimordialOp::Tears => {
            Ok(VmValue::Int(0))
        }
        PrimordialOp::Sin => {
            Ok(VmValue::Bool(false))
        }
        PrimordialOp::Chaos => {
            use std::time::{SystemTime, UNIX_EPOCH};
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x1337);
            let noise = ((nanos ^ cycle_count) % 255) as i64;
            let base = match args.first() {
                Some(VmValue::Int(i)) => *i,
                _ => 100,
            };
            Ok(VmValue::Int(base ^ noise))
        }
    }
}

pub fn resolve_callee_name(expr: &crate::ast::Expr) -> Option<String> {
    match &expr.kind {
        crate::ast::ExprKind::Ident(name) => Some(name.clone()),
        crate::ast::ExprKind::MemberAccess { target, field } => {
            if let crate::ast::ExprKind::Ident(ns) = &target.kind {
                Some(format!("{}.{}", ns, field))
            } else {
                None
            }
        }
        _ => None,
    }
}