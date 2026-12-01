use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowStep {
    pub name: String,
    pub entries: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowDocument {
    pub name: String,
    pub steps: Vec<FlowStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowError {
    pub message: String,
    pub line: usize,
}

impl FlowError {
    pub fn new(message: impl Into<String>, line: usize) -> Self {
        Self {
            message: message.into(),
            line,
        }
    }
}

pub fn parse_flow(src: &str) -> Result<FlowDocument, FlowError> {
    let mut flow_name = String::new();
    let mut steps = Vec::new();

    let mut current_step: Option<FlowStep> = None;
    let mut in_flow = false;

    for (line_idx, line) in src.lines().enumerate() {
        let line_num = line_idx + 1;
        let trimmed = line.trim();

        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }

        if trimmed.starts_with("flow ") {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() >= 2 {
                flow_name = parts[1].trim_end_matches('{').trim().to_string();
                in_flow = true;
                continue;
            } else {
                return Err(FlowError::new("Expected flow name", line_num));
            }
        }

        if trimmed.starts_with("step ") {
            if let Some(step) = current_step.take() {
                steps.push(step);
            }
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() >= 2 {
                let name = parts[1].trim_end_matches('{').trim().to_string();
                current_step = Some(FlowStep {
                    name,
                    entries: HashMap::new(),
                });
                continue;
            } else {
                return Err(FlowError::new("Expected step name", line_num));
            }
        }

        if trimmed == "}" {
            if let Some(step) = current_step.take() {
                steps.push(step);
            } else if in_flow {
                in_flow = false;
            }
            continue;
        }

        if let Some(ref mut step) = current_step
            && let Some((k, v)) = trimmed.split_once(':')
        {
            let key = k.trim().to_string();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            step.entries.insert(key, val);
            continue;
        }
    }

    if let Some(step) = current_step.take() {
        steps.push(step);
    }

    if flow_name.is_empty() {
        return Err(FlowError::new("No 'flow <name>' definition found", 1));
    }

    Ok(FlowDocument {
        name: flow_name,
        steps,
    })
}
