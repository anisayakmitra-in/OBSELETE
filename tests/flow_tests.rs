use obselete::flow::{parse_flow, FlowDocument};

#[test]
fn test_parse_simple_flow_file() {
    let src = r#"
        flow release {
            step test {
                verify: "all"
            }
            step compile {
                target: "non"
                target: "nox"
            }
        }
    "#;

    let doc: FlowDocument = parse_flow(src).expect("Failed to parse .flow file");
    assert_eq!(doc.name, "release");
    assert_eq!(doc.steps.len(), 2);
    assert_eq!(doc.steps[0].name, "test");
    assert_eq!(doc.steps[0].entries.get("verify").map(|v| v.as_str()), Some("all"));
    assert_eq!(doc.steps[1].name, "compile");
}
