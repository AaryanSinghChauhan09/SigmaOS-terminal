//! SigmaOS-terminal - SigmaOS Component
//!
//! Critical system infrastructure component for SigmaOS,
//! SigmaOS-native component

pub use anyhow::Result;
use log::{error, info};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Component configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub enabled: bool,
    pub debug: bool,
    pub log_level: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            debug: false,
            log_level: "info".to_string(),
        }
    }
}

/// Component main trait
pub trait Component {
    fn name(&self) -> &str;
    fn version(&self) -> &str;
    fn initialize(&mut self) -> Result<()>;
    fn start(&mut self) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
    fn status(&self) -> ComponentStatus;
}

/// Component status
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComponentStatus {
    Running,
    Stopped,
    Error(String),
    Initializing,
}

/// Main component implementation
pub struct Terminal {
    config: Config,
    status: ComponentStatus,
}

#[allow(non_camel_case_types)]
pub type terminal = Terminal;

impl Terminal {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            status: ComponentStatus::Stopped,
        }
    }

    pub fn from_config_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(Self::new(config))
    }
}

impl Component for Terminal {
    fn name(&self) -> &str {
        "SigmaOS-terminal"
    }

    fn version(&self) -> &str {
        "0.1.0"
    }

    fn initialize(&mut self) -> Result<()> {
        info!("Initializing SigmaOS-terminal");
        self.status = ComponentStatus::Initializing;

        // Initialize logging
        if self.config.debug {
            let _ = env_logger::Builder::from_env(
                env_logger::Env::default().default_filter_or("debug"),
            )
            .try_init();
        } else {
            let _ = env_logger::Builder::from_env(
                env_logger::Env::default().default_filter_or(&self.config.log_level),
            )
            .try_init();
        }

        info!("Component configuration: {:?}", self.config);
        self.status = ComponentStatus::Stopped;
        Ok(())
    }

    fn start(&mut self) -> Result<()> {
        info!("Starting SigmaOS-terminal");
        self.status = ComponentStatus::Running;
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        info!("Stopping SigmaOS-terminal");
        self.status = ComponentStatus::Stopped;
        Ok(())
    }

    fn status(&self) -> ComponentStatus {
        self.status.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_component_creation() {
        let config = Config::default();
        let component = terminal::new(config);
        assert_eq!(component.name(), "SigmaOS-terminal");
        assert_eq!(component.version(), "0.1.0");
    }

    #[test]
    fn test_initialization() {
        let mut component = terminal::new(Config::default());
        component.initialize().unwrap();
        assert!(matches!(component.status(), ComponentStatus::Stopped));
    }

    #[test]
    fn test_start_stop() {
        let mut component = terminal::new(Config::default());
        component.initialize().unwrap();
        component.start().unwrap();
        assert!(matches!(component.status(), ComponentStatus::Running));
        component.stop().unwrap();
        assert!(matches!(component.status(), ComponentStatus::Stopped));
    }
}

pub mod pty;
pub mod renderer;

/// Terminal color (RGB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const WHITE: Color = Color {
        r: 255,
        g: 255,
        b: 255,
    };
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0 };
}

/// Terminal subsystem errors.
#[derive(Debug)]
pub enum TermError {
    Pty(String),
}

impl std::fmt::Display for TermError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pty(m) => write!(f, "pty error: {m}"),
        }
    }
}

impl std::error::Error for TermError {}
