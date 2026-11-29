//! Дизайн-токены: плотность, роли и установка общей темы.
//!
//! Единственное место в UI-крейте, где задаются физические размеры. Вьюхи
//! читают значения отсюда и из `cx.theme()`, но не вызывают `px(...)` сами.
//! Палитра, типографика, радиусы, focus и shadow принадлежат общему крейту
//! `gpui-kit-theme`; локально остаются только layout-метрики FM.

use gpui_kit::component::Theme;
use gpui_kit::{App, Hsla, Pixels, Rems, Styled, Window, px, rems};
use gpui_kit_theme::{Overrides, Palette, ROW_HEIGHT, roles};

pub use gpui_kit_theme::TextToken;

/// Высота строки списка файлов: общий компактный ритм семейства.
pub fn row_height() -> Rems {
    ROW_HEIGHT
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

/// Ширина панели найденных HEX-цветов в редакторе.
pub fn color_panel_width() -> Rems {
    rems(12.0)
}

/// Ширина выпадающего списка кодировки.
pub fn encoding_select_width() -> Rems {
    rems(9.0)
}

/// Ширина выпадающего списка концов строк.
pub fn line_ending_select_width() -> Rems {
    rems(6.0)
}

/// Минимальная ширина выпадающего меню: подпись и горячая клавиша.
pub fn menu_width() -> Rems {
    rems(18.0)
}

/// Шаги зума текста редактора в процентах от базового моноширинного размера.
///
/// Это единственный размер текста, который вьюха может менять: зум редактора
/// не трогает шапку, статусную строку и остальные контролы окна.
pub const EDITOR_ZOOM_STEPS: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

/// Зум по умолчанию: 100 %.
pub const EDITOR_ZOOM_DEFAULT: u16 = 100;

/// Базовый моноширинный размер, от которого считается зум редактора.
pub fn editor_base_size(theme: &Theme) -> Pixels {
    theme.mono_font_size
}

/// Применяет зум к тексту редактора. Единственное место, где вьюха получает
/// `text_size`: шаг и базовый моноширинный размер приходят извне.
pub fn editor_zoom<E: Styled>(element: E, base: Pixels, percent: u16) -> E {
    element.text_size(px(f32::from(base) * f32::from(percent) / 100.0))
}

/// Стартовая ширина независимого окна редактора.
pub fn editor_window_width() -> Pixels {
    px(1000.0)
}

/// Стартовая высота независимого окна редактора.
pub fn editor_window_height() -> Pixels {
    px(760.0)
}

/// Стартовая ширина независимого окна просмотрщика.
pub fn viewer_window_width() -> Pixels {
    px(1000.0)
}

/// Стартовая высота независимого окна просмотрщика.
pub fn viewer_window_height() -> Pixels {
    px(760.0)
}

/// Устанавливает семейную тему: палитра, один размер текста, компактные
/// контролы, радиусы и отсутствие focus-ring/shadow.
pub fn install(window: &mut Window, cx: &mut App) -> Result<(), String> {
    gpui_kit_theme::install(window, cx, &Overrides::default())
}

/// Роли палитры берутся из активной темы: так они всегда совпадают с тем, что
/// реально нарисовано, включая системные цвета Windows.
pub fn palette(theme: &Theme) -> Palette {
    Palette::from_theme_color(theme)
}

/// Фон выделенной строки.
pub fn selection_background(palette: &Palette) -> Hsla {
    roles::selection_background(palette)
}

/// Текст выделенной строки.
pub fn selection_foreground(palette: &Palette) -> Hsla {
    roles::selection_foreground(palette)
}

/// Фон строки под курсором; неактивная панель приглушена.
pub fn cursor_background(palette: &Palette, active: bool) -> Hsla {
    roles::cursor_background(palette, active)
}

/// Текст строки под курсором.
pub fn cursor_foreground(palette: &Palette, active: bool) -> Hsla {
    roles::cursor_foreground(palette, active)
}

/// Фон отмеченной строки, которая не под курсором.
pub fn marked_background(palette: &Palette) -> Hsla {
    roles::marked_background(palette)
}

/// Текст отмеченной строки.
pub fn marked_foreground(palette: &Palette) -> Hsla {
    roles::marked_foreground(palette)
}

/// Иконка каталога.
pub fn folder_icon(palette: &Palette) -> Hsla {
    roles::folder_icon(palette)
}

/// Иконка файла.
pub fn file_icon(palette: &Palette) -> Hsla {
    roles::file_icon(palette)
}

/// Элемент, которого нет в соседней панели.
pub fn compare_missing(palette: &Palette) -> Hsla {
    roles::compare_missing(palette)
}

/// Элемент, который новее версии в соседней панели.
pub fn compare_newer(palette: &Palette) -> Hsla {
    roles::compare_newer(palette)
}
