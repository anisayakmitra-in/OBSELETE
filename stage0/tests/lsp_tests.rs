use obselete::fmt::format_source;
use obselete::json::{parse_json, JsonValue};
use obselete::lsp::{path_to_uri, read_lsp_frame, write_lsp_frame, LspServer};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, Cursor, Write};
use std::process::{Command, Stdio};

fn rpc_req(id: i64, method: &str, params: JsonValue) -> String {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), JsonValue::Str("2.0".into()));
    obj.insert("id".into(), JsonValue::Int(id));
    obj.insert("method".into(), JsonValue::Str(method.into()));
    obj.insert("params".into(), params);
    JsonValue::Object(obj).to_compact_string()
}

fn rpc_notify(method: &str, params: JsonValue) -> String {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), JsonValue::Str("2.0".into()));
    obj.insert("method".into(), JsonValue::Str(method.into()));
    obj.insert("params".into(), params);
    JsonValue::Object(obj).to_compact_string()
}

fn did_open_params(uri: &str, text: &str) -> JsonValue {
    let mut td = BTreeMap::new();
    td.insert("uri".into(), JsonValue::Str(uri.into()));
    td.insert("languageId".into(), JsonValue::Str("obselete".into()));
    td.insert("version".into(), JsonValue::Int(1));
    td.insert("text".into(), JsonValue::Str(text.into()));
    let mut p = BTreeMap::new();
    p.insert("textDocument".into(), JsonValue::Object(td));
    JsonValue::Object(p)
}

fn did_change_params(uri: &str, version: i64, text: &str) -> JsonValue {
    let mut td = BTreeMap::new();
    td.insert("uri".into(), JsonValue::Str(uri.into()));
    td.insert("version".into(), JsonValue::Int(version));
    let mut ch = BTreeMap::new();
    ch.insert("text".into(), JsonValue::Str(text.into()));
    let mut p = BTreeMap::new();
    p.insert("textDocument".into(), JsonValue::Object(td));
    p.insert(
        "contentChanges".into(),
        JsonValue::Array(vec![JsonValue::Object(ch)]),
    );
    JsonValue::Object(p)
}

fn pos_params(uri: &str, line: i64, character: i64) -> JsonValue {
    let mut td = BTreeMap::new();
    td.insert("uri".into(), JsonValue::Str(uri.into()));
    let mut pos = BTreeMap::new();
    pos.insert("line".into(), JsonValue::Int(line));
    pos.insert("character".into(), JsonValue::Int(character));
    let mut p = BTreeMap::new();
    p.insert("textDocument".into(), JsonValue::Object(td));
    p.insert("position".into(), JsonValue::Object(pos));
    JsonValue::Object(p)
}

#[test]
fn lsp_framing_roundtrip_and_utf8_content_length() {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), JsonValue::Str("2.0".into()));
    obj.insert("method".into(), JsonValue::Str("test/utf8".into()));
    obj.insert("msg".into(), JsonValue::Str("héllo 世界 🚀".into()));
    let json = JsonValue::Object(obj);

    let mut wire = Vec::new();
    write_lsp_frame(&mut wire, &json).expect("write frame");

    let mut reader = BufReader::new(Cursor::new(wire));
    let frame = read_lsp_frame(&mut reader)
        .expect("read frame")
        .expect("non-eof");
    let decoded = parse_json(&frame).expect("valid json");
    assert_eq!(
        decoded.get("msg").and_then(|v| v.as_str()),
        Some("héllo 世界 🚀")
    );
    assert!(read_lsp_frame(&mut reader).expect("eof").is_none());
}

#[test]
fn lsp_initialize_lifecycle_and_early_exit() {
    let mut srv = LspServer::new();
    let (resp, exit) = srv.handle_raw_message(&rpc_req(1, "initialize", JsonValue::Null));
    assert!(exit.is_none());
    let caps = resp[0].get("result").unwrap().get("capabilities").unwrap();
    assert_eq!(caps.get("textDocumentSync").and_then(|v| v.as_i64()), Some(1));
    assert_eq!(caps.get("hoverProvider").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(caps.get("definitionProvider").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(caps.get("documentSymbolProvider").and_then(|v| v.as_bool()), Some(true));
    assert!(caps.get("completionProvider").is_some());
    assert_eq!(caps.get("documentFormattingProvider").and_then(|v| v.as_bool()), Some(true));

    let (shut_resp, exit2) = srv.handle_raw_message(&rpc_req(2, "shutdown", JsonValue::Null));
    assert!(exit2.is_none());
    assert_eq!(shut_resp[0].get("result"), Some(&JsonValue::Null));

    // Early exit without prior shutdown must also return Some(0)
    let mut srv_early = LspServer::new();
    srv_early.handle_raw_message(&rpc_req(1, "initialize", JsonValue::Null));
    let (_, early_code) = srv_early.handle_raw_message(&rpc_notify("exit", JsonValue::Null));
    assert_eq!(early_code, Some(0));

    // Real subprocess early exit test
    let cork = env!("CARGO_BIN_EXE_cork");
    let mut child = Command::new(cork)
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn cork lsp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        let exit_msg = rpc_notify("exit", JsonValue::Null);
        write!(stdin, "Content-Length: {}\r\n\r\n{}", exit_msg.len(), exit_msg).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn lsp_malformed_json_and_unknown_method_recovery() {
    let mut srv = LspServer::new();
    let (bad_resp, exit) = srv.handle_raw_message("{bad_json!");
    assert!(exit.is_none());
    assert_eq!(
        bad_resp[0]
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(|c| c.as_i64()),
        Some(-32700)
    );

    let (unk_resp, exit2) =
        srv.handle_raw_message(&rpc_req(9, "obselete/nonexistentMethod", JsonValue::Null));
    assert!(exit2.is_none());
    assert_eq!(
        unk_resp[0]
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(|c| c.as_i64()),
        Some(-32601)
    );
}

#[test]
fn lsp_diagnostics_didopen_and_didchange_clear() {
    let mut srv = LspServer::new();
    let uri = "file:///C:/tmp/diag_test.obs";
    let (msgs, _) = srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(uri, "apex :: () => quant {\n    out missing_var;\n}\n"),
    ));
    assert_eq!(msgs.len(), 1);
    let diags = msgs[0]
        .get("params")
        .unwrap()
        .get("diagnostics")
        .unwrap()
        .as_array()
        .unwrap();
    assert!(!diags.is_empty());
    let code = diags[0].get("code").and_then(|v| v.as_str()).unwrap();
    assert!(code.starts_with("OBS-E"));

    let (clear_msgs, _) = srv.handle_raw_message(&rpc_notify(
        "textDocument/didChange",
        did_change_params(uri, 2, "apex :: () => quant {\n    out 42;\n}\n"),
    ));
    let clear_diags = clear_msgs[0]
        .get("params")
        .unwrap()
        .get("diagnostics")
        .unwrap()
        .as_array()
        .unwrap();
    assert!(clear_diags.is_empty(), "expected cleared diagnostics, got {:?}", clear_diags);
}

#[test]
fn lsp_hover_doc_and_linear_cap_and_oob() {
    let mut srv = LspServer::new();
    let uri = "file:///C:/tmp/hover_cap.obs";
    let src = "/// Consumes an @FsCap token safely.\nconsume_fs :: (cap: @FsCap) => quant {\n    out cap >> scrub;\n}\n";
    srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(uri, src),
    ));

    let (h1, _) = srv.handle_raw_message(&rpc_req(2, "textDocument/hover", pos_params(uri, 1, 3)));
    let val1 = h1[0]
        .get("result")
        .unwrap()
        .get("contents")
        .unwrap()
        .get("value")
        .and_then(|v| v.as_str())
        .unwrap();
    assert!(val1.contains("Consumes an @FsCap token safely"));

    let (h2, _) = srv.handle_raw_message(&rpc_req(3, "textDocument/hover", pos_params(uri, 1, 16)));
    let val2 = h2[0]
        .get("result")
        .unwrap()
        .get("contents")
        .unwrap()
        .get("value")
        .and_then(|v| v.as_str())
        .unwrap();
    assert!(val2.contains("FsCap"));

    let (oob, _) = srv.handle_raw_message(&rpc_req(4, "textDocument/hover", pos_params(uri, 999, 999)));
    assert_eq!(oob[0].get("result"), Some(&JsonValue::Null));
}

#[test]
fn lsp_definition_same_file_cross_file_and_decl_null() {
    let tmp = std::env::temp_dir().join(format!("obselete_lsp_def_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let lib_path = tmp.join("lib.obs");
    let main_path = tmp.join("main.obs");
    let lib_src = "exported_fn :: (x: quant) => quant {\n    out x * 2;\n}\n";
    let main_src = "use \"./lib.obs\";\n\nadd_vals :: (a: quant) => quant {\n    out a;\n}\n\napex :: () => quant {\n    out add_vals(lib::exported_fn(21));\n}\n";
    fs::write(&lib_path, lib_src).unwrap();
    fs::write(&main_path, main_src).unwrap();

    let lib_uri = path_to_uri(&lib_path);
    let main_uri = path_to_uri(&main_path);

    let mut srv = LspServer::new();
    srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(&lib_uri, lib_src),
    ));
    srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(&main_uri, main_src),
    ));

    // Declaration site `(line 2, char 0)` -> `add_vals` decl -> MUST return null
    let (decl_res, _) = srv.handle_raw_message(&rpc_req(
        1,
        "textDocument/definition",
        pos_params(&main_uri, 2, 0),
    ));
    assert_eq!(decl_res[0].get("result"), Some(&JsonValue::Null));

    // Same-file call reference `add_vals` at line 7 char 9
    let (same_res, _) = srv.handle_raw_message(&rpc_req(
        2,
        "textDocument/definition",
        pos_params(&main_uri, 7, 9),
    ));
    let same_uri = same_res[0]
        .get("result")
        .unwrap()
        .get("uri")
        .and_then(|v| v.as_str())
        .unwrap();
    assert!(same_uri.contains("main.obs"), "got {}", same_uri);

    // Cross-file call reference `lib::exported_fn` at line 7 char 23
    let (cross_res, _) = srv.handle_raw_message(&rpc_req(
        3,
        "textDocument/definition",
        pos_params(&main_uri, 7, 23),
    ));
    let cross_uri = cross_res[0]
        .get("result")
        .unwrap()
        .get("uri")
        .and_then(|v| v.as_str())
        .unwrap();
    assert!(cross_uri.contains("lib.obs"), "got {}", cross_uri);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn lsp_completion_document_symbol_and_formatting_parity() {
    let mut srv = LspServer::new();
    let uri = "file:///C:/tmp/comp_fmt.obs";
    let src = "helper::(x:quant)=>quant{\nout x+1;\n}\napex::()=>quant{\nout helper(41);\n}\n";
    srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(uri, src),
    ));

    let (comp, _) = srv.handle_raw_message(&rpc_req(
        1,
        "textDocument/completion",
        pos_params(uri, 4, 4),
    ));
    let comp_arr = comp[0].get("result").unwrap().as_array().unwrap();
    assert!(comp_arr.len() >= 3);

    let mut td = BTreeMap::new();
    td.insert("uri".into(), JsonValue::Str(uri.into()));
    let mut ds_p = BTreeMap::new();
    ds_p.insert("textDocument".into(), JsonValue::Object(td.clone()));
    let (ds, _) = srv.handle_raw_message(&rpc_req(
        2,
        "textDocument/documentSymbol",
        JsonValue::Object(ds_p),
    ));
    let ds_arr = ds[0].get("result").unwrap().as_array().unwrap();
    assert_eq!(ds_arr.len(), 2);

    let mut fmt_p = BTreeMap::new();
    fmt_p.insert("textDocument".into(), JsonValue::Object(td));
    let (fmt_r, _) = srv.handle_raw_message(&rpc_req(
        3,
        "textDocument/formatting",
        JsonValue::Object(fmt_p),
    ));
    let edits = fmt_r[0].get("result").unwrap().as_array().unwrap();
    assert_eq!(edits.len(), 1);
    let new_text = edits[0].get("newText").and_then(|v| v.as_str()).unwrap();
    let cli_formatted = format_source(src).unwrap();
    assert_eq!(new_text, cli_formatted);
}

#[test]
fn t5_lsp_01_utf16_diagnostics_and_definition_with_surrogate_pair() {
    let mut srv = LspServer::new();
    let uri = "file:///C:/tmp/t5_utf16.obs";
    // Line 0: `fn`? No, single-line: `apex :: () => quant { s := "🚀"; val := 42; out val; }`
    let src = "apex :: () => quant { s := \"🚀\"; val := 42; out val; }\n";
    let (open_msgs, _) = srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(uri, src),
    ));
    let diags = open_msgs[0]
        .get("params")
        .unwrap()
        .get("diagnostics")
        .unwrap()
        .as_array()
        .unwrap();
    let unused_s = diags
        .iter()
        .find(|d| d.get("code").and_then(|v| v.as_str()) == Some("OBS-W0002"))
        .expect("expected OBS-W0002 diagnostic for unused 's'");
    let expected_s_start: usize = src[..src.find("s := ").unwrap()]
        .chars()
        .map(char::len_utf16)
        .sum();
    assert_eq!(
        unused_s.get("range").unwrap().get("start").unwrap().get("character").and_then(|v| v.as_i64()),
        Some(expected_s_start as i64)
    );

    let val_use_utf16: usize = src[..src.rfind("val").unwrap()]
        .chars()
        .map(char::len_utf16)
        .sum();
    let val_def_utf16: usize = src[..src.find("val := ").unwrap()]
        .chars()
        .map(char::len_utf16)
        .sum();
    let (def_msgs, _) = srv.handle_raw_message(&rpc_req(
        1,
        "textDocument/definition",
        pos_params(uri, 0, val_use_utf16 as i64),
    ));
    let def_res = def_msgs[0].get("result").unwrap();
    assert_eq!(
        def_res.get("range").unwrap().get("start").unwrap().get("character").and_then(|v| v.as_i64()),
        Some(val_def_utf16 as i64),
        "UTF-16 definition column mismatch: {:?}",
        def_res
    );
}

#[test]
fn t5_lsp_02_nested_shadowing_if_match_closure_and_actor_hover_def() {
    let mut srv = LspServer::new();
    let uri = "file:///C:/tmp/t5_scope.obs";
    let src = concat!(
        "actor BoxA {\n",                   // 0
        "    msg run() {\n",               // 1
        "        x := 1;\n",               // 2
        "        if true {\n",             // 3
        "            x := 2;\n",           // 4
        "            y := x;\n",           // 5 -> def on x must point to line 4
        "        }\n",                     // 6
        "        r := match Option::Some(1) {\n", // 7
        "            Option::Some(v) => v,\n",    // 8 -> hover/def on v use, null on binder
        "            Option::None => 0,\n",       // 9
        "        };\n",                    // 10
        "        f := |p: quant| => quant { out p + r; };\n", // 11 -> hover/def on p use
        "    }\n",                         // 12
        "}\n"                              // 13
    );
    srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(uri, src),
    ));

    // Inner shadowing definition on `x` at line 5 col 17 (`y := x;`) -> line 4
    let (def_shadow, _) = srv.handle_raw_message(&rpc_req(1, "textDocument/definition", pos_params(uri, 5, 17)));
    assert_eq!(
        def_shadow[0].get("result").unwrap().get("range").unwrap().get("start").unwrap().get("line").and_then(|v| v.as_i64()),
        Some(4)
    );

    // Definition on match arm binder `v` itself (line 8 col 25) -> null
    let (def_binder_self, _) = srv.handle_raw_message(&rpc_req(2, "textDocument/definition", pos_params(uri, 8, 25)));
    assert!(matches!(def_binder_self[0].get("result"), Some(JsonValue::Null)));

    // Definition on match arm body `v` use (line 8 col 31) -> line 8 col 25
    let (def_binder_use, _) = srv.handle_raw_message(&rpc_req(3, "textDocument/definition", pos_params(uri, 8, 31)));
    assert_eq!(
        def_binder_use[0].get("result").unwrap().get("range").unwrap().get("start").unwrap().get("character").and_then(|v| v.as_i64()),
        Some(25)
    );

    // Hover on match arm `v` use and closure param `p` use
    let (hov_v, _) = srv.handle_raw_message(&rpc_req(4, "textDocument/hover", pos_params(uri, 8, 31)));
    let hov_v_txt = hov_v[0].get("result").unwrap().get("contents").unwrap().get("value").and_then(|v| v.as_str()).unwrap();
    assert!(hov_v_txt.contains("v"), "got {}", hov_v_txt);

    let (hov_p, _) = srv.handle_raw_message(&rpc_req(5, "textDocument/hover", pos_params(uri, 11, 40)));
    let hov_p_txt = hov_p[0].get("result").unwrap().get("contents").unwrap().get("value").and_then(|v| v.as_str()).unwrap();
    assert!(hov_p_txt.contains("p: quant"), "got {}", hov_p_txt);
}

#[test]
fn t5_lsp_03_unsaved_dot_and_dotdot_overlay_navigation() {
    let mut srv = LspServer::new();
    let lib_uri = if cfg!(windows) {
        "file:///C:/nonexistent_lsp_t5/unsaved_lib.obs"
    } else {
        "file:///nonexistent_lsp_t5/unsaved_lib.obs"
    };
    let sub_uri = if cfg!(windows) {
        "file:///C:/nonexistent_lsp_t5/sub/main2.obs"
    } else {
        "file:///nonexistent_lsp_t5/sub/main2.obs"
    };
    srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(lib_uri, "helper :: () => quant {\n    out 42;\n}\n"),
    ));
    let (sub_open, _) = srv.handle_raw_message(&rpc_notify(
        "textDocument/didOpen",
        did_open_params(
            sub_uri,
            "use \"../unsaved_lib.obs\";\napex :: () => quant {\n    out unsaved_lib::helper();\n}\n",
        ),
    ));
    let diags = sub_open[0]
        .get("params")
        .unwrap()
        .get("diagnostics")
        .unwrap()
        .as_array()
        .unwrap();
    assert!(diags.is_empty(), "expected 0 diagnostics on ../ overlay, got {:?}", diags);
}

