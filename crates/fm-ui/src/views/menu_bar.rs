//! Верхнее меню окна: отрисовка дерева из [`fm_core::menu`].
//!
//! Состав, порядок и подписи (ключи i18n) живут в `fm-core`; здесь только
//! попап, колонка горячих клавиш и запуск команды.

use fm_core::keys::KeyShortcuts;
use fm_core::menu::{MenuNode, MenuState, TopMenu};
use gpui_kit::base::Selectable as _;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window, anchored, deferred, div,
};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

#[derive(Clone, Copy)]
struct MenuSizes {
    min_width: Pixels,
    max_width: Pixels,
}

fn title(menu: TopMenu) -> String {
    rust_i18n::t!(menu.title_key()).to_string()
}

/// Собирает попап меню с колонкой горячих клавиш, подменю и погашенными
/// пунктами. Подпись рабочего пункта берётся из `shortcuts` — эффективной
/// карты клавиш; литерал остаётся только у запланированных пунктов.
pub(crate) fn build(
    menu: TopMenu,
    state: MenuState,
    shortcuts: KeyShortcuts,
    weak: WeakEntity<TotalNavigator>,
    window: &mut Window,
    cx: &mut Context<TotalNavigator>,
) -> Entity<PopupMenu> {
    let rem_size = window.rem_size();
    let sizes = MenuSizes {
        min_width: theme::menu_width().to_pixels(rem_size),
        max_width: theme::menu_max_width().to_pixels(rem_size),
    };
    let nodes = fm_core::menu::entries(menu, &state);
    PopupMenu::build(window, cx, move |popup, window, cx| {
        populate(popup, nodes, &shortcuts, &weak, sizes, window, cx)
    })
}

fn populate(
    mut popup: PopupMenu,
    nodes: Vec<MenuNode>,
    shortcuts: &KeyShortcuts,
    weak: &WeakEntity<TotalNavigator>,
    sizes: MenuSizes,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    popup = popup.min_w(sizes.min_width).max_w(sizes.max_width);

    for node in nodes {
        match node {
            MenuNode::Separator => popup = popup.separator(),
            MenuNode::Entry(entry) => {
                let text = entry_text(&entry);
                let shortcut = match entry.command {
                    Some(command) => shortcuts.shortcut(command),
                    None => entry.planned_shortcut.to_string(),
                };
                let planned = entry.planned;
                let checked = entry.checked;
                let hint = rust_i18n::t!("menu.planned").to_string();
                let icon = if planned {
                    Icon::new(IconName::Close)
                } else if checked {
                    Icon::new(IconName::Check)
                } else {
                    Icon::empty()
                };
                let mut item = PopupMenuItem::element(move |_window, cx| {
                    row(&text, &shortcut, planned, &hint, cx)
                })
                .icon(icon);
                if !entry.enabled {
                    item = item.disabled(true);
                } else if let Some(command) = entry.command {
                    let weak = weak.clone();
                    item = item.on_click(move |_event, window, cx| {
                        let _ =
                            weak.update(cx, |this, cx| this.run_menu_command(command, window, cx));
                    });
                }
                if checked {
                    item = item.checked(true);
                }
                popup = popup.item(item);
            }
            MenuNode::Submenu { label, items } => {
                let weak = weak.clone();
                let shortcuts = shortcuts.clone();
                popup = popup.submenu(label_text(label), window, cx, move |submenu, window, cx| {
                    populate(submenu, items.clone(), &shortcuts, &weak, sizes, window, cx)
                });
            }
        }
    }

    popup
}

fn label_text(key: &'static str) -> String {
    rust_i18n::t!(key).to_string()
}

/// Подпись пункта: переведённый текст плюс стрелка активной сортировки.
fn entry_text(entry: &fm_core::menu::MenuEntry) -> String {
    let mut text = label_text(entry.label);
    if let Some(ascending) = entry.sort_arrow {
        text.push(' ');
        text.push(if ascending { '↑' } else { '↓' });
    }
    text
}

/// Полоса заголовков и попап открытого меню.
pub(crate) fn render(
    app: &TotalNavigator,
    window: &mut Window,
    cx: &mut Context<TotalNavigator>,
) -> AnyElement {
    let look = cx.theme();
    let background = look.background;
    let border = look.border;
    let open = app.menu_open();
    let popup = app.menu_popup();
    let blocked = window.has_active_dialog(cx);

    let mut bar = h_flex()
        .h(theme::bar_height())
        .px_1()
        .gap_0p5()
        .items_center()
        .bg(background)
        .border_b_1()
        .border_color(border);

    for menu in TopMenu::ALL {
        let is_open = open == Some(menu);
        let trigger = Button::new(("menu", menu.index()))
            .label(title(menu))
            .ghost()
            .small()
            .open(is_open)
            .disabled(blocked)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.toggle_menu(menu, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if matches!(event, ClickEvent::Mouse(_)) {
                    return;
                }
                this.toggle_menu(menu, window, cx);
            }));

        let mut item = div()
            .id(("menu-item", menu.index()))
            .relative()
            .child(trigger)
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if *hovered {
                    this.menu_hovered(menu, window, cx);
                }
            }));

        if is_open && let Some(popup) = popup.clone() {
            item = item.child(deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .child(div().occlude().child(popup)),
            ));
        }

        bar = bar.child(item);
    }

    bar.into_any_element()
}

fn row(text: &str, shortcut: &str, planned: bool, hint: &str, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let mut row = h_flex()
        .id(SharedString::from(format!("menu-row-{text}-{shortcut}")))
        .w_full()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_body()
                .child(SharedString::from(text.to_string())),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_body()
                .text_color(muted)
                .child(SharedString::from(shortcut.to_string())),
        );

    if planned {
        let hint = hint.to_string();
        row = row.tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx));
    }

    row.into_any_element()
}
