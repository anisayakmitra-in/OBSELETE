use crate::capabilities::CapabilityKind;
use crate::json::{parse_json, JsonValue};
use crate::types::SemType;
use crate::vm::{HeapObject, MapKey, VmError, VmValue};
use std::collections::{BTreeMap, HashSet};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
    QAlloc,
    QMeasure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostOp {
    FsRead,
    FsWrite,
    FsExists,
    FsMkdir,
    FsListDir,
    FsRemove,
    HttpGet,
    NetTcpConnect,
    NetTcpListen,
    NetTcpAccept,
    NetTcpRead,
    NetTcpWrite,
    NetTcpClose,
    NetSend,
    OsArgs,
    OsEnv,
    OsCwd,
    ProcessRun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinOp {
    VecNew,
    VecPush,
    VecPop,
    VecLen,
    VecGet,
    VecSet,
    MapNew,
    MapInsert,
    MapGet,
    MapContains,
    StrLen,
    StrContains,
    StrStartsWith,
    StrEndsWith,
    StrTrim,
    StrFromInt,
    StrSlice,
    StrSplit,
    StrReplace,
    IoPrintln,
    IoPrint,
    IoEprintln,
    IoReadLine,
    JsonParse,
    JsonStringify,
    CryptoSha256,
    CryptoRandomBytes,
    TimeNowMs,
    ToStr,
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
        "q_alloc" => Some((PrimordialOp::QAlloc, SemType::Qubit)),
        "q_measure" => Some((PrimordialOp::QMeasure, SemType::Bool)),
        _ => None,
    }
}

pub fn lookup_host_op(name: &str) -> Option<(HostOp, CapabilityKind)> {
    match name {
        "fs_read" => Some((HostOp::FsRead, CapabilityKind::Fs)),
        "fs_write" => Some((HostOp::FsWrite, CapabilityKind::Fs)),
        "fs_exists" => Some((HostOp::FsExists, CapabilityKind::Fs)),
        "fs_mkdir" => Some((HostOp::FsMkdir, CapabilityKind::Fs)),
        "fs_list_dir" => Some((HostOp::FsListDir, CapabilityKind::Fs)),
        "fs_remove" => Some((HostOp::FsRemove, CapabilityKind::Fs)),
        "http_get" => Some((HostOp::HttpGet, CapabilityKind::Network)),
        "net_tcp_connect" => Some((HostOp::NetTcpConnect, CapabilityKind::Network)),
        "net_tcp_listen" => Some((HostOp::NetTcpListen, CapabilityKind::Network)),
        "net_tcp_accept" => Some((HostOp::NetTcpAccept, CapabilityKind::Network)),
        "net_tcp_read" => Some((HostOp::NetTcpRead, CapabilityKind::Network)),
        "net_tcp_write" => Some((HostOp::NetTcpWrite, CapabilityKind::Network)),
        "net_tcp_close" => Some((HostOp::NetTcpClose, CapabilityKind::Network)),
        "net_send" => Some((HostOp::NetSend, CapabilityKind::Network)),
        "os_args" => Some((HostOp::OsArgs, CapabilityKind::Process)),
        "os_env" => Some((HostOp::OsEnv, CapabilityKind::Process)),
        "os_cwd" => Some((HostOp::OsCwd, CapabilityKind::Process)),
        "process_run" => Some((HostOp::ProcessRun, CapabilityKind::Process)),
        _ => None,
    }
}

pub fn lookup_builtin_op(name: &str) -> Option<BuiltinOp> {
    match name {
        "vec_new" => Some(BuiltinOp::VecNew),
        "vec_push" => Some(BuiltinOp::VecPush),
        "vec_pop" => Some(BuiltinOp::VecPop),
        "vec_len" => Some(BuiltinOp::VecLen),
        "vec_get" => Some(BuiltinOp::VecGet),
        "vec_set" => Some(BuiltinOp::VecSet),
        "map_new" => Some(BuiltinOp::MapNew),
        "map_insert" | "map_set" => Some(BuiltinOp::MapInsert),
        "map_get" => Some(BuiltinOp::MapGet),
        "map_contains" => Some(BuiltinOp::MapContains),
        "str_len" => Some(BuiltinOp::StrLen),
        "str_contains" => Some(BuiltinOp::StrContains),
        "str_starts_with" => Some(BuiltinOp::StrStartsWith),
        "str_ends_with" => Some(BuiltinOp::StrEndsWith),
        "str_trim" => Some(BuiltinOp::StrTrim),
        "str_from_int" => Some(BuiltinOp::StrFromInt),
        "str_slice" => Some(BuiltinOp::StrSlice),
        "str_split" => Some(BuiltinOp::StrSplit),
        "str_replace" => Some(BuiltinOp::StrReplace),
        "io_println" => Some(BuiltinOp::IoPrintln),
        "io_print" => Some(BuiltinOp::IoPrint),
        "io_eprintln" => Some(BuiltinOp::IoEprintln),
        "io_read_line" | "read_line" => Some(BuiltinOp::IoReadLine),
        "json_parse" => Some(BuiltinOp::JsonParse),
        "json_stringify" => Some(BuiltinOp::JsonStringify),
        "crypto_sha256" => Some(BuiltinOp::CryptoSha256),
        "crypto_random_bytes" | "random_bytes" => Some(BuiltinOp::CryptoRandomBytes),
        "time_now_ms" => Some(BuiltinOp::TimeNowMs),
        "to_str" => Some(BuiltinOp::ToStr),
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
        PrimordialOp::Lethes => Ok(VmValue::Int(0)),
        PrimordialOp::Oizys => Ok(VmValue::Unit),
        PrimordialOp::Acheron => {
            let target = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                Some(VmValue::Int(i)) => format!("syscall_{}", i),
                _ => "gateway".to_string(),
            };
            Ok(VmValue::Str(format!("acheron://boundary/{}", target)))
        }
        PrimordialOp::Penthos => Ok(VmValue::Unit),
        PrimordialOp::Hypnos => {
            let ms = match args.first() {
                Some(VmValue::Int(i)) => (*i).clamp(0, 500) as u64,
                _ => 0,
            };
            if ms > 0 {
                std::thread::sleep(Duration::from_millis(ms));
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
        PrimordialOp::Erebus => Ok(VmValue::Str("erebus://dark_sandbox_v1".to_string())),
        PrimordialOp::Oneiros => Ok(VmValue::Unit),
        PrimordialOp::Cocytus => {
            Ok(VmValue::Str(format!("cocytus#frames:depth_{}_ip_{}", frame_depth, ip)))
        }
        PrimordialOp::Void => Ok(VmValue::Unit),
        PrimordialOp::Mourn => Ok(VmValue::Unit),
        PrimordialOp::Elegy => {
            let event = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                _ => "telemetry_span".to_string(),
            };
            Ok(VmValue::Str(format!("elegy://span/{}", event)))
        }
        PrimordialOp::Noir => Ok(VmValue::Str("noir#0".to_string())),
        PrimordialOp::Ash => Ok(VmValue::Int(stack_len as i64)),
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
        PrimordialOp::Morbid => Ok(VmValue::Unit),
        PrimordialOp::Cry => {
            let msg = match args.first() {
                Some(VmValue::Str(s)) => s.clone(),
                Some(VmValue::Int(i)) => i.to_string(),
                _ => "".to_string(),
            };
            eprintln!("[CRY]: {}", msg);
            Ok(VmValue::Unit)
        }
        PrimordialOp::Fall => Ok(VmValue::Unit),
        PrimordialOp::Lost => {
            let is_lost = matches!(
                args.first(),
                Some(VmValue::Unit) | Some(VmValue::Int(0)) | Some(VmValue::Bool(false)) | None
            );
            Ok(VmValue::Bool(is_lost))
        }
        PrimordialOp::Pain => Ok(VmValue::Int(cycle_count as i64)),
        PrimordialOp::Fade => Ok(VmValue::Unit),
        PrimordialOp::Wept => Ok(VmValue::Str(format!("wept#checkpoint_{}", history_len))),
        PrimordialOp::Tears => Ok(VmValue::Int(0)),
        PrimordialOp::Sin => Ok(VmValue::Bool(false)),
        PrimordialOp::Chaos => {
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
        PrimordialOp::QAlloc | PrimordialOp::QMeasure => {
            Err(VmError::new("Quantum primordial must execute inside VM quantum context"))
        }
    }
}

pub fn resolve_callee_name(expr: &crate::ast::Expr) -> Option<String> {
    match &expr.kind {
        crate::ast::ExprKind::Ident(name) => Some(name.clone()),
        crate::ast::ExprKind::Path(segs) => Some(segs.join("::")),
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

// ============================================================================
// Pure-Rust Stdlib & Host Helpers (Zero external dependencies)
// ============================================================================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = sha256_bytes(data);
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(s, "{:02x}", b);
    }
    s
}

static RNG_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn random_bytes_vec(n: i64) -> Result<Vec<u8>, VmError> {
    if !(0..=1_048_576).contains(&n) {
        return Err(VmError::new(format!(
            "crypto_random_bytes: invalid length {} (expected 0..=1048576)",
            n
        )));
    }
    let count = n as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut seed = Vec::with_capacity(48);
    let rs1 = RandomState::new().hash_one(RNG_SEQ.fetch_add(1, Ordering::Relaxed));
    let rs2 = RandomState::new().hash_one(std::process::id());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    seed.extend_from_slice(&rs1.to_le_bytes());
    seed.extend_from_slice(&rs2.to_le_bytes());
    seed.extend_from_slice(&nanos.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());

    let mut out = Vec::with_capacity(count);
    let mut ctr: u64 = 0;
    while out.len() < count {
        let mut block_in = Vec::with_capacity(seed.len() + 8);
        block_in.extend_from_slice(&seed);
        block_in.extend_from_slice(&ctr.to_le_bytes());
        let digest = sha256_bytes(&block_in);
        let take = (count - out.len()).min(32);
        out.extend_from_slice(&digest[..take]);
        ctr += 1;
    }
    Ok(out)
}

pub fn parse_json_str(s: &str) -> Result<JsonValue, VmError> {
    parse_json(s).map_err(|e| VmError::new(format!("JSON parse error: {}", e)))
}

pub fn vm_value_to_json(heap: &[HeapObject], val: &VmValue) -> JsonValue {
    let mut visiting = HashSet::new();
    vm_value_to_json_inner(heap, val, &mut visiting, 0)
}

fn vm_value_to_json_inner(
    heap: &[HeapObject],
    val: &VmValue,
    visiting: &mut HashSet<usize>,
    depth: usize,
) -> JsonValue {
    if depth > 128 {
        return JsonValue::Str("<...>".to_string());
    }
    match val {
        VmValue::Unit => JsonValue::Null,
        VmValue::Bool(b) => JsonValue::Bool(*b),
        VmValue::Int(i) => JsonValue::Int(*i),
        VmValue::Float(f) => JsonValue::from(*f),
        VmValue::Str(s) => JsonValue::Str(s.clone()),
        VmValue::Json(jv) => jv.clone(),
        VmValue::Vec(id) => {
            if !visiting.insert(*id) {
                return JsonValue::Str("<cycle>".to_string());
            }
            let res = match heap.get(*id) {
                Some(HeapObject::Vec(items)) => JsonValue::Array(
                    items
                        .iter()
                        .map(|v| vm_value_to_json_inner(heap, v, visiting, depth + 1))
                        .collect(),
                ),
                _ => JsonValue::Array(Vec::new()),
            };
            visiting.remove(id);
            res
        }
        VmValue::Map(id) => {
            if !visiting.insert(*id) {
                return JsonValue::Str("<cycle>".to_string());
            }
            let res = match heap.get(*id) {
                Some(HeapObject::Map(map)) => {
                    let mut obj = BTreeMap::new();
                    for (k, v) in map {
                        let ks = match k {
                            MapKey::Str(s) => s.clone(),
                            MapKey::Int(i) => i.to_string(),
                            MapKey::Bool(b) => b.to_string(),
                            MapKey::Unit => "null".to_string(),
                        };
                        obj.insert(ks, vm_value_to_json_inner(heap, v, visiting, depth + 1));
                    }
                    JsonValue::Object(obj)
                }
                _ => JsonValue::Object(BTreeMap::new()),
            };
            visiting.remove(id);
            res
        }
        VmValue::Struct(id) => {
            if !visiting.insert(*id) {
                return JsonValue::Str("<cycle>".to_string());
            }
            let res = match heap.get(*id) {
                Some(HeapObject::Struct { fields, .. }) => {
                    let mut obj = BTreeMap::new();
                    for (k, v) in fields {
                        obj.insert(k.clone(), vm_value_to_json_inner(heap, v, visiting, depth + 1));
                    }
                    JsonValue::Object(obj)
                }
                _ => JsonValue::Null,
            };
            visiting.remove(id);
            res
        }
        VmValue::Enum { variant, payload, .. } => {
            if variant == "None" && payload.is_empty() {
                JsonValue::Null
            } else if (variant == "Some" || variant == "Ok") && payload.len() == 1 {
                vm_value_to_json_inner(heap, &payload[0], visiting, depth + 1)
            } else if payload.is_empty() {
                JsonValue::Str(variant.clone())
            } else if payload.len() == 1 {
                let mut obj = BTreeMap::new();
                obj.insert(
                    variant.clone(),
                    vm_value_to_json_inner(heap, &payload[0], visiting, depth + 1),
                );
                JsonValue::Object(obj)
            } else {
                let mut obj = BTreeMap::new();
                obj.insert(
                    variant.clone(),
                    JsonValue::Array(
                        payload
                            .iter()
                            .map(|p| vm_value_to_json_inner(heap, p, visiting, depth + 1))
                            .collect(),
                    ),
                );
                JsonValue::Object(obj)
            }
        }
        VmValue::Qubit { id, .. } => JsonValue::Str(format!("qubit#{}", id)),
        VmValue::Cap { id, kind } => JsonValue::Str(format!("cap#{}({})", id, kind.display_name())),
        VmValue::ActorId(id) => JsonValue::Str(format!("actor#{}", id)),
        VmValue::Range { start, end } => {
            let mut obj = BTreeMap::new();
            obj.insert("start".into(), JsonValue::Int(*start));
            obj.insert("end".into(), JsonValue::Int(*end));
            JsonValue::Object(obj)
        }
        VmValue::Closure { func, .. } => JsonValue::Str(format!("<closure:{}>", func.name)),
        VmValue::FnRef(name) => JsonValue::Str(format!("<fn:{}>", name)),
    }
}

pub fn format_vm_display(heap: &[HeapObject], val: &VmValue) -> String {
    let mut visiting = HashSet::new();
    format_vm_display_inner(heap, val, &mut visiting, 0)
}

fn format_vm_display_inner(
    heap: &[HeapObject],
    val: &VmValue,
    visiting: &mut HashSet<usize>,
    depth: usize,
) -> String {
    if depth > 128 {
        return "<...>".to_string();
    }
    match val {
        VmValue::Str(s) => s.clone(),
        VmValue::Int(i) => i.to_string(),
        VmValue::Float(f) => f.to_string(),
        VmValue::Bool(b) => b.to_string(),
        VmValue::Unit => "unit".to_string(),
        VmValue::Json(jv) => jv.to_compact_string(),
        VmValue::Qubit { id, state } => format!("Qubit(#{}, {:?})", id, state),
        VmValue::Cap { id, kind } => format!("Cap(#{}, {})", id, kind.display_name()),
        VmValue::ActorId(id) => format!("Actor(#{})", id),
        VmValue::Range { start, end } => format!("{}..{}", start, end),
        VmValue::FnRef(name) => format!("<fn {}>", name),
        VmValue::Closure { func, .. } => format!("<closure {}>", func.name),
        VmValue::Vec(id) => {
            if !visiting.insert(*id) {
                return "<cycle>".to_string();
            }
            let res = match heap.get(*id) {
                Some(HeapObject::Vec(items)) => {
                    let inner: Vec<String> = items
                        .iter()
                        .map(|v| format_vm_display_inner(heap, v, visiting, depth + 1))
                        .collect();
                    format!("[{}]", inner.join(", "))
                }
                _ => "[]".to_string(),
            };
            visiting.remove(id);
            res
        }
        VmValue::Map(id) => {
            if !visiting.insert(*id) {
                return "<cycle>".to_string();
            }
            let res = match heap.get(*id) {
                Some(HeapObject::Map(map)) => {
                    let inner: Vec<String> = map
                        .iter()
                        .map(|(k, v)| {
                            format!("{:?}: {}", k, format_vm_display_inner(heap, v, visiting, depth + 1))
                        })
                        .collect();
                    format!("{{{}}}", inner.join(", "))
                }
                _ => "{}".to_string(),
            };
            visiting.remove(id);
            res
        }
        VmValue::Struct(id) => {
            if !visiting.insert(*id) {
                return "<cycle>".to_string();
            }
            let res = match heap.get(*id) {
                Some(HeapObject::Struct { type_name, fields }) => {
                    let inner: Vec<String> = fields
                        .iter()
                        .map(|(k, v)| {
                            format!("{}: {}", k, format_vm_display_inner(heap, v, visiting, depth + 1))
                        })
                        .collect();
                    format!("{} {{ {} }}", type_name, inner.join(", "))
                }
                _ => "<struct>".to_string(),
            };
            visiting.remove(id);
            res
        }
        VmValue::Enum {
            type_name,
            variant,
            payload,
        } => {
            if payload.is_empty() {
                format!("{}::{}", type_name, variant)
            } else {
                let inner: Vec<String> = payload
                    .iter()
                    .map(|v| format_vm_display_inner(heap, v, visiting, depth + 1))
                    .collect();
                format!("{}::{}({})", type_name, variant, inner.join(", "))
            }
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    for i in 0..buf.len() {
        if i + 4 <= buf.len() && &buf[i..i + 4] == b"\r\n\r\n" {
            return Some((i, i + 4));
        }
        if i + 2 <= buf.len() && &buf[i..i + 2] == b"\n\n" {
            return Some((i, i + 2));
        }
    }
    None
}

fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, VmError> {
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < raw.len() {
        let line_end = raw[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .map(|p| pos + p)
            .ok_or_else(|| VmError::new("http_get: malformed chunked encoding"))?;
        let line = std::str::from_utf8(&raw[pos..line_end])
            .map_err(|_| VmError::new("http_get: invalid UTF-8 in chunk size"))?;
        let hex_part = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex_part, 16)
            .map_err(|_| VmError::new("http_get: invalid chunk size"))?;
        pos = line_end + 2;
        if size == 0 {
            return Ok(out);
        }
        if pos + size > raw.len() {
            return Err(VmError::new("http_get: truncated chunked body"));
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size;
        if pos + 2 <= raw.len() && &raw[pos..pos + 2] == b"\r\n" {
            pos += 2;
        }
    }
    Ok(out)
}

pub fn http_get_pure(url: &str) -> Result<String, VmError> {
    if url.starts_with("https://") {
        return Err(VmError::new(
            "http_get: HTTPS is not supported in zero-dependency Stage-0 runtime",
        ));
    }
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| VmError::new(format!("http_get: invalid URL '{}' (expected http://)", url)))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(VmError::new("http_get: missing host in URL"));
    }
    let (connect_addr, host_header) = if authority.starts_with('[') {
        if authority.contains("]:") {
            (authority.to_string(), authority.to_string())
        } else {
            (format!("{}:80", authority), authority.to_string())
        }
    } else if authority.contains(':') {
        (authority.to_string(), authority.to_string())
    } else {
        (format!("{}:80", authority), authority.to_string())
    };

    let mut stream = TcpStream::connect(&connect_addr)
        .map_err(|e| VmError::new(format!("http_get connect '{}' failed: {}", connect_addr, e)))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        path, host_header
    );
    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| VmError::new(format!("http_get write failed: {}", e)))?;

    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut header_split: Option<(usize, usize)> = None;
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if raw.len() > 16 * 1024 * 1024 {
                    return Err(VmError::new("http_get: response exceeded 16MB limit"));
                }
                if header_split.is_none()
                    && let Some((hdr_end, body_start)) = find_header_end(&raw)
                {
                    header_split = Some((hdr_end, body_start));
                    let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]);
                    for line in hdr_str.lines().skip(1) {
                        if let Some((k, v)) = line.split_once(':') {
                            let kl = k.trim().to_ascii_lowercase();
                            if kl == "content-length" {
                                content_length = v.trim().parse::<usize>().ok();
                            } else if kl == "transfer-encoding"
                                && v.to_ascii_lowercase().contains("chunked")
                            {
                                is_chunked = true;
                            }
                        }
                    }
                }
                if let Some((_, body_start)) = header_split {
                    if let Some(cl) = content_length
                        && raw.len().saturating_sub(body_start) >= cl
                    {
                        break;
                    }
                    if is_chunked && raw[body_start..].ends_with(b"0\r\n\r\n") {
                        break;
                    }
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if header_split.is_some() {
                    break;
                }
                return Err(VmError::new(format!("http_get read timed out: {}", e)));
            }
            Err(e) => return Err(VmError::new(format!("http_get read failed: {}", e))),
        }
    }

    let (hdr_end, body_start) =
        header_split.ok_or_else(|| VmError::new("http_get: malformed HTTP response"))?;
    let hdr_text = String::from_utf8_lossy(&raw[..hdr_end]);
    let status_line = hdr_text
        .lines()
        .next()
        .ok_or_else(|| VmError::new("http_get: empty HTTP status line"))?;
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| VmError::new(format!("http_get: malformed status line '{}'", status_line)))?;
    if status_code >= 400 {
        return Err(VmError::new(format!("http_get: HTTP status {}", status_code)));
    }

    let body_slice = &raw[body_start..];
    let decoded = if is_chunked {
        decode_chunked(body_slice)?
    } else if let Some(cl) = content_length {
        let end = cl.min(body_slice.len());
        body_slice[..end].to_vec()
    } else {
        body_slice.to_vec()
    };

    Ok(String::from_utf8_lossy(&decoded).into_owned())
}