use gpui_kit::SharedString;
use gpui_kit::component::IconName;

/// Top-level navigation sections exposed in the application sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Overview,
    Peers,
    Input,
    Network,
}

impl NavSection {
    pub const ALL: [Self; 4] = [Self::Overview, Self::Peers, Self::Input, Self::Network];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Peers => "Peers",
            Self::Input => "Input & Shortcuts",
            Self::Network => "Network & Security",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Overview => "Daemon status, local identity, and quick control actions.",
            Self::Peers => "Configure remote machines and manage SSH-style TOFU trust.",
            Self::Input => "Keyboard shortcuts, switch cooldown, and clipboard sync.",
            Self::Network => "TCP/UDP ports, heartbeat timers, and security policy.",
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            Self::Overview => IconName::LayoutDashboard,
            Self::Peers => IconName::User,
            Self::Input => IconName::Settings2,
            Self::Network => IconName::Globe,
        }
    }
}

/// Inline status or error banner shown above the active view content.
#[derive(Debug, Clone)]
pub enum Feedback {
    Info(SharedString),
    Error(SharedString),
}
