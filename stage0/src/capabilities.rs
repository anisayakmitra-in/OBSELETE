#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityKind {
    Network,
    Fs,
    Process,
}

impl CapabilityKind {
    pub fn required_type_name(&self) -> &'static str {
        match self {
            CapabilityKind::Network => "NetworkCap",
            CapabilityKind::Fs => "FsCap",
            CapabilityKind::Process => "ProcessCap",
        }
    }
}

pub fn is_io_operation(name: &str) -> Option<CapabilityKind> {
    if name.starts_with("net_") {
        Some(CapabilityKind::Network)
    } else if name.starts_with("fs_") {
        Some(CapabilityKind::Fs)
    } else if name.starts_with("process_") {
        Some(CapabilityKind::Process)
    } else {
        None
    }
}
