//! Quick View (`Ctrl+Q`): превью файла в неактивной панели.
//!
//! Вьюха переиспользуется при движении курсора и переключении панелей;
//! здесь только решение, какой файл показывать и в какой стороне.

use std::path::PathBuf;

use fm_core::state::PaneSide;
use gpui_kit::{AppContext as _, Context, Entity, Window};

use super::TotalNavigator;
use crate::views::preview::PreviewView;

impl TotalNavigator {
    /// Файл под курсором активной панели; каталог и `..` не превью.
    fn current_file_path(&self) -> Option<PathBuf> {
        let entry = self.state.active_pane().tab().current()?;
        (!entry.is_parent() && !entry.is_dir()).then(|| entry.path().to_path_buf())
    }

    /// Включает или выключает Quick View в неактивной панели.
    pub(super) fn toggle_quick_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_view.is_some() {
            self.quick_view = None;
            cx.notify();
            return;
        }
        let side = self.state.active().other();
        let Some(entry) = self.state.active_pane().tab().current() else {
            return;
        };
        let preview_path = entry.path().to_path_buf();
        let path = (!entry.is_parent() && !entry.is_dir()).then(|| preview_path.clone());
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        // Вьюха создаётся всегда, даже когда курсор на каталоге: она
        // переиспользуется при первом же файле, а создание требует `Window`.
        let preview = cx.new(|cx| PreviewView::new(window, cx, boundary, preview_path));
        self.quick_view = Some(super::QuickView {
            side,
            path,
            preview,
        });
        cx.notify();
    }

    /// Держит превью в панели, противоположной активной, и следует за
    /// файлом под курсором. Вьюха переиспользуется, поэтому вызов не требует
    /// `Window`.
    pub(super) fn sync_quick_view(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active().other();
        let path = self.current_file_path();
        let Some(quick) = self.quick_view.as_mut() else {
            return;
        };
        let changed = quick.side != side || quick.path != path;
        quick.side = side;
        if quick.path != path {
            quick.path = path.clone();
            if let Some(path) = path {
                quick
                    .preview
                    .update(cx, |preview, cx| preview.retarget(path, cx));
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn quick_view_side(&self) -> Option<PaneSide> {
        self.quick_view.as_ref().map(|quick| quick.side)
    }

    pub(crate) fn quick_view_preview(&self) -> Option<Entity<PreviewView>> {
        let quick = self.quick_view.as_ref()?;
        quick.path.as_ref()?;
        Some(quick.preview.clone())
    }

    pub(crate) fn quick_view_title(&self) -> Option<String> {
        let path = self.quick_view.as_ref()?.path.as_ref()?;
        Some(
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
        )
    }
}
