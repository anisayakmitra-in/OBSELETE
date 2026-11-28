use obselete::live::{LiveSession, LiveEvent};

#[test]
fn test_live_session_execution_and_time_travel() {
    let mut session = LiveSession::new();
    
    // 1. Execute variable definition & addition
    let ev1 = session.eval_input("fn main() -> i32 { return 20 + 22; }").expect("Live eval failed");
    match ev1 {
        LiveEvent::Result(val) => assert_eq!(val, "Int(42)"),
        other => panic!("expected LiveEvent::Result, got {:?}", other),
    }

    // 2. Timeline must have recorded the state
    assert_eq!(session.timeline_depth(), 1);

    // 3. Rewind time in the Live environment
    let rewind_res = session.rewind();
    assert!(rewind_res.is_ok());
    assert_eq!(session.timeline_depth(), 0);
}

#[test]
fn test_live_session_quantum_telemetry() {
    let mut session = LiveSession::new();
    
    // Evaluate quantum measurement function definition and verification
    let ev = session.eval_input("fn test_quantum(q: qubit) -> bool { return q_measure(q); }").expect("Quantum eval failed");
    match ev {
        LiveEvent::Result(val) => assert_eq!(val, "Bool(true)"),
        other => panic!("expected LiveEvent::Result, got {:?}", other),
    }
}
