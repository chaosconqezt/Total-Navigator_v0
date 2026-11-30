//! Содержимое модалки свойств файла и правки атрибутов.
//!
//! Один диалог отвечает и за просмотр, и за изменение: свойства показываются
//! таблицей, ниже идут редактируемые атрибуты и даты. Пока ничего не
//! изменено, `Применить` погашена; запись начинается только по кнопке.

use std::path::PathBuf;
use std::time::SystemTime;

use fm_core::attributes::{
    AttributeChange, AttributeKind, AttributePatch, AttributePresence, AttributeSummary,
};
use fm_fs::properties::{FileKind, FileProperties};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState, DateTime};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::select::{Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::time_field::TimePrecision;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Hsla, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, WeakEntity, Window, div,
};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

/// Строка «подпись — значение» в окне свойств.
fn row(label: String, value: String, muted: Hsla) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_start()
        .text_body()
        .child(
            div()
                .w(theme::properties_label_width())
                .flex_none()
                .text_color(muted)
                .child(SharedString::from(label)),
        )
        .child(div().flex_1().min_w_0().child(SharedString::from(value)))
}

fn kind_label(kind: FileKind) -> String {
    match kind {
        FileKind::File => rust_i18n::t!("dialog.properties.kind_file").to_string(),
        FileKind::Directory => rust_i18n::t!("dialog.properties.kind_directory").to_string(),
        FileKind::Symlink => rust_i18n::t!("dialog.properties.kind_symlink").to_string(),
        FileKind::Other => rust_i18n::t!("dialog.properties.kind_other").to_string(),
    }
}

fn attributes_text(properties: &FileProperties) -> String {
    use fm_fs::properties::{
        FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
    };

    let mut labels = Vec::new();
    if properties.readonly || properties.attribute(FILE_ATTRIBUTE_READONLY) {
        labels.push(rust_i18n::t!("dialog.properties.readonly").to_string());
    }
    if properties.attribute(FILE_ATTRIBUTE_HIDDEN) {
        labels.push(rust_i18n::t!("dialog.properties.hidden").to_string());
    }
    if properties.attribute(FILE_ATTRIBUTE_SYSTEM) {
        labels.push(rust_i18n::t!("dialog.properties.system").to_string());
    }
    if properties.attribute(FILE_ATTRIBUTE_ARCHIVE) {
        labels.push(rust_i18n::t!("dialog.properties.archive").to_string());
    }
    if properties.attribute(FILE_ATTRIBUTE_REPARSE_POINT) {
        labels.push(rust_i18n::t!("dialog.properties.reparse").to_string());
    }
    if labels.is_empty() {
        "—".to_string()
    } else {
        labels.join(", ")
    }
}

/// Строка выпадающего списка для пакетной правки атрибута.
#[derive(Clone)]
struct AttributeOption {
    change: AttributeChange,
    label: SharedString,
}

impl SelectItem for AttributeOption {
    type Value = AttributeChange;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.change
    }
}

/// Одно редактируемое поле даты: флажок «изменить» и сам выбор.
struct DateEdit {
    enabled: bool,
    picker: Entity<DatePickerState>,
    placeholder: SharedString,
}

impl DateEdit {
    fn value(&self, cx: &App) -> Option<SystemTime> {
        if !self.enabled {
            return None;
        }
        match self.picker.read(cx).date_time() {
            DateTime::Single(Some(value)) => value
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .ok()
                .and_then(|value| SystemTime::try_from(value.timestamp()).ok()),
            _ => None,
        }
    }

    /// Флажок включён, но дата не выбрана: применять нечего.
    fn pending(&self, cx: &App) -> bool {
        self.enabled && self.value(cx).is_none()
    }
}

/// Содержимое окна свойств, которое умеет дождаться размера каталога.
///
/// Метаданные читаются быстро, обход дерева — нет: модалка открывается сразу
/// с «Подсчёт…», а результат приходит отдельной задачей и обновляет её.
pub(crate) struct PropertiesView {
    app: WeakEntity<TotalNavigator>,
    targets: Vec<PathBuf>,
    /// Заполнено для одного элемента; у пачки вместо него сводка.
    single: Option<FileProperties>,
    summary: Option<AttributeSummary>,
    attributes: [AttributeChange; 4],
    selects: Vec<Entity<SelectState<Vec<AttributeOption>>>>,
    modified: DateEdit,
    created: DateEdit,
    content_size: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

impl PropertiesView {
    /// Свойства одного элемента.
    pub(crate) fn single(
        properties: FileProperties,
        app: WeakEntity<TotalNavigator>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let targets = vec![properties.path.clone()];
        let created = properties.created;
        let modified = properties.modified;
        Self::build(
            Some(properties),
            None,
            targets,
            app,
            window,
            cx,
            created,
            modified,
            false,
        )
    }

    /// Пакетная правка: информация заменена счётчиком и сводкой атрибутов.
    pub(crate) fn batch(
        summary: AttributeSummary,
        targets: Vec<PathBuf>,
        app: WeakEntity<TotalNavigator>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let created = summary.created;
        let modified = summary.modified;
        Self::build(
            None,
            Some(summary),
            targets,
            app,
            window,
            cx,
            created,
            modified,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        single: Option<FileProperties>,
        summary: Option<AttributeSummary>,
        targets: Vec<PathBuf>,
        app: WeakEntity<TotalNavigator>,
        window: &mut Window,
        cx: &mut Context<Self>,
        created_value: Option<SystemTime>,
        modified_value: Option<SystemTime>,
        batch: bool,
    ) -> Self {
        let empty = rust_i18n::t!("dialog.properties.not_set").to_string();
        let different = rust_i18n::t!("dialog.properties.different").to_string();
        let mut subscriptions = Vec::new();
        let modified = DateEdit {
            enabled: false,
            picker: date_picker(modified_value, window, cx),
            placeholder: SharedString::from(if batch && modified_value.is_none() {
                different.clone()
            } else {
                empty.clone()
            }),
        };
        let created = DateEdit {
            enabled: false,
            picker: date_picker(created_value, window, cx),
            placeholder: SharedString::from(if batch && created_value.is_none() {
                different
            } else {
                empty
            }),
        };

        subscriptions.push(
            cx.subscribe(&modified.picker, |_, _, _: &DatePickerEvent, cx| {
                cx.notify();
            }),
        );
        subscriptions.push(
            cx.subscribe(&created.picker, |_, _, _: &DatePickerEvent, cx| {
                cx.notify();
            }),
        );

        let mut selects = Vec::new();
        if batch {
            let options = vec![
                AttributeOption {
                    change: AttributeChange::Keep,
                    label: rust_i18n::t!("dialog.properties.attribute_keep")
                        .to_string()
                        .into(),
                },
                AttributeOption {
                    change: AttributeChange::Set,
                    label: rust_i18n::t!("dialog.properties.attribute_set")
                        .to_string()
                        .into(),
                },
                AttributeOption {
                    change: AttributeChange::Clear,
                    label: rust_i18n::t!("dialog.properties.attribute_clear")
                        .to_string()
                        .into(),
                },
            ];
            for index in 0..AttributeKind::ALL.len() {
                let state = cx.new(|cx| {
                    SelectState::new(
                        options.clone(),
                        Some(IndexPath::default().row(0)),
                        window,
                        cx,
                    )
                });
                subscriptions.push(cx.subscribe(
                    &state,
                    move |this, _, event: &SelectEvent<Vec<AttributeOption>>, cx| {
                        if let SelectEvent::Confirm(Some(change)) = event {
                            this.attributes[index] = *change;
                            cx.notify();
                        }
                    },
                ));
                selects.push(state);
            }
        }

        Self {
            app,
            targets,
            single,
            summary,
            attributes: [AttributeChange::Keep; 4],
            selects,
            modified,
            created,
            content_size: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_content_size(&mut self, size: Option<u64>, cx: &mut Context<Self>) {
        self.content_size = size;
        cx.notify();
    }

    fn current_attribute(&self, kind: AttributeKind) -> Option<bool> {
        if let Some(properties) = &self.single {
            return Some(properties.attribute(kind.mask()));
        }
        match self.summary.as_ref()?.presence(kind) {
            AttributePresence::All => Some(true),
            AttributePresence::None => Some(false),
            AttributePresence::Mixed => None,
        }
    }

    fn attribute_checked(&self, index: usize) -> bool {
        match self.attributes[index] {
            AttributeChange::Set => true,
            AttributeChange::Clear => false,
            AttributeChange::Keep => {
                let kind = AttributeKind::ALL[index];
                self.current_attribute(kind).unwrap_or(false)
            }
        }
    }

    fn is_dirty(&self, cx: &App) -> bool {
        let attributes = self.attributes.iter().enumerate().any(|(index, change)| {
            let kind = AttributeKind::ALL[index];
            match change {
                AttributeChange::Keep => false,
                AttributeChange::Set => self.current_attribute(kind) != Some(true),
                AttributeChange::Clear => self.current_attribute(kind) != Some(false),
            }
        });
        let dates = (self.modified.enabled && !self.modified.pending(cx))
            || (self.created.enabled && !self.created.pending(cx));
        attributes || dates
    }

    fn patch(&self, cx: &App) -> AttributePatch {
        let mut patch = AttributePatch::default();
        for (index, change) in self.attributes.iter().enumerate() {
            let mask = AttributeKind::ALL[index].mask();
            match change {
                AttributeChange::Keep => {}
                AttributeChange::Set => patch.set_mask |= mask,
                AttributeChange::Clear => patch.clear_mask |= mask,
            }
        }
        if let Some(value) = self.modified.value(cx) {
            patch.modified = Some(value);
        }
        if let Some(value) = self.created.value(cx) {
            patch.created = Some(value);
        }
        patch
    }

    /// Собирает изменения и передаёт их общей очереди операций.
    ///
    /// Закрытие происходит только при непустом патче: включённый, но пустой
    /// выбор даты не должен «сохранять» ничего молча.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let patch = self.patch(cx);
        if patch.is_empty() {
            return;
        }
        let targets = self.targets.clone();
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |app, cx| {
                app.apply_attributes(targets, patch, cx);
            });
        }
        window.close_dialog(cx);
    }

    fn attributes_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let mut section = v_flex().gap_1().text_body().child(section_label(
            rust_i18n::t!("dialog.properties.attributes").to_string(),
            muted,
        ));

        if self.summary.is_some() {
            for (index, select) in self.selects.iter().enumerate() {
                let kind = AttributeKind::ALL[index];
                let presence = self.summary.as_ref().map(|summary| summary.presence(kind));
                section = section.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(label_cell(
                            rust_i18n::t!(kind.label_key()).to_string(),
                            muted,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Select::new(select).small().w_full()),
                        )
                        .child(
                            div()
                                .w(theme::properties_label_width())
                                .flex_none()
                                .text_color(muted)
                                .child(SharedString::from(presence_label(presence))),
                        ),
                );
            }
        } else {
            for (index, kind) in AttributeKind::ALL.iter().enumerate() {
                let checked = self.attribute_checked(index);
                section = section.child(
                    Checkbox::new(SharedString::from(format!(
                        "properties-attribute-{}",
                        kind.index()
                    )))
                    .small()
                    .label(rust_i18n::t!(kind.label_key()).to_string())
                    .checked(checked)
                    .on_change(cx.listener(move |this, checked, _, cx| {
                        this.attributes[index] = if *checked {
                            AttributeChange::Set
                        } else {
                            AttributeChange::Clear
                        };
                        cx.notify();
                    })),
                );
            }
        }

        section.into_any_element()
    }

    fn dates_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        v_flex()
            .gap_1()
            .text_body()
            .child(section_label(
                rust_i18n::t!("dialog.properties.dates").to_string(),
                muted,
            ))
            .child(self.date_row(
                rust_i18n::t!("dialog.properties.modified").to_string(),
                true,
                cx,
            ))
            .child(self.date_row(
                rust_i18n::t!("dialog.properties.created").to_string(),
                false,
                cx,
            ))
            .into_any_element()
    }

    fn date_row(&self, label: String, modified: bool, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let edit = if modified {
            &self.modified
        } else {
            &self.created
        };
        let picker = edit.picker.clone();
        let enabled = edit.enabled;
        let placeholder = edit.placeholder.clone();
        let toggle = rust_i18n::t!("dialog.properties.change").to_string();
        let id = if modified {
            "properties-modified-change"
        } else {
            "properties-created-change"
        };

        h_flex()
            .gap_2()
            .items_center()
            .child(label_cell(label, muted))
            .child(
                Checkbox::new(id)
                    .small()
                    .label(toggle)
                    .checked(enabled)
                    .on_change(cx.listener(move |this, checked, _, cx| {
                        let edit = if modified {
                            &mut this.modified
                        } else {
                            &mut this.created
                        };
                        edit.enabled = *checked;
                        cx.notify();
                    })),
            )
            .child(
                div().flex_1().min_w_0().child(
                    DatePicker::new(&picker)
                        .small()
                        .placeholder(placeholder)
                        .disabled(!enabled),
                ),
            )
            .into_any_element()
    }

    fn footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let close = rust_i18n::t!("common.close").to_string();
        let mut footer = DialogFooter::new();

        if cfg!(target_os = "windows") {
            let apply = rust_i18n::t!("dialog.properties.apply").to_string();
            footer = footer.child(
                Button::new("properties-apply")
                    .small()
                    .primary()
                    .w(theme::button_width())
                    .label(apply)
                    .disabled(!self.is_dirty(cx))
                    .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
            );
        }

        footer = footer.child(
            Button::new("properties-close")
                .small()
                .outline()
                .w(theme::button_width())
                .label(close)
                .on_click(|_, window, cx| window.close_dialog(cx)),
        );
        footer.into_any_element()
    }
}

impl Render for PropertiesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let editable = cfg!(target_os = "windows");
        let mut body = v_flex().gap_2().w(theme::properties_width()).text_body();

        if let Some(properties) = &self.single {
            body = body.child(content(properties, self.content_size, muted, editable));
        }
        if let Some(summary) = &self.summary {
            body = body.child(div().text_color(muted).child(SharedString::from(
                rust_i18n::t!("dialog.properties.objects", count = summary.total).to_string(),
            )));
        }
        if editable {
            body = body.child(self.attributes_section(cx));
            body = body.child(self.dates_section(cx));
        }
        body = body.child(self.footer(cx));
        body
    }
}

fn section_label(text: String, muted: Hsla) -> AnyElement {
    div()
        .text_color(muted)
        .child(SharedString::from(text))
        .into_any_element()
}

fn label_cell(text: String, muted: Hsla) -> AnyElement {
    div()
        .w(theme::properties_label_width())
        .flex_none()
        .text_color(muted)
        .child(SharedString::from(text))
        .into_any_element()
}

fn presence_label(presence: Option<AttributePresence>) -> String {
    match presence {
        Some(AttributePresence::All) => rust_i18n::t!("dialog.properties.presence_all").to_string(),
        Some(AttributePresence::None) => {
            rust_i18n::t!("dialog.properties.presence_none").to_string()
        }
        Some(AttributePresence::Mixed) | None => {
            rust_i18n::t!("dialog.properties.presence_mixed").to_string()
        }
    }
}

fn date_picker(
    value: Option<SystemTime>,
    window: &mut Window,
    cx: &mut Context<PropertiesView>,
) -> Entity<DatePickerState> {
    cx.new(move |cx| {
        let mut state = DatePickerState::new(window, cx).time_precision(TimePrecision::Minute);
        if let Some(value) = value
            && let Some(civil) = civil_datetime(value)
        {
            state.set_date_time(civil, window, cx);
        }
        state
    })
}

fn civil_datetime(value: SystemTime) -> Option<jiff::civil::DateTime> {
    let timestamp = jiff::Timestamp::try_from(value).ok()?;
    let local = timestamp.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(local.datetime())
}

/// Собирает таблицу свойств; `content_size` заполняется для каталогов.
///
/// В редактируемом режиме даты и атрибуты не дублируются: они живут в
/// отдельных секциях ниже. На Unix, где правка ещё не подключена, таблица
/// остаётся полной.
pub(crate) fn content(
    properties: &FileProperties,
    content_size: Option<u64>,
    muted: Hsla,
    editable: bool,
) -> AnyElement {
    let name = properties
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| properties.path.display().to_string());
    let size = if properties.is_dir() {
        content_size
            .map(fm_core::entry::format_size)
            .unwrap_or_else(|| rust_i18n::t!("dialog.properties.calculating").to_string())
    } else {
        fm_core::entry::format_size(properties.size)
    };
    let mode = properties
        .unix_mode
        .map(|mode| format!("{:o}", mode & 0o7777))
        .unwrap_or_else(|| "—".to_string());

    let mut rows = v_flex()
        .gap_1()
        .w(theme::properties_width())
        .text_body()
        .child(row(
            rust_i18n::t!("dialog.properties.name").to_string(),
            name,
            muted,
        ))
        .child(row(
            rust_i18n::t!("dialog.properties.path").to_string(),
            fm_fs::platform::display_path(&properties.path),
            muted,
        ))
        .child(row(
            rust_i18n::t!("dialog.properties.kind").to_string(),
            kind_label(properties.kind),
            muted,
        ))
        .child(row(
            rust_i18n::t!("dialog.properties.size").to_string(),
            size,
            muted,
        ));

    if !editable {
        rows = rows
            .child(row(
                rust_i18n::t!("dialog.properties.created").to_string(),
                fm_core::entry::format_timestamp(properties.created),
                muted,
            ))
            .child(row(
                rust_i18n::t!("dialog.properties.modified").to_string(),
                fm_core::entry::format_timestamp(properties.modified),
                muted,
            ));
    }

    rows = rows.child(row(
        rust_i18n::t!("dialog.properties.accessed").to_string(),
        fm_core::entry::format_timestamp(properties.accessed),
        muted,
    ));

    if !editable {
        rows = rows.child(row(
            rust_i18n::t!("dialog.properties.attributes").to_string(),
            attributes_text(properties),
            muted,
        ));
    }

    if properties.unix_mode.is_some() {
        rows = rows.child(row(
            rust_i18n::t!("dialog.properties.permissions").to_string(),
            mode,
            muted,
        ));
    }
    if let Some(target) = &properties.link_target {
        rows = rows.child(row(
            rust_i18n::t!("dialog.properties.target").to_string(),
            fm_fs::platform::display_path(target),
            muted,
        ));
    }

    rows.into_any_element()
}
