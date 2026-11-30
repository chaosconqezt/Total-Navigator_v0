//! Модалка массового переименования: правило, превью и проверка коллизий.
//!
//! Диалог живёт отдельной вьюхой, потому что превью должно пересчитываться на
//! каждое изменение поля. Список соседей и выбранные элементы приходят из
//! панели уже прочитанными: вьюха не обращается к диску.

use std::collections::HashSet;

use fm_core::massrename::{
    CounterParse, RenamePlan, RenamePlanItem, RenameRule, RenameSource, RenameStatus,
    parse_counter, plan,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Hsla, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, WeakEntity, Window, div,
};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

/// Сколько строк превью помещается в модалку до сводки «ещё N».
const PREVIEW_ROWS: usize = 8;

/// Вьюха содержимого диалога: поля правила, превью и кнопки решения.
pub(crate) struct MassRenameDialog {
    app: WeakEntity<TotalNavigator>,
    me: WeakEntity<Self>,
    sources: Vec<RenameSource>,
    existing: HashSet<String>,
    prefix: Entity<InputState>,
    suffix: Entity<InputState>,
    find: Entity<InputState>,
    replace: Entity<InputState>,
    counter: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl MassRenameDialog {
    /// Создаёт диалог на уже прочитанном списке элементов и соседей.
    pub(crate) fn new(
        sources: Vec<RenameSource>,
        existing: HashSet<String>,
        app: WeakEntity<TotalNavigator>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prefix = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("dialog.mass_rename.prefix_hint").to_string())
        });
        let suffix = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("dialog.mass_rename.suffix_hint").to_string())
        });
        let find = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("dialog.mass_rename.find_hint").to_string())
        });
        let replace = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("dialog.mass_rename.replace_hint").to_string())
        });
        let counter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("dialog.mass_rename.counter_hint").to_string())
        });

        let mut subscriptions = Vec::with_capacity(5);
        for input in [&prefix, &suffix, &find, &replace, &counter] {
            subscriptions
                .push(cx.subscribe(input, |_this, _input, _event: &InputEvent, cx| cx.notify()));
        }

        Self {
            app,
            me: cx.entity().downgrade(),
            sources,
            existing,
            prefix,
            suffix,
            find,
            replace,
            counter,
            _subscriptions: subscriptions,
        }
    }

    /// Поле префикса — его фокусирует окно при открытии диалога.
    pub(crate) fn prefix_input(&self) -> Entity<InputState> {
        self.prefix.clone()
    }

    fn rule(&self, cx: &gpui_kit::App) -> RenameRule {
        let counter = match parse_counter(&self.counter.read(cx).value()) {
            CounterParse::Value(counter) => Some(counter),
            CounterParse::Off | CounterParse::Invalid => None,
        };
        RenameRule {
            prefix: self.prefix.read(cx).value().to_string(),
            suffix: self.suffix.read(cx).value().to_string(),
            find: self.find.read(cx).value().to_string(),
            replace: self.replace.read(cx).value().to_string(),
            counter,
        }
    }

    fn plan(&self, cx: &gpui_kit::App) -> RenamePlan {
        plan(&self.sources, &self.existing, &self.rule(cx))
    }

    /// Применяет текущий план и закрывает диалог; Enter и кнопка идут сюда.
    ///
    /// Возвращает `false`, если план заблокирован: вызывающий `on_ok` диалога
    /// не должен закрывать окно и терять введённое правило.
    pub(crate) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let counter_invalid =
            parse_counter(&self.counter.read(cx).value()) == CounterParse::Invalid;
        let plan = self.plan(cx);
        if counter_invalid || plan.is_blocked() {
            return false;
        }
        let pairs = plan.pairs();
        if pairs.is_empty() {
            return false;
        }
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |this, cx| this.apply_mass_rename(pairs, cx));
        }
        window.close_dialog(cx);
        true
    }
}

fn field(label: String, input: &Entity<InputState>, muted: Hsla) -> AnyElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .text_body()
        .child(div().text_color(muted).child(SharedString::from(label)))
        .child(Input::new(input).small().cleanable(true))
        .into_any_element()
}

fn status_label(status: RenameStatus) -> String {
    match status {
        RenameStatus::Change | RenameStatus::Unchanged => String::new(),
        RenameStatus::Invalid => rust_i18n::t!("dialog.mass_rename.status_invalid").to_string(),
        RenameStatus::Duplicate => rust_i18n::t!("dialog.mass_rename.status_duplicate").to_string(),
        RenameStatus::Taken => rust_i18n::t!("dialog.mass_rename.status_taken").to_string(),
    }
}

fn preview_row(item: &RenamePlanItem, foreground: Hsla, muted: Hsla, danger: Hsla) -> AnyElement {
    let failed = matches!(
        item.status,
        RenameStatus::Invalid | RenameStatus::Duplicate | RenameStatus::Taken
    );
    let name_color = if failed {
        danger
    } else if item.status == RenameStatus::Change {
        foreground
    } else {
        muted
    };

    h_flex()
        .gap_2()
        .h(theme::row_height())
        .items_center()
        .text_body()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(muted)
                .child(SharedString::from(item.source.name.clone())),
        )
        .child(div().flex_none().text_color(muted).child("→"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(name_color)
                .child(SharedString::from(item.to.clone())),
        )
        .child(
            div()
                .flex_none()
                .w(theme::mass_rename_status_width())
                .text_color(danger)
                .child(SharedString::from(status_label(item.status))),
        )
        .into_any_element()
}

impl Render for MassRenameDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let foreground = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let border = cx.theme().border;

        let plan = self.plan(cx);
        let counter_invalid =
            parse_counter(&self.counter.read(cx).value()) == CounterParse::Invalid;
        let total = plan.items.len();
        let changes = plan.changes();
        let blocked = plan.blocked();

        let summary = if counter_invalid {
            rust_i18n::t!("dialog.mass_rename.counter_invalid").to_string()
        } else if blocked > 0 {
            rust_i18n::t!("dialog.mass_rename.blocked", count = blocked).to_string()
        } else {
            rust_i18n::t!("dialog.mass_rename.summary", count = changes, total = total).to_string()
        };
        let summary_color = if counter_invalid || blocked > 0 {
            danger
        } else {
            muted
        };

        let rows: Vec<AnyElement> = plan
            .items
            .iter()
            .take(PREVIEW_ROWS)
            .map(|item| preview_row(item, foreground, muted, danger))
            .collect();
        let more = plan.items.len().saturating_sub(PREVIEW_ROWS);

        let header = h_flex()
            .gap_2()
            .text_body()
            .text_color(muted)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(rust_i18n::t!("dialog.mass_rename.was").to_string()),
            )
            .child(div().flex_none().text_color(muted).child("→"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(rust_i18n::t!("dialog.mass_rename.will").to_string()),
            )
            .child(div().flex_none().w(theme::mass_rename_status_width()));

        let counter_field = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .text_body()
            .child(
                div()
                    .text_color(muted)
                    .child(rust_i18n::t!("dialog.mass_rename.counter").to_string()),
            )
            .child(Input::new(&self.counter).small().cleanable(true))
            .child(
                div()
                    .text_color(if counter_invalid { danger } else { muted })
                    .child(if counter_invalid {
                        rust_i18n::t!("dialog.mass_rename.counter_invalid").to_string()
                    } else {
                        rust_i18n::t!("dialog.mass_rename.counter_note").to_string()
                    }),
            );

        let apply_disabled = counter_invalid || blocked > 0 || changes == 0;
        let mut preview = v_flex()
            .gap_1()
            .border_t_1()
            .border_color(border)
            .pt_2()
            .child(header)
            .child(v_flex().children(rows));
        if more > 0 {
            preview = preview.child(
                div()
                    .text_color(muted)
                    .child(rust_i18n::t!("dialog.mass_rename.more", count = more).to_string()),
            );
        }
        let me = self.me.clone();
        let rename = rust_i18n::t!("common.rename").to_string();

        v_flex()
            .gap_3()
            .text_body()
            .child(
                div()
                    .text_color(muted)
                    .child(rust_i18n::t!("dialog.mass_rename.scope", count = total).to_string()),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_start()
                    .child(field(
                        rust_i18n::t!("dialog.mass_rename.prefix").to_string(),
                        &self.prefix,
                        muted,
                    ))
                    .child(field(
                        rust_i18n::t!("dialog.mass_rename.suffix").to_string(),
                        &self.suffix,
                        muted,
                    )),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_start()
                    .child(field(
                        rust_i18n::t!("dialog.mass_rename.find").to_string(),
                        &self.find,
                        muted,
                    ))
                    .child(field(
                        rust_i18n::t!("dialog.mass_rename.replace").to_string(),
                        &self.replace,
                        muted,
                    )),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_start()
                    .child(counter_field)
                    .child(div().flex_1().min_w_0()),
            )
            .child(preview)
            .child(div().text_color(summary_color).child(summary))
            .child(
                DialogFooter::new()
                    .gap_2()
                    .child(
                        Button::new("mass-rename-cancel")
                            .small()
                            .outline()
                            .w(theme::button_width())
                            .label(rust_i18n::t!("common.cancel").to_string())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("mass-rename-apply")
                            .small()
                            .primary()
                            .w(theme::button_width())
                            .label(rename)
                            .disabled(apply_disabled)
                            .on_click(move |_, window, cx| {
                                me.update(cx, |this, cx| this.submit(window, cx)).ok();
                            }),
                    ),
            )
    }
}
