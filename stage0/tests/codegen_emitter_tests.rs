use obselete::native_emitter::{emit_pe_exe, NativeError};
use obselete::wasm_emitter::{emit_wasm, emit_wasm_with_abi, WasmAbi, WasmError};
use obselete::{check, parse, tokenize};

fn parse_wasm_sections(bytes: &[u8]) -> Vec<(u8, &[u8])> {
    assert_eq!(&bytes[0..8], &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);
    let mut pos = 8usize;
    let mut out = Vec::new();
    while pos < bytes.len() {
        let id = bytes[pos];
        pos += 1;
        let mut size = 0usize;
        let mut shift = 0u32;
        loop {
            let b = bytes[pos];
            pos += 1;
            size |= ((b & 0x7F) as usize) << shift;
            if (b & 0x80) == 0 {
                break;
            }
            shift += 7;
        }
        out.push((id, &bytes[pos..pos + size]));
        pos += size;
    }
    out
}

#[test]
fn test_emit_sovereign_non_binary() {
    let src = r#"
        fn main() -> i32 {
            return 42;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();

    let non_bytes = emit_wasm(&typed).expect(".non emission failed");

    assert_eq!(&non_bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
    assert_eq!(&non_bytes[4..8], &[0x01, 0x00, 0x00, 0x00]);
    assert!(non_bytes.len() > 20);
}

#[test]
fn test_emit_sovereign_nox_binary() {
    let src = r#"
        fn main() -> i32 {
            return 42;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();

    let nox_bytes = emit_pe_exe(&typed).expect(".nox emission failed");

    assert_eq!(&nox_bytes[0..2], b"MZ");
    let pe_offset = u32::from_le_bytes(nox_bytes[0x3C..0x40].try_into().unwrap()) as usize;
    assert!(pe_offset > 0x40);
    assert_eq!(&nox_bytes[pe_offset..pe_offset + 4], b"PE\0\0");
    assert_eq!(&nox_bytes[pe_offset + 4..pe_offset + 6], &[0x64, 0x86]);
}

#[test]
fn test_emit_wasm_multi_fn_control_flow_and_data_sections() {
    let src = r#"
        helper :: (n: quant) => quant {
            i :~ 0;
            acc :~ 0;
            spin i < n {
                if (i % 2) == 0 {
                    acc += i;
                } else {
                    acc += 1;
                }
                i += 1;
            }
            out acc;
        }

        apex :: () => quant {
            guard(helper(6) > 0, "positive");
            banner := "OBSELETE_WASM_MEM";
            neg := -42;
            out neg + 84;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();

    let bytes = emit_wasm(&typed).expect("multi-fn wasm emission");
    let sections = parse_wasm_sections(&bytes);
    let ids: Vec<u8> = sections.iter().map(|(id, _)| *id).collect();
    assert!(!ids.contains(&2), "must not contain Import section");
    for pair in ids.windows(2) {
        assert!(pair[0] < pair[1], "sections not in strict ascending order: {:?}", ids);
    }
    for req in [1u8, 3, 5, 6, 7, 10, 11] {
        assert!(ids.contains(&req), "missing Wasm section {}: {:?}", req, ids);
    }

    let export_sec = sections.iter().find(|(id, _)| *id == 7).unwrap().1;
    assert!(export_sec.windows(4).any(|w| w == b"main"));
    assert!(export_sec.windows(6).any(|w| w == b"memory"));

    let data_sec = sections.iter().find(|(id, _)| *id == 11).unwrap().1;
    assert!(
        data_sec.windows(b"OBSELETE_WASM_MEM".len()).any(|w| w == b"OBSELETE_WASM_MEM"),
        "expected string in Wasm data section"
    );
}

#[test]
fn test_emit_wasm_pandora_abi_exports_and_zero_imports() {
    let src = r#"
        pandora_entry :: (input: strand) => strand {
            if str_len(input) == 0 {
                out "{\"ok\":true}";
            }
            out "{\"ok\":false}";
        }

        apex :: () => quant {
            out 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();

    let bytes = emit_wasm_with_abi(&typed, WasmAbi::Pandora).expect("pandora abi wasm emission");
    let sections = parse_wasm_sections(&bytes);
    let ids: Vec<u8> = sections.iter().map(|(id, _)| *id).collect();
    assert!(!ids.contains(&2), "Pandora ABI must have zero imports");

    let export_sec = sections.iter().find(|(id, _)| *id == 7).unwrap().1;
    for exp in [b"memory".as_slice(), b"pandora_alloc".as_slice(), b"pandora_run".as_slice()] {
        assert!(
            export_sec.windows(exp.len()).any(|w| w == exp),
            "missing Pandora export {:?}",
            String::from_utf8_lossy(exp)
        );
    }

    let data_sec = sections.iter().find(|(id, _)| *id == 11).unwrap().1;
    assert!(
        data_sec.windows(b"{\"ok\":true}".len()).any(|w| w == b"{\"ok\":true}"),
        "missing JSON payload in data section"
    );
}

#[test]
fn test_emit_wasm_no_entry_fails() {
    let src = r#"
        helper :: (x: quant) => quant {
            out x + 1;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let err = emit_wasm(&typed).expect_err("missing entry point must error");
    assert!(matches!(err, WasmError::NoMainFunction));
}

#[test]
fn test_emit_pe_exe_multi_fn_rdata_and_idata_headers() {
    let big_str = format!("OBSELETE_PE_TEST_{}", "X".repeat(520));
    let src = format!(
        r#"
        apex :: () => quant {{
            io_println("{}");
            i :~ 0;
            acc :~ 0;
            spin i < 8 {{
                if (i % 2) == 0 {{
                    acc += i / 2;
                }}
                i += 1;
            }}
            out later_helper(acc) - 42 + 42;
        }}

        later_helper :: (v: quant) => quant {{
            out v + 36;
        }}
    "#,
        big_str
    );
    let tokens = tokenize(&src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();

    let exe = emit_pe_exe(&typed).expect("PE32+ emission failed");
    assert_eq!(&exe[0..2], b"MZ");
    let pe_off = u32::from_le_bytes(exe[0x3C..0x40].try_into().unwrap()) as usize;
    assert_eq!(&exe[pe_off..pe_off + 4], b"PE\0\0");
    let coff = pe_off + 4;
    assert_eq!(u16::from_le_bytes(exe[coff..coff + 2].try_into().unwrap()), 0x8664);
    assert_eq!(u16::from_le_bytes(exe[coff + 2..coff + 4].try_into().unwrap()), 3);

    let opt = coff + 20;
    assert_eq!(u16::from_le_bytes(exe[opt..opt + 2].try_into().unwrap()), 0x020B);
    assert_eq!(u16::from_le_bytes(exe[opt + 70..opt + 72].try_into().unwrap()), 0x8100);
    let import_rva = u32::from_le_bytes(exe[opt + 120..opt + 124].try_into().unwrap());
    let iat_rva = u32::from_le_bytes(exe[opt + 208..opt + 212].try_into().unwrap());
    assert!(import_rva > 0);
    assert!(iat_rva > import_rva);

    let sec0 = opt + 240;
    let sec1 = sec0 + 40;
    let sec2 = sec1 + 40;
    assert_eq!(&exe[sec0..sec0 + 5], b".text");
    assert_eq!(u32::from_le_bytes(exe[sec0 + 36..sec0 + 40].try_into().unwrap()), 0x60000020);
    assert_eq!(&exe[sec1..sec1 + 6], b".rdata");
    assert_eq!(u32::from_le_bytes(exe[sec1 + 36..sec1 + 40].try_into().unwrap()), 0x40000040);
    assert_eq!(&exe[sec2..sec2 + 6], b".idata");
    assert_eq!(u32::from_le_bytes(exe[sec2 + 36..sec2 + 40].try_into().unwrap()), 0xC0000040);

    let idata_raw_size = u32::from_le_bytes(exe[sec2 + 16..sec2 + 20].try_into().unwrap()) as usize;
    let idata_raw_ptr = u32::from_le_bytes(exe[sec2 + 20..sec2 + 24].try_into().unwrap()) as usize;
    assert_eq!(exe.len(), idata_raw_ptr + idata_raw_size);

    for needle in [
        big_str.as_bytes(),
        b"kernel32.dll",
        b"ExitProcess",
        b"GetStdHandle",
        b"WriteFile",
    ] {
        assert!(
            exe.windows(needle.len()).any(|w| w == needle),
            "PE binary missing {:?}",
            String::from_utf8_lossy(needle)
        );
    }

    #[cfg(target_os = "windows")]
    {
        let tmp_exe = std::env::temp_dir().join(format!("obselete_nox_test_{}.exe", std::process::id()));
        std::fs::write(&tmp_exe, &exe).expect("write temp .exe");
        let out = std::process::Command::new(&tmp_exe)
            .output()
            .expect("execute emitted PE32+");
        let _ = std::fs::remove_file(&tmp_exe);
        assert_eq!(out.status.code(), Some(42));
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains(&big_str), "stdout missing big string: {}", stdout);

        // Also verify negative exit code -42
        let neg_src = "apex :: () => quant { out -42; }";
        let neg_typed = check(&parse(&tokenize(neg_src).unwrap()).unwrap()).unwrap();
        let neg_exe = emit_pe_exe(&neg_typed).unwrap();
        let tmp_neg = std::env::temp_dir().join(format!("obselete_nox_neg_{}.exe", std::process::id()));
        std::fs::write(&tmp_neg, &neg_exe).unwrap();
        let neg_out = std::process::Command::new(&tmp_neg).output().unwrap();
        let _ = std::fs::remove_file(&tmp_neg);
        assert_eq!(neg_out.status.code(), Some(-42));
    }
}

#[test]
fn test_emit_pe_exe_no_entry_fails() {
    let src = r#"
        helper :: (x: quant) => quant {
            out x * 2;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let err = emit_pe_exe(&typed).expect_err("missing entry point must error");
    assert!(matches!(err, NativeError::NoMainFunction));
}

fn node_available() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn eval_wasm_in_node(wasm: &[u8], js_body: &str) -> String {
    let dir = std::env::temp_dir().join(format!(
        "obselete_wasm_t5_{}_{}",
        std::process::id(),
        wasm.len()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wasm_path = dir.join("mod.wasm");
    let js_path = dir.join("run.js");
    std::fs::write(&wasm_path, wasm).unwrap();
    let script = format!(
        "const fs = require('fs');\nconst buf = fs.readFileSync({:?});\n(async () => {{\n  if (!WebAssembly.validate(buf)) throw new Error('WebAssembly.validate failed');\n  const mod = await WebAssembly.compile(buf);\n  {}\n}})().catch(e => {{ console.error(e); process.exit(1); }});\n",
        wasm_path.to_string_lossy(),
        js_body
    );
    std::fs::write(&js_path, script).unwrap();
    let out = std::process::Command::new("node")
        .arg(&js_path)
        .output()
        .expect("run node");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "node execution failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn compile_wasm_with(src: &str, abi: WasmAbi) -> Result<Vec<u8>, WasmError> {
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    emit_wasm_with_abi(&typed, abi)
}

#[test]
fn t5_wasm_pandora_unit_entry_and_invalid_signatures() {
    let unit_src = "apex :: () => unit { x := 1; _ := x; }\n";
    let wasm = compile_wasm_with(unit_src, WasmAbi::Pandora).expect("unit pandora ABI must succeed");
    if node_available() {
        let out = eval_wasm_in_node(
            &wasm,
            r#"
            const inst = await WebAssembly.instantiate(mod, {});
            const packed = BigInt(inst.exports.pandora_run(0, 0));
            const len = Number(packed & 0xffffffffn);
            console.log(len);
            "#,
        );
        assert_eq!(out, "0");
    }

    let bad_arg = "pandora_entry :: (x: quant) => quant { out x; }\n";
    let err1 = compile_wasm_with(bad_arg, WasmAbi::Pandora)
        .expect_err("non-strand pandora_entry must fail");
    assert!(matches!(err1, WasmError::Codegen(_)), "got {:?}", err1);

    let two_args = "pandora_entry :: (a: strand, b: strand) => strand { out a; }\n";
    let err2 = compile_wasm_with(two_args, WasmAbi::Pandora)
        .expect_err("2-arg pandora_entry must fail");
    assert!(matches!(err2, WasmError::Codegen(_)), "got {:?}", err2);
}

#[test]
fn t5_wasm_match_arm_mixed_widths_i64_min_struct_enum_and_str_concat() {
    let match_str = r#"
        apex :: () => quant {
            s := "hello";
            out match s {
                v => str_len(v),
            };
        }
    "#;
    let w_str = compile_wasm_with(match_str, WasmAbi::Default).unwrap();

    let match_i64 = r#"
        apex :: () => i64 {
            v := 42i64;
            out match v {
                k => k,
            };
        }
    "#;
    let w_i64 = compile_wasm_with(match_i64, WasmAbi::Default).unwrap();

    let widths_and_i64_min = r#"
        form Pair64 { big: i64 }
        prism Wrap { Num(i64), Empty }
        read_pair :: (p: Pair64) => i64 { out p.big; }
        apex :: () => quant {
            a := -9223372036854775808i64;
            b : i64 := -9223372036854775808;
            p := Pair64 { big: 100 };
            w := Wrap::Num(42);
            sum :~ 0i64;
            scan i over 0i64..4i64 { sum += i; }
            f : single := 1.5;
            ok_lit := (0 < 10i64) && (0.5 < f) && (a == b) && (read_pair(p) == 100i64);
            wval := match w {
                Wrap::Num(n) => n,
                Wrap::Empty => 0i64,
            };
            if ok_lit && (sum == 6i64) && (wval == 42i64) {
                out 1;
            }
            out 0;
        }
    "#;
    let w_widths = compile_wasm_with(widths_and_i64_min, WasmAbi::Default).unwrap();

    let str_concat = r#"
        pandora_entry :: (s: strand) => strand {
            base :~ "ab";
            base += "cd";
            out base + s;
        }
    "#;
    let w_concat = compile_wasm_with(str_concat, WasmAbi::Pandora).unwrap();

    if node_available() {
        let r1 = eval_wasm_in_node(
            &w_str,
            "const inst = await WebAssembly.instantiate(mod, {}); console.log(inst.exports.main());",
        );
        assert_eq!(r1, "5");

        let r2 = eval_wasm_in_node(
            &w_i64,
            "const inst = await WebAssembly.instantiate(mod, {}); console.log(inst.exports.main().toString());",
        );
        assert_eq!(r2, "42");

        let r3 = eval_wasm_in_node(
            &w_widths,
            "const inst = await WebAssembly.instantiate(mod, {}); console.log(inst.exports.main());",
        );
        assert_eq!(r3, "1");

        let r4 = eval_wasm_in_node(
            &w_concat,
            r#"
            const inst = await WebAssembly.instantiate(mod, {});
            const ptr = inst.exports.pandora_alloc(2);
            new Uint8Array(inst.exports.memory.buffer, ptr, 2).set(Buffer.from('ef'));
            const packed = BigInt(inst.exports.pandora_run(ptr, 2));
            const outPtr = Number(packed >> 32n);
            const outLen = Number(packed & 0xffffffffn);
            const text = Buffer.from(inst.exports.memory.buffer, outPtr, outLen).toString('utf8');
            console.log(text);
            "#,
        );
        assert_eq!(r4, "abcdef");
    }
}

#[test]
fn t5_wasm_block_loop_shadowing_and_alloc_guards() {
    let shadow_src = r#"
        apex :: () => quant {
            x := 10;
            if true {
                x := 99i64;
                _ := x + 1i64;
            }
            s :~ 0;
            scan x over 1..4 {
                s += x;
            }
            scan i over 0..5 {
                s += i;
            }
            out x + s;
        }
    "#;
    let w_shadow = compile_wasm_with(shadow_src, WasmAbi::Default).unwrap();

    let alloc_src = "pandora_entry :: (s: strand) => strand { out s; }\n";
    let w_alloc = compile_wasm_with(alloc_src, WasmAbi::Pandora).unwrap();

    if node_available() {
        let res = eval_wasm_in_node(
            &w_shadow,
            "const inst = await WebAssembly.instantiate(mod, {}); console.log(inst.exports.main());",
        );
        // x(10) + scan 1..4 (6) + scan 0..5 (10) = 26
        assert_eq!(res, "26");

        let alloc_res = eval_wasm_in_node(
            &w_alloc,
            r#"
            const inst = await WebAssembly.instantiate(mod, {});
            let negTrap = false;
            try { inst.exports.pandora_alloc(-1); } catch (_) { negTrap = true; }
            const p1 = inst.exports.pandora_alloc(0x7ffffff5);
            let wrapTrap = false;
            try { inst.exports.pandora_alloc(0x7ffffff5); } catch (_) { wrapTrap = true; }
            console.log(`${negTrap},${wrapTrap},${p1 >= 1024}`);
            "#,
        );
        assert_eq!(alloc_res, "true,true,true");
    }
}

#[test]
fn t5_pe_nox_native_codegen_edge_cases() {
    let str_add_src = r#"
        apex :: () => quant {
            s := "ab" + "cd";
            out str_len(s);
        }
    "#;
    let t_str = check(&parse(&tokenize(str_add_src).unwrap()).unwrap()).unwrap();
    let err = emit_pe_exe(&t_str).expect_err("PE32+ string + must fail cleanly at compile time");
    assert!(matches!(err, NativeError::UnsupportedExpression(_)), "got {:?}", err);

    let shadow_src = r#"
        helper :: (a: quant, b: quant, c: quant, d: quant, e: quant, f: quant, g: quant) => quant {
            out (a + b + c + d + e + f + g) + ((-17) % 5);
        }
        apex :: () => quant {
            x :~ 100;
            if true {
                x := 999;
                _ := x;
            }
            scan x over 1..5 {
                _ := x;
            }
            if_assigned := if true {
                tmp := 47;
                tmp
            } else {
                0
            };
            big := -9223372036854775808i64;
            ok_big := if big < 0i64 { 1 } else { 0 };
            // 1+2+3+4+5+6+7 = 28; (-17)%5 = -2 => 26; 100 + 26 + 47 + 1 = 174 (mod 256)
            out x - 100 + helper(1, 2, 3, 4, 5, 6, 7) + if_assigned + ok_big;
        }
    "#;
    let typed = check(&parse(&tokenize(shadow_src).unwrap()).unwrap()).unwrap();
    let exe_bytes = emit_pe_exe(&typed).expect("PE32+ emission for Tier 5 cases must succeed");

    #[cfg(target_os = "windows")]
    {
        let tmp_exe = std::env::temp_dir().join(format!("obselete_nox_t5_{}.exe", std::process::id()));
        std::fs::write(&tmp_exe, &exe_bytes).unwrap();
        let out = std::process::Command::new(&tmp_exe).output().unwrap();
        let _ = std::fs::remove_file(&tmp_exe);
        assert_eq!(out.status.code(), Some(74));
    }
}

#[test]
fn test_emit_wasm_underscored_float_literals() {
    let src = r#"
        read_f32 :: () => sink {
            x : sink := 2_500.25;
            out x;
        }
        apex :: () => dhar {
            big := 1_000.5;
            if read_f32() > 2_000.0sink {
                out big;
            }
            out 0.0;
        }
    "#;
    let wasm = compile_wasm_with(src, WasmAbi::Default).expect("underscored float wasm emission");
    assert!(
        wasm.windows(8).any(|w| w == 1000.5f64.to_le_bytes()),
        "expected IEEE-754 f64 bytes for 1_000.5"
    );
    assert!(
        wasm.windows(4).any(|w| w == 2500.25f32.to_le_bytes()),
        "expected IEEE-754 f32 bytes for 2_500.25"
    );
    if node_available() {
        let out = eval_wasm_in_node(
            &wasm,
            "const inst = await WebAssembly.instantiate(mod, {}); console.log(`${inst.exports.main()},${inst.exports.read_f32()}`);",
        );
        assert_eq!(out, "1000.5,2500.25");
    }
}


