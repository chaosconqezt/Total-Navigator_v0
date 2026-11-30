//! Точка входа: аргументы, конфиг, локаль, тема и запуск GPUI Application.

use std::path::{Path, PathBuf};

use fm_core::config::Config;
use fm_ui::{StartOptions, TotalNavigator};
use gpui_kit::{AppContext as _, WindowOptions};

#[derive(Default)]
struct CliArgs {
    sandbox: Option<bool>,
    root: Option<PathBuf>,
    start: Option<PathBuf>,
    config: Option<PathBuf>,
}

impl CliArgs {
    fn parse<I>(args: I) -> Self
    where
        I: IntoIterator<Item = String>,
    {
        let mut cli = Self::default();
        let mut args = args.into_iter();

        while let Some(arg) = args.next() {
            let (flag, inline) = match arg.split_once('=') {
                Some((flag, value)) => (flag.to_string(), Some(value.to_string())),
                None => (arg, None),
            };
            let mut value = || inline.clone().or_else(|| args.next());

            match flag.as_str() {
                "--sandbox" => match value() {
                    Some(value) => match parse_bool(&value) {
                        Some(parsed) => cli.sandbox = Some(parsed),
                        None => eprintln!("invalid value for --sandbox: {value} (expected on/off)"),
                    },
                    None => eprintln!("--sandbox requires a value (on/off)"),
                },
                "--root" => cli.root = value().map(PathBuf::from),
                "--start" => cli.start = value().map(PathBuf::from),
                "--config" => cli.config = value().map(PathBuf::from),
                _ => {}
            }
        }

        cli
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" | "yes" => Some(true),
        "off" | "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// `%APPDATA%\TotalNavigator\config.toml` или `~/.config/total-navigator/config.toml`.
fn default_config_path() -> Option<PathBuf> {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("TotalNavigator")
                .join("config.toml"),
        );
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        return Some(
            PathBuf::from(xdg)
                .join("total-navigator")
                .join("config.toml"),
        );
    }
    std::env::var("HOME")
        .ok()
        .map(|home| PathBuf::from(home).join(".config/total-navigator/config.toml"))
}

/// Портативный режим: `config.toml` рядом с исполняемым файлом.
fn portable_config_path() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    portable_config_in(&dir)
}

/// `Some`, если в каталоге лежит файл `config.toml`.
fn portable_config_in(dir: &Path) -> Option<PathBuf> {
    let path = dir.join("config.toml");
    path.is_file().then_some(path)
}

fn load_config(cli: &CliArgs) -> Config {
    // Явный `--config` важнее портативного режима, портативный — важнее `%APPDATA%`.
    let path = cli
        .config
        .clone()
        .or_else(portable_config_path)
        .or_else(default_config_path);
    let Some(path) = path else {
        return Config::default();
    };
    if !path.exists() {
        return Config::default();
    }
    match Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("failed to read {}: {error}", path.display());
            Config::default()
        }
    }
}

fn main() {
    let cli = CliArgs::parse(std::env::args().skip(1));
    let config = load_config(&cli);

    let locale = config.ui.locale.clone();
    let sandbox_enabled = cli.sandbox.unwrap_or(config.sandbox.enabled);
    // В песочнице попап показывает только её корень, поэтому тома не нужны:
    // перечисление дисков до открытия окна может задеть отключённую сетевую шару.
    let drives = if sandbox_enabled {
        Vec::new()
    } else {
        fm_fs::drives()
    };

    let options = StartOptions {
        sandbox_root: cli
            .root
            .clone()
            .or_else(|| config.sandbox.root.clone())
            .unwrap_or_else(fm_fs::default_root),
        sandbox_enabled,
        start_path: cli.start.clone().or_else(|| config.ui.start_path.clone()),
        show_hidden: config.ui.show_hidden,
        drives,
        keys: config.keys.clone(),
    };
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            fm_ui::i18n::install();
            if let Some(locale) = locale.as_deref() {
                fm_ui::i18n::set_language(locale);
            }
            gpui_kit::init(cx);

            let options = options.clone();
            let result = gpui_kit::open_window(
                WindowOptions {
                    focus: true,
                    show: true,
                    ..WindowOptions::default()
                },
                cx,
                move |window, cx| {
                    window.set_window_title("Total Navigator");
                    if let Err(error) = fm_ui::theme::install(window, cx) {
                        eprintln!("failed to install the theme: {error}");
                    }
                    cx.new(|cx| TotalNavigator::new(window, cx, options.clone()))
                },
            );

            match result {
                // Окно должно оказаться на переднем плане сразу после старта,
                // а не только получить фокус ввода: на Windows создание окна
                // из консоли часто оставляет его позади терминала.
                Ok((window, _)) => {
                    let _ = window.update(cx, |_, window, _| window.activate_window());
                }
                Err(err) => eprintln!("failed to open Total Navigator window: {err}"),
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags_with_and_without_equals() {
        let cli = CliArgs::parse(
            [
                "--sandbox",
                "off",
                "--root=C:/tmp/sandbox",
                "--start",
                "C:/tmp",
            ]
            .into_iter()
            .map(str::to_string),
        );
        assert_eq!(cli.sandbox, Some(false));
        assert_eq!(cli.root, Some(PathBuf::from("C:/tmp/sandbox")));
        assert_eq!(cli.start, Some(PathBuf::from("C:/tmp")));
    }

    #[test]
    fn rejects_unknown_boolean_values() {
        assert_eq!(parse_bool("on"), Some(true));
        assert_eq!(parse_bool("OFF"), Some(false));
        assert_eq!(parse_bool("maybe"), None);
    }

    #[test]
    fn portable_config_is_a_file_next_to_the_executable() {
        let dir = std::env::temp_dir().join(format!("tn-portable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert_eq!(portable_config_in(&dir), None);

        std::fs::create_dir(dir.join("config.toml")).unwrap();
        assert_eq!(portable_config_in(&dir), None, "directory is not a config");

        std::fs::remove_dir(dir.join("config.toml")).unwrap();
        std::fs::write(dir.join("config.toml"), "[ui]\n").unwrap();
        assert_eq!(portable_config_in(&dir), Some(dir.join("config.toml")));

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
