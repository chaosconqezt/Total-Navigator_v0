//! Настройки и кейбиндинги (serde + toml).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::command::Command;

/// Настройки приложения.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub sandbox: SandboxConfig,
    pub ui: UiConfig,
    pub keys: Vec<KeyBindingSpec>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            sandbox: SandboxConfig::default(),
            ui: UiConfig::default(),
            keys: default_bindings(),
        }
    }
}

/// Режим песочницы: до M11 включён по умолчанию.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SandboxConfig {
    pub enabled: bool,
    /// Корень песочницы; `None` — платформенный путь по умолчанию.
    pub root: Option<PathBuf>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            root: None,
        }
    }
}

/// Поведение интерфейса при старте.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    /// Каталог, который открывается в обеих панелях.
    pub start_path: Option<PathBuf>,
    /// `ru`, `en` или `None` для системной локали.
    pub locale: Option<String>,
    pub show_hidden: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            start_path: None,
            locale: None,
            show_hidden: true,
        }
    }
}

/// Привязка команды к клавишам (`["ctrl-t"]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBindingSpec {
    pub command: String,
    #[serde(default)]
    pub keys: Vec<String>,
}

/// Ошибка чтения или записи настроек.
#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Parse(toml::de::Error),
    Serialize(toml::ser::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "config I/O error: {error}"),
            Self::Parse(error) => write!(f, "config parse error: {error}"),
            Self::Serialize(error) => write!(f, "config serialize error: {error}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Parse(error) => Some(error),
            Self::Serialize(error) => Some(error),
        }
    }
}

impl From<std::io::Error> for ConfigError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<toml::de::Error> for ConfigError {
    fn from(error: toml::de::Error) -> Self {
        Self::Parse(error)
    }
}

impl From<toml::ser::Error> for ConfigError {
    fn from(error: toml::ser::Error) -> Self {
        Self::Serialize(error)
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        Ok(toml::from_str(text)?)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        let path = path.as_ref();
        let text = toml::to_string_pretty(self)?;
        let parent = path.parent().unwrap_or_else(|| Path::new(""));
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config.toml".to_string());
        // Пишем рядом и подменяем: падение посреди записи не должно оставить
        // пользователя без привязок и настроек.
        let temporary = parent.join(format!(".{name}.{}.tmp", std::process::id()));
        let written = (|| -> std::io::Result<()> {
            let mut file = std::fs::File::create(&temporary)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })();
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temporary);
            return Err(error.into());
        }
        if let Err(error) = std::fs::rename(&temporary, path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error.into());
        }
        Ok(())
    }

    /// Клавиши для команды; `None`, если привязки нет.
    pub fn keys_for(&self, command: Command) -> Option<Vec<String>> {
        self.keys
            .iter()
            .find(|binding| binding.command == command.id())
            .map(|binding| binding.keys.clone())
    }
}

/// Привязки по умолчанию: раскладка в духе Total Commander и встроенных
/// команд. Зеркалит реестр `docs/INDEX.md`; конфиг хранит отличия от него.
pub fn default_bindings() -> Vec<KeyBindingSpec> {
    let mut bindings = Vec::new();
    let mut bind = |command: Command, keys: &[&str]| {
        bindings.push(KeyBindingSpec {
            command: command.id().to_string(),
            keys: keys.iter().map(|key| (*key).to_string()).collect(),
        });
    };

    bind(Command::CursorUp, &["up"]);
    bind(Command::CursorDown, &["down"]);
    bind(Command::CursorFirst, &["home"]);
    bind(Command::CursorLast, &["end"]);
    bind(Command::CursorLeft, &["left"]);
    bind(Command::CursorRight, &["right"]);
    bind(Command::PageUp, &["pageup"]);
    bind(Command::PageDown, &["pagedown"]);
    bind(Command::ExtendUp, &["shift-up"]);
    bind(Command::ExtendDown, &["shift-down"]);
    bind(Command::ExtendPageUp, &["shift-pageup"]);
    bind(Command::ExtendPageDown, &["shift-pagedown"]);

    bind(Command::Activate, &["enter", "ctrl-pagedown"]);
    bind(Command::Leave, &["backspace", "ctrl-pageup"]);
    bind(Command::Refresh, &["ctrl-r"]);
    bind(Command::Back, &["alt-left"]);
    bind(Command::Forward, &["alt-right"]);
    bind(Command::SwitchPane, &["tab"]);
    bind(Command::DriveLeft, &["alt-f1"]);
    bind(Command::DriveRight, &["alt-f2"]);

    bind(Command::ToggleMark, &["insert"]);
    bind(Command::MarkAll, &["ctrl-a", "ctrl-+"]);
    bind(Command::ClearMarks, &["ctrl-shift-a", "ctrl--"]);
    bind(Command::InvertMarks, &["ctrl-i", "*"]);
    bind(Command::SelectSameExtension, &["alt-+"]);

    bind(Command::NewTab, &["ctrl-t"]);
    bind(Command::CloseTab, &["ctrl-w"]);
    bind(Command::NextTab, &["ctrl-tab"]);
    bind(Command::PreviousTab, &["ctrl-shift-tab"]);
    bind(Command::BranchView, &["alt-b"]);
    bind(Command::Thumbnails, &["ctrl-shift-f1"]);

    bind(Command::SortByName, &["ctrl-1", "ctrl-f3"]);
    // Числовые алиасы повторяют Total Commander и реестр `docs/INDEX.md`:
    // `Ctrl+2` — тип, `Ctrl+4` — размер.
    bind(Command::SortByKind, &["ctrl-2", "ctrl-f4"]);
    bind(Command::SortByModified, &["ctrl-3", "ctrl-f5"]);
    bind(Command::SortBySize, &["ctrl-4", "ctrl-f6"]);

    bind(Command::FocusFilter, &["ctrl-f"]);
    bind(Command::ToggleHidden, &["ctrl-h"]);

    bind(Command::Copy, &["f5"]);
    bind(Command::Move, &["f6"]);
    bind(Command::Delete, &["f8"]);
    bind(Command::Rename, &["f2", "shift-f6"]);
    bind(Command::MassRename, &["ctrl-m"]);
    bind(Command::CreateDir, &["f7"]);
    bind(Command::CreateFile, &["shift-f4"]);
    bind(Command::View, &["f3"]);
    bind(Command::Edit, &["f4"]);
    bind(Command::Properties, &["alt-enter"]);
    bind(Command::QuickView, &["ctrl-q"]);
    bind(Command::CalculateSize, &["space"]);
    bind(Command::CalculateAllSizes, &["alt-shift-enter"]);
    bind(Command::CommandPalette, &["ctrl-k"]);

    bind(Command::ShowShowcase, &["f12"]);
    bind(Command::CloseShowcase, &["escape"]);
    bind(Command::Quit, &["ctrl-shift-q", "alt-f4"]);

    bindings
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn default_bindings_do_not_share_a_key() {
        let mut owners: HashMap<String, String> = HashMap::new();
        for binding in default_bindings() {
            for key in binding.keys {
                if let Some(previous) = owners.insert(key.clone(), binding.command.clone()) {
                    panic!(
                        "клавиша {key} назначена и {previous}, и {}",
                        binding.command
                    );
                }
            }
        }
    }
}
