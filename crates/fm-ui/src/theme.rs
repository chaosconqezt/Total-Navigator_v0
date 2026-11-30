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

/// Высота заголовка панели, меню и статусной строки.
pub fn bar_height() -> Rems {
    rems(2.0)
}

/// Высота верхнего тулбара: держит квадратную иконочную кнопку 32 px
/// с небольшим вертикальным запасом.
pub fn toolbar_height() -> Rems {
    rems(2.5)
}

/// Высота строки заголовков колонок.
pub fn column_header_height() -> Rems {
    rems(1.6)
}

/// Минимальная ширина ячейки сетки эскизов.
pub fn thumbnail_cell_width() -> Rems {
    rems(9.0)
}

/// Высота строки сетки эскизов: картинка и подпись под ней.
pub fn thumbnail_row_height() -> Rems {
    rems(10.5)
}

/// Высота области картинки внутри ячейки эскиза.
pub fn thumbnail_image_height() -> Rems {
    rems(7.5)
}

/// Размер иконки-заглушки для файлов без эскиза.
pub fn thumbnail_icon_size() -> Pixels {
    px(40.0)
}

/// Сколько ячеек эскизов помещается в панель по текущей ширине окна.
///
/// Обе панели делят ширину окна поровну, поэтому ширина одной панели —
/// половина viewport'а. Результат используется и раскладкой, и навигацией,
/// чтобы стрелки вверх/вниз двигались по строкам сетки.
pub fn thumbnail_columns(viewport: Pixels, rem_size: Pixels) -> usize {
    let cell = thumbnail_cell_width().0 * f32::from(rem_size);
    if cell <= 0.0 {
        return 1;
    }
    let pane = f32::from(viewport) / 2.0;
    ((pane / cell).floor() as usize).max(1)
}

/// Ширина колонки размера файла.
pub fn size_column() -> Rems {
    rems(7.0)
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

/// Общий размер иконочной кнопки тулбара: 32 px при масштабе 100 %.
pub fn toolbar_control_size() -> Rems {
    gpui_kit_theme::TOOLBAR_CONTROL
}

/// Глиф внутри иконочной кнопки: 16 px при масштабе 100 %.
pub fn toolbar_icon_size(rem_size: Pixels) -> Pixels {
    gpui_kit_theme::TOOLBAR_ICON.to_pixels(rem_size)
}

/// Ширина поля быстрого фильтра.
pub fn filter_width() -> Rems {
    rems(18.0)
}

/// Ширина полосы прогресса операции в статусной строке.
pub fn progress_width() -> Rems {
    rems(10.0)
}

/// Максимальная ширина имени текущего файла в статусной строке.
pub fn progress_current_width() -> Rems {
    rems(16.0)
}

/// Ширина модалки свойств файла.
pub fn properties_width() -> Rems {
    rems(34.0)
}

/// Ширина колонки подписей в модалке свойств.
pub fn properties_label_width() -> Rems {
    rems(9.0)
}

/// Ширина модалки массового переименования: два поля в строке и превью.
pub fn mass_rename_width() -> Rems {
    rems(42.0)
}

/// Ширина колонки статуса в превью массового переименования.
pub fn mass_rename_status_width() -> Rems {
    rems(7.0)
}

/// Ширина счётчика совпадений в строке поиска просмотрщика.
pub fn search_count_width() -> Rems {
    rems(8.0)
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

/// Максимальная ширина меню: длинные подписи обрезаются, колонка хоткея не едет.
pub fn menu_max_width() -> Rems {
    rems(26.0)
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

/// Шаги зума текста просмотрщика в процентах от системного размера.
pub const VIEWER_ZOOM_STEPS: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

/// Зум просмотрщика по умолчанию: 100 %.
pub const VIEWER_ZOOM_DEFAULT: u16 = 100;

/// Базовый размер текста просмотрщика.
pub fn viewer_base_size(theme: &Theme) -> Pixels {
    theme.font_size
}

/// Применяет зум к строкам просмотрщика. Как и у редактора, это
/// единственная точка, где вьюха получает `text_size`.
pub fn viewer_zoom<E: Styled>(element: E, base: Pixels, percent: u16) -> E {
    element.text_size(px(f32::from(base) * f32::from(percent) / 100.0))
}

/// Высота строки просмотрщика с учётом зума: строка растёт вместе с текстом,
/// но не становится ниже базовой.
pub fn viewer_row_height(percent: u16) -> Rems {
    rems(ROW_HEIGHT.0 * viewer_scale(percent))
}

/// Ширина колонки номеров строк с учётом зума.
pub fn viewer_line_number_width(percent: u16) -> Rems {
    rems(5.0 * viewer_scale(percent))
}

/// Сколько символов помещается в строку просмотрщика при переносе.
///
/// Ширина символа у системного шрифта не фиксирована, поэтому здесь
/// используется средняя доля от размера текста. Это метрика раскладки:
/// она определяет, где разрезать строку и сколько display-строк она займёт.
pub fn viewer_wrap_columns(theme: &Theme, viewport: Pixels, percent: u16) -> usize {
    let font = f32::from(theme.font_size) * viewer_scale(percent);
    let reserved = font * 5.0 + font * 1.5;
    let usable = (f32::from(viewport) - reserved).max(font * 8.0);
    ((usable / (font * 0.6)).floor() as usize).max(8)
}

/// Сдвиг содержимого строки влево для горизонтальной прокрутки.
pub fn viewer_h_offset(offset: f32) -> Pixels {
    px(-offset)
}

/// Шаг горизонтальной прокрутки в пикселях.
pub fn viewer_h_step(theme: &Theme, percent: u16) -> f32 {
    f32::from(theme.font_size) * 3.0 * viewer_scale(percent)
}

/// Верхняя граница горизонтального сдвига: страховка от бесконечного ухода
/// в пустоту, а не реальный предел длины строки.
pub const VIEWER_H_LIMIT: f32 = 1_000_000.0;

fn viewer_scale(percent: u16) -> f32 {
    (f32::from(percent) / 100.0).max(1.0)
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
/// реально нарисовано, включая системные цвета Windows и роль `mark`, которой
/// нет в `ThemeColor`.
pub fn palette(cx: &App) -> Palette {
    gpui_kit_theme::active_palette(cx)
}

/// Фон выделенной строки.
pub fn selection_background(palette: &Palette) -> Hsla {
    roles::selection_background(palette)
}

/// Текст выделенной строки.
pub fn selection_foreground(palette: &Palette) -> Hsla {
    roles::selection_foreground(palette)
}

/// Фон строки списка. Иерархия состояний живёт в `gpui_kit_theme::roles`.
pub fn row_background(look: roles::RowLook, palette: &Palette) -> Hsla {
    roles::row_background(look, palette)
}

/// Основной текст строки списка.
pub fn row_foreground(look: roles::RowLook, palette: &Palette) -> Hsla {
    roles::row_foreground(look, palette)
}

/// Имя файла: у отмеченной строки оно окрашено тоном отметки.
pub fn row_name_foreground(look: roles::RowLook, palette: &Palette) -> Hsla {
    roles::row_name_foreground(look, palette)
}

/// Полоса отметки в слоте маркера.
pub fn mark_bar(look: roles::RowLook, palette: &Palette) -> Option<Hsla> {
    roles::mark_bar(look, palette)
}

/// Цвет отметки: имя файла и полоса. Документный тон, от акцента не выводится.
pub fn mark_color(palette: &Palette) -> Hsla {
    roles::mark_color(palette)
}

/// Акцентная полоса строки под курсором.
pub fn cursor_bar(palette: &Palette) -> Hsla {
    roles::cursor_bar(palette)
}

/// Рамка выделенной строки: акцент системы, как у файла в Проводнике.
pub fn selection_border(palette: &Palette) -> Hsla {
    palette.accent
}

/// Полоса заполнения папки по её размеру на фоне строки.
pub fn usage_bar(palette: &Palette) -> Hsla {
    palette.accent.opacity(0.12)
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
