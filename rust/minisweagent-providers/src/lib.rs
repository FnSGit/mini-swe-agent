//! LLM provider implementations for the mini-SWE-agent runtime.

pub mod legacy;
pub mod stats;

#[cfg(feature = "deterministic")]
pub mod deterministic;
#[cfg(any(feature = "openai", feature = "anthropic"))]
pub mod provider;
#[cfg(feature = "sextant")]
pub mod sextant;
#[cfg(any(feature = "sextant", feature = "openai", feature = "anthropic"))]
pub mod stream;

#[cfg(feature = "deterministic")]
pub use deterministic::{DeterministicModel, DeterministicModelConfig};
pub use legacy::{
    Action, DEFAULT_OBSERVATION_TEMPLATE, actions_from_tool_calls, actions_to_value,
    bash_tool_spec, normalize_legacy_actions,
};
#[cfg(any(feature = "openai", feature = "anthropic"))]
pub use provider::{ModelPricing, ProviderModel, ProviderModelConfig, ProviderProtocol};
#[cfg(feature = "sextant")]
pub use sextant::{SextantModel, SextantModelConfig};
pub use stats::{ModelStats, SharedModelStats, shared_stats};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostTracking {
    Default,
    IgnoreErrors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkingLevel {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl ThinkingLevel {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Some(Self::Off),
            "minimal" => Some(Self::Minimal),
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" | "x-high" => Some(Self::Xhigh),
            "max" => Some(Self::Max),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub fn sextant_effort(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Minimal | Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High | Self::Xhigh | Self::Max => Some("high"),
        }
    }

    pub fn openai_effort(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Minimal => Some("minimal"),
            Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High | Self::Xhigh | Self::Max => Some("high"),
        }
    }

    pub fn anthropic_effort(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Minimal | Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High => Some("high"),
            Self::Xhigh => Some("xhigh"),
            Self::Max => Some("max"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Chat,
    Responses,
    Textbased,
    Deterministic,
}

pub fn model_kind_from_class(spec: &str) -> ModelKind {
    let lower = spec.to_ascii_lowercase();
    if lower.contains("deterministic") {
        ModelKind::Deterministic
    } else if lower.contains("textbased") {
        ModelKind::Textbased
    } else if lower.contains("response") {
        ModelKind::Responses
    } else {
        ModelKind::Chat
    }
}
