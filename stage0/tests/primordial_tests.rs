use obselete::{check, parse, tokenize, compile_to_bytecode, run_vm};
use obselete::vm::VmValue;

#[test]
fn test_primordial_chthonic_primitives_in_semantic_checker() {
    let src = r#"
        fn underworld_gateway(entropy: quant) -> quant {
            // nyx: primordial randomness, lethes: oblivion memory wipe
            let oblivion = lethes(entropy);
            let secret = nyx();
            return oblivion + secret;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert!(check(&ast).is_ok());
}

#[test]
fn test_primordial_panic_moros_and_hypnos() {
    let src = r#"
        fn existential_handler(is_doomed: tik) -> quant {
            if is_doomed {
                moros("fatal doom reached");
                return 0;
            } else {
                hypnos(10);
                return 1;
            }
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    assert!(check(&ast).is_ok());
}

#[test]
fn test_primordial_vm_execution_entropy_and_oblivion() {
    let src = r#"
        fn main() -> quant {
            let entropy = 9999;
            let oblivion = lethes(entropy);
            let secret = nyx();
            let zero_leaks = tears();
            return oblivion + zero_leaks + secret;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let result = run_vm(&bc).unwrap();

    match result {
        VmValue::Int(val) => {
            assert!(val > 0, "nyx() should return positive entropy");
        }
        _ => panic!("Expected Int from primordial VM execution"),
    }
}

#[test]
fn test_primordial_vm_chaos_and_shroud() {
    let src = r#"
        fn main() -> quant {
            let base = 500;
            let perturbed = chaos(base);
            return perturbed;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let result = run_vm(&bc).unwrap();

    match result {
        VmValue::Int(val) => {
            assert_ne!(val, 0);
        }
        _ => panic!("Expected Int from chaos VM execution"),
    }
}

#[test]
fn test_primordial_vm_moros_doom_failure() {
    let src = r#"
        fn main() -> quant {
            moros("fatal terminal judgment");
            return 42;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let err = run_vm(&bc).unwrap_err();

    assert!(err.message.contains("CHTHONIC DOOM (moros)"));
    assert!(err.message.contains("fatal terminal judgment"));
}

#[test]
fn test_primordial_crypto_sha256_random_and_time() {
    let src = r#"
        apex :: () => tik {
            h := crypto_sha256("abc");
            rb := crypto_random_bytes(16);
            now := time_now_ms();
            out h == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                && rb.len() == 16
                && now > 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    assert_eq!(res, VmValue::Bool(true));
}

#[test]
fn test_primordial_json_roundtrip_and_bad_escape_error() {
    let src = r#"
        apex :: () => tik {
            parsed := json_parse("{\"k\":42}");
            s := json_stringify(parsed);
            out s == "{\"k\":42}";
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    assert_eq!(res, VmValue::Bool(true));

    let bad_src = r#"
        apex :: () => quant {
            _ := json_parse("{\"x\":\"\\uZZZZ\"}");
            out 0;
        }
    "#;
    let tokens2 = tokenize(bad_src).unwrap();
    let ast2 = parse(&tokens2).unwrap();
    let typed2 = check(&ast2).unwrap();
    let bc2 = compile_to_bytecode(&typed2).unwrap();
    let err = run_vm(&bc2).expect_err("malformed json escape must return clean VmError");
    assert!(!err.message.is_empty());
}

#[test]
fn test_primordial_fs_and_os_args_forwarding() {
    let tmp = std::env::temp_dir().join(format!(
        "obselete_primordial_fs_{}.txt",
        std::process::id()
    ));
    let tmp_str = tmp.to_string_lossy().replace('\\', "\\\\");
    let src = format!(
        r#"
        apex :: () => tik {{
            has_arg :~ false;
            with @ProcessCap as pc {{
                args := os_args(pc);
                if args.len() == 2 && args[0] == "alpha" && args[1] == "beta" {{
                    has_arg = true;
                }}
            }}
            ok_fs :~ false;
            with @FsCap as fc {{
                _ := fs_write("{}", "sovereign-m3", fc);
                if fs_exists("{}", fc) {{
                    txt := fs_read("{}", fc);
                    ok_fs = (txt == "sovereign-m3");
                }}
            }}
            out has_arg && ok_fs;
        }}
        "#,
        tmp_str, tmp_str, tmp_str
    );
    let tokens = tokenize(&src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = obselete::run_vm_with_args(&bc, &["alpha".into(), "beta".into()]).unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(res, VmValue::Bool(true));
}

#[test]
fn test_primordial_network_http_get_loopback_and_tears() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        // First connection: HTTP chunked response
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 512];
            let _ = stream.read(&mut buf);
            let resp = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
        }
        // Second connection: held open briefly for net_tcp_connect + tears()
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 64];
            let _ = stream.read(&mut buf);
        }
    });

    let src = format!(
        r#"
        apex :: () => tik {{
            ok_http :~ false;
            ok_leak :~ false;
            with @NetworkCap as nc {{
                body := http_get("http://127.0.0.1:{}/test", nc);
                ok_http = (body == "hello world");
                before_conn := tears();
                h := net_tcp_connect("127.0.0.1:{}", nc);
                during_conn := tears();
                _ := net_tcp_close(h, nc);
                after_close := tears();
                ok_leak = (during_conn == before_conn + 1) && (after_close == before_conn);
            }}
            out ok_http && ok_leak && tears() == 0;
        }}
        "#,
        port, port
    );
    let tokens = tokenize(&src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    let _ = srv.join();
    assert_eq!(res, VmValue::Bool(true));
}

#[test]
fn test_primordial_http_get_content_length_chunk_ext_and_404() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let handle = std::thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = [0u8; 1024];
            let n = stream.read(&mut req).unwrap();
            let req_str = String::from_utf8_lossy(&req[..n]);
            if req_str.starts_with("GET /cl ") {
                let body = "hello-content-length";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Custom: strip-me\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).unwrap();
            } else if req_str.starts_with("GET /chunked ") {
                let resp = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nchunk\r\n6;ext=1\r\n-ed-ok\r\n0\r\n\r\n";
                stream.write_all(resp.as_bytes()).unwrap();
            } else {
                let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot found";
                stream.write_all(resp.as_bytes()).unwrap();
            }
        }
    });

    let src = format!(
        r#"
        apex :: () => quant {{
            with @NetworkCap as net {{
                b1 := http_get(net, "http://{0}/cl");
                guard(b1 == "hello-content-length", "cl mismatch");
                b2 := http_get(net, "http://{0}/chunked");
                guard(b2 == "chunk-ed-ok", "chunked mismatch");
            }}
            out 0;
        }}
        "#,
        addr
    );
    let tokens = tokenize(&src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    let bc = compile_to_bytecode(&typed).unwrap();
    let res = run_vm(&bc).unwrap();
    assert_eq!(res, VmValue::Int(0));

    let err_src = format!(
        r#"
        apex :: () => strand {{
            with @NetworkCap as net {{
                out http_get(net, "http://{0}/missing");
            }}
            out "";
        }}
        "#,
        addr
    );
    let err_tokens = tokenize(&err_src).unwrap();
    let err_ast = parse(&err_tokens).unwrap();
    let err_typed = check(&err_ast).unwrap();
    let err_bc = compile_to_bytecode(&err_typed).unwrap();
    let err = run_vm(&err_bc).expect_err("HTTP 404 must return VmError");
    assert!(err.message.contains("404"), "got: {}", err.message);

    handle.join().unwrap();
}

