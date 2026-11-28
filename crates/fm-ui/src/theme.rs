//! Дизайн-токены: плотность, роли выделения и установка темы.
//!
//! Единственное место в UI-крейте, где задаются физические размеры. Вьюхи
//! читают значения отсюда и из `cx.theme()`, но не вызывают `px(...)` сами.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, Rems, Window, rems};

/// Высота строки списка файлов: плотная, но читаемая.
pub fn row_height() -> Rems {
    rems(1.7)
}

/// Высота верхней панели, заголовка панели и статусной строки.
pub fn bar_height() -> Rems {
    rems(2.0)
}

/// Высота строки заголовков колонок.
pub fn column_header_height() -> Rems {
    rems(1.6)
}

/// Ширина колонки размера файла.
pub fn size_column() -> Rems {
    rems(7.0)
}

/// Ширина колонки номера строки в просмотрщике.
pub fn line_number_width() -> Rems {
    rems(5.0)
}

/// Ширина колонки даты изменения.
pub fn modified_column() -> Rems {
    rems(11.0)
}

/// Ширина колонки маркера сравнения панелей.
pub fn compare_marker_column() -> Rems {
    rems(1.0)
}

/// Одна ширина для всех кнопок приложения.
pub fn button_width() -> Rems {
    rems(6.0)
}

/// Ширина поля быстрого фильтра.
pub fn filter_width() -> Rems {
    rems(18.0)
}

/// Устанавливает системную тему. Размер шрифта не переопределяем: интерфейс
/// использует системный, все тексты — одного размера.
pub fn install(window: &mut Window, cx: &mut App) {
    let mode = ThemeMode::from(window.appearance());
    Theme::change(mode, None, cx);
}

/// Фон выделенной строки.
pub fn selection_background(theme: &Theme) -> Hsla {
    theme.primary.opacity(0.18)
}

/// Текст выделенной строки.
pub fn selection_foreground(theme: &Theme) -> Hsla {
    theme.foreground
}

/// Фон строки под курсором; неактивная панель приглушена.
pub fn cursor_background(theme: &Theme, active: bool) -> Hsla {
    if active {
        theme.primary.opacity(0.18)
    } else {
        theme.muted
    }
}

/// Текст строки под курсором.
pub fn cursor_foreground(theme: &Theme, _active: bool) -> Hsla {
    theme.foreground
}

/// Фон отмеченной строки, которая не под курсором.
pub fn marked_background(theme: &Theme) -> Hsla {
    theme.accent
}

/// Текст отмеченной строки.
pub fn marked_foreground(theme: &Theme) -> Hsla {
    theme.accent_foreground
}

/// Иконка каталога.
pub fn folder_icon(theme: &Theme) -> Hsla {
    theme.primary
}

/// Иконка файла.
pub fn file_icon(theme: &Theme) -> Hsla {
    theme.muted_foreground
}

/// Элемент, которого нет в соседней панели.
pub fn compare_missing(theme: &Theme) -> Hsla {
    theme.warning
}

/// Элемент, который новее версии в соседней панели.
pub fn compare_newer(theme: &Theme) -> Hsla {
    theme.success
}
