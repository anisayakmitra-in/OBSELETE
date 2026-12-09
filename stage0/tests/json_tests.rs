use obselete::json::{parse_json, JsonValue};
use std::collections::BTreeMap;

#[test]
fn json_roundtrip_primitives_arrays_objects_and_escapes() {
    let mut inner = BTreeMap::new();
    inner.insert("escaped".into(), JsonValue::Str("a\"b\\c\nd\te\rf".into()));
    inner.insert("unicode".into(), JsonValue::Str("Ω🚀".into()));
    inner.insert("flag".into(), JsonValue::Bool(true));

    let mut root = BTreeMap::new();
    root.insert("null_val".into(), JsonValue::Null);
    root.insert("neg_int".into(), JsonValue::Int(-9007199254740993));
    root.insert("float_val".into(), JsonValue::Float(3.5));
    root.insert(
        "arr".into(),
        JsonValue::Array(vec![
            JsonValue::Int(1),
            JsonValue::Bool(false),
            JsonValue::Object(inner),
        ]),
    );

    let val = JsonValue::Object(root);
    let compact = val.to_compact_string();
    let pretty = val.to_pretty_string();

    assert_eq!(parse_json(&compact).expect("parse compact"), val);
    assert_eq!(parse_json(&pretty).expect("parse pretty"), val);

    // Surrogate pair decoding (\uD83D\uDE80 == 🚀)
    let emoji = parse_json(r#""\uD83D\uDE80""#).expect("parse surrogate pair");
    assert_eq!(emoji.as_str(), Some("🚀"));

    // Reject malformed inputs cleanly without panicking
    for bad in ["", "{", "[1,]", "{\"a\":}", "\"unterminated", "01", "true false"] {
        assert!(parse_json(bad).is_err(), "expected error for {:?}", bad);
    }
}

#[test]
fn json_enforces_max_nesting_depth_256() {
    // Exactly 256 nested arrays succeeds
    let arr_256 = format!("{}{}", "[".repeat(256), "]".repeat(256));
    assert!(
        parse_json(&arr_256).is_ok(),
        "depth 256 arrays should succeed"
    );

    // 257 nested arrays exceeds MAX_DEPTH (256)
    let arr_257 = format!("{}{}", "[".repeat(257), "]".repeat(257));
    let err_arr = parse_json(&arr_257).expect_err("depth 257 arrays must fail");
    assert!(
        err_arr.message.contains("maximum JSON nesting depth exceeded"),
        "unexpected error: {}",
        err_arr
    );

    // Exactly 256 nested objects (255 wrappers + inner `{}`) succeeds
    let obj_256 = format!("{}{{}}{}", "{\"a\":".repeat(255), "}".repeat(255));
    assert!(
        parse_json(&obj_256).is_ok(),
        "depth 256 objects should succeed"
    );

    // 257 nested objects fails
    let obj_257 = format!("{}{{}}{}", "{\"a\":".repeat(256), "}".repeat(256));
    let err_obj = parse_json(&obj_257).expect_err("depth 257 objects must fail");
    assert!(
        err_obj.message.contains("maximum JSON nesting depth exceeded"),
        "unexpected error: {}",
        err_obj
    );

    // Mixed array/object nesting at depth 257 fails
    let mixed_257 = format!("{}[]{}", "[{\"k\":".repeat(128), "}]".repeat(128));
    assert!(
        parse_json(&mixed_257).is_err(),
        "mixed depth 257 must fail"
    );

    // Sibling depth-256 arrays verify depth counter resets properly on close
    let sibling_255 = format!("{}{}", "[".repeat(255), "]".repeat(255));
    let siblings = format!("[{},{}]", sibling_255, sibling_255);
    assert!(
        parse_json(&siblings).is_ok(),
        "sibling depth-256 arrays should succeed"
    );
}

#[test]
fn json_rejects_unpaired_utf16_surrogates_and_accepts_valid_pairs() {
    // Valid surrogate pair bounds (U+10000 and U+10FFFF)
    let min_pair = parse_json(r#""\uD800\uDC00""#).expect("parse U+10000 surrogate pair");
    assert_eq!(min_pair.as_str(), Some("\u{10000}"));
    let max_pair = parse_json(r#""\uDBFF\uDFFF""#).expect("parse U+10FFFF surrogate pair");
    assert_eq!(max_pair.as_str(), Some("\u{10FFFF}"));

    // Unpaired high/low surrogates in values and object keys must error cleanly
    for bad in [
        r#""\uD800""#,
        r#""\uDBFF""#,
        r#""\uD800a""#,
        r#""\uD800\n""#,
        r#""\uD800\uD800""#,
        r#""\uD800\u0041""#,
        r#""\uDC00""#,
        r#""\uDFFF""#,
        r#""\uDC00\uD800""#,
        r#"{"\uD800":1}"#,
        r#"{"\uDC00":1}"#,
    ] {
        assert!(
            parse_json(bad).is_err(),
            "expected surrogate error for {}",
            bad
        );
    }
}

#[test]
fn json_bom_free_and_utf8_edge_cases() {
    // Top-level UTF-8 BOM is rejected cleanly without panicking
    assert!(parse_json("\u{FEFF}{}").is_err());
    assert!(parse_json("\u{FEFF}123").is_err());

    // Multi-byte UTF-8 (2-byte, 3-byte, 4-byte) and U+FEFF inside strings/keys round-trip BOM-free
    let mut obj = BTreeMap::new();
    obj.insert("k_é_中_🚀".into(), JsonValue::Str("\u{FEFF}aé€中🚀𐍈".into()));
    obj.insert("ctrl_escaped".into(), JsonValue::Str("\u{0000}\u{001F}".into()));
    let val = JsonValue::Object(obj);

    let compact = val.to_compact_string();
    let pretty = val.to_pretty_string();
    assert!(!compact.starts_with('\u{FEFF}'));
    assert!(!pretty.starts_with('\u{FEFF}'));
    assert!(!compact.as_bytes().starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(!pretty.as_bytes().starts_with(&[0xEF, 0xBB, 0xBF]));
    assert_eq!(parse_json(&compact).expect("roundtrip compact utf8"), val);
    assert_eq!(parse_json(&pretty).expect("roundtrip pretty utf8"), val);

    // Non-ASCII whitespace, unescaped control chars, and UTF-8 error paths fail without panicking
    for bad in [
        "\u{00A0}1",
        "\u{200B}null",
        "\"a\x00b\"",
        "\"a\nb\"",
        "\"a\tb\"",
        "\"a\x1Fb\"",
        "\"\\é\"",
        "\"é\" trailing",
    ] {
        assert!(
            parse_json(bad).is_err(),
            "expected UTF-8/control-char error for {:?}",
            bad
        );
    }
}
