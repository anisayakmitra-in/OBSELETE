#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityKind {
    Network,
    Fs,
    Process,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapKind {
    Fs,
    Network,
    Process,
    Generic,
}

impl From<CapabilityKind> for CapKind {
    fn from(k: CapabilityKind) -> Self {
        match k {
            CapabilityKind::Fs => CapKind::Fs,
            CapabilityKind::Network => CapKind::Network,
            CapabilityKind::Process => CapKind::Process,
        }
    }
}

impl CapKind {
    pub fn from_type_name(name: &str) -> Self {
        let base = name.rsplit("::").next().unwrap_or(name);
        match base {
            "FsCap" => CapKind::Fs,
            "NetworkCap" => CapKind::Network,
            "ProcessCap" => CapKind::Process,
            _ => CapKind::Generic,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            CapKind::Fs => "FsCap",
            CapKind::Network => "NetworkCap",
            CapKind::Process => "ProcessCap",
            CapKind::Generic => "GenericCap",
        }
    }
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
    if name.starts_with("net_") || name.starts_with("http_") {
        Some(CapabilityKind::Network)
    } else if name.starts_with("fs_") {
        Some(CapabilityKind::Fs)
    } else if name.starts_with("process_") || name.starts_with("os_") {
        Some(CapabilityKind::Process)
    } else {
        None
    }
}
