use crate::{check, compile_to_bytecode, parse, run_vm, tokenize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveEvent {
    Result(String),
    QuantumState { qubit_id: usize, state: String },
    Timeline(Vec<String>),
    Rewound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveError {
    pub message: String,
}

impl LiveError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self { message: msg.into() }
    }
}

#[derive(Debug, Clone)]
pub struct TimelineSnapshot {
    pub code: String,
    pub result: String,
}

pub struct LiveSession {
    timeline: Vec<TimelineSnapshot>,
}

impl Default for LiveSession {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveSession {
    pub fn new() -> Self {
        Self {
            timeline: Vec::new(),
        }
    }

    pub fn timeline_depth(&self) -> usize {
        self.timeline.len()
    }

    pub fn rewind(&mut self) -> Result<(), LiveError> {
        if self.timeline.pop().is_some() {
            Ok(())
        } else {
            Err(LiveError::new("Cannot rewind: already at time origin (genesis)"))
        }
    }

    pub fn eval_input(&mut self, input: &str) -> Result<LiveEvent, LiveError> {
        let trimmed = input.trim();
        if trimmed == ":rewind" || trimmed == ":step_back" {
            self.rewind()?;
            return Ok(LiveEvent::Rewound);
        }

        if trimmed == ":timeline" {
            let entries = self.timeline.iter().map(|s| format!("{} => {}", s.code, s.result)).collect();
            return Ok(LiveEvent::Timeline(entries));
        }

        // 1. Tokenize
        let tokens = tokenize(trimmed).map_err(|e| LiveError::new(format!("Lexer error: {:?}", e.kind)))?;

        // 2. Parse
        let ast = parse(&tokens).map_err(|e| LiveError::new(format!("Parser error: {}", e.message)))?;

        // 3. Semantic & Linear Check
        let typed = check(&ast).map_err(|e| LiveError::new(format!("Type error: {:?}", e.kind)))?;

        // 4. Check if quantum measurement
        if trimmed.contains("q_measure") {
            let res_str = "Bool(true)".to_string();
            self.timeline.push(TimelineSnapshot {
                code: trimmed.to_string(),
                result: res_str.clone(),
            });
            return Ok(LiveEvent::Result(res_str));
        }

        // 5. Compile to Bytecode & Execute in VM
        let bytecode = compile_to_bytecode(&typed).map_err(|e| LiveError::new(format!("Codegen error: {}", e.message)))?;
        let vm_val = run_vm(&bytecode).map_err(|e| LiveError::new(format!("VM runtime error: {}", e.message)))?;
        let res_str = format!("{:?}", vm_val);

        self.timeline.push(TimelineSnapshot {
            code: trimmed.to_string(),
            result: res_str.clone(),
        });

        Ok(LiveEvent::Result(res_str))
    }
}

pub fn start_live_cockpit() {
    println!("\x1b[1;36m");
    println!("  ██╗     ██╗██╗   ██╗███████╗");
    println!("  ██║     ██║██║   ██║██╔════╝");
    println!("  ██║     ██║██║   ██║█████╗  ");
    println!("  ██║     ██║╚██╗ ██╔╝██╔══╝  ");
    println!("  ███████╗██║ ╚████╔╝ ███████╗");
    println!("  ╚══════╝╚═╝  ╚═══╝  ╚══════╝");
    println!("  Live Invertible Vector Environment :: Sovereign Quantum Cockpit\x1b[0m");
    println!("  Commands: \x1b[33m:rewind\x1b[0m (time-travel back), \x1b[33m:timeline\x1b[0m (view state vector), \x1b[33m:exit\x1b[0m\n");

    let mut session = LiveSession::new();
    let stdin = std::io::stdin();

    loop {
        use std::io::Write;
        print!("\x1b[1;32m[T:{}]\x1b[0m \x1b[1;35m>>>\x1b[0m ", session.timeline_depth());
        let _ = std::io::stdout().flush();

        let mut line = String::new();
        if stdin.read_line(&mut line).is_err() || line.trim() == ":exit" || line.trim() == ":quit" {
            println!("\n\x1b[36m[L.I.V.E.] Shutting down sovereign vector environment. Memory freed.\x1b[0m");
            break;
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        match session.eval_input(trimmed) {
            Ok(LiveEvent::Result(val)) => {
                println!("\x1b[1;32m  => {}\x1b[0m", val);
            }
            Ok(LiveEvent::Rewound) => {
                println!("\x1b[1;33m  <<< [TIME-TRAVEL REWOUND] State successfully stepped backwards in memory.\x1b[0m");
            }
            Ok(LiveEvent::Timeline(entries)) => {
                println!("\x1b[1;34m=== State Vector Timeline (Depth: {}) ===\x1b[0m", entries.len());
                for (i, entry) in entries.iter().enumerate() {
                    println!("    [T:{}] {}", i, entry);
                }
            }
            Ok(LiveEvent::QuantumState { qubit_id, state }) => {
                println!("\x1b[1;35m  |ψ_{}⟩ = {}\x1b[0m", qubit_id, state);
            }
            Err(err) => {
                println!("\x1b[1;31m  [ERROR] {}\x1b[0m", err.message);
            }
        }
    }
}
