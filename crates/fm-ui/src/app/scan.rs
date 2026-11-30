//! Чтение каталогов: поколение скана, watcher и свободное место.
//!
//! Скан всегда идёт в фоне и применяется только при совпадении поколения;
//! watcher взводит флаг, а окно опрашивает его раз в 250 мс.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use fm_core::pane::PaneSource;
use fm_core::state::PaneSide;
use fm_fs::{Boundary, FsError, Sandbox, ScanResult};
use gpui_kit::{AppContext as _, Context, ScrollStrategy};

use super::TotalNavigator;

impl TotalNavigator {
    fn next_generation(&mut self, side: PaneSide) -> u64 {
        let generation = self.generation[side.index()].wrapping_add(1);
        self.generation[side.index()] = generation;
        generation
    }

    pub(super) fn refresh_disk_free(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let index = side.index();
        let Some(path) = self
            .state
            .pane(side)
            .tab()
            .path()
            .or_else(|| self.state.pane(side).tab().source().base_path())
            .map(Path::to_path_buf)
        else {
            self.disk_free[index] = None;
            cx.notify();
            return;
        };
        let generation = self.disk_generation[index].wrapping_add(1);
        self.disk_generation[index] = generation;

        let task = cx.background_spawn(async move { fm_fs::available_space(&path) });
        cx.spawn(async move |this, cx| {
            let free = task.await;
            this.update(cx, |this, cx| {
                if this.disk_generation[index] == generation {
                    this.disk_free[index] = free;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Перечитывает текущий каталог панели в фоне.
    pub(crate) fn reload(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        self.refresh_watcher(cx);
        self.refresh_disk_free(side, cx);
        self.sync_quick_view(cx);
        // Поколение растёт до любых выходов: иначе скан, начатый для каталога,
        // после переключения на виртуальный источник применился бы к нему.
        let generation = self.next_generation(side);
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        let source = self.state.pane(side).tab().source().clone();
        let (path, branch) = match source {
            PaneSource::Directory(path) => (path, false),
            PaneSource::Branch { root } => (root, true),
            _ => {
                self.loading[side.index()] = false;
                self.error[side.index()] = None;
                self.compare_maps[side.index()] = Rc::new(HashMap::new());
                cx.notify();
                return;
            }
        };
        self.loading[side.index()] = true;
        self.error[side.index()] = None;
        cx.notify();

        let task = cx.background_spawn(async move {
            let directory = boundary.directory(&path)?;
            if branch {
                fm_fs::scan_branch(directory)
            } else {
                fm_fs::scan_dir(directory)
            }
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.apply_scan(side, generation, result, cx))
                .ok();
        })
        .detach();
    }

    fn apply_scan(
        &mut self,
        side: PaneSide,
        generation: u64,
        result: Result<ScanResult, FsError>,
        cx: &mut Context<Self>,
    ) {
        if self.generation[side.index()] != generation {
            return;
        }
        self.loading[side.index()] = false;
        match result {
            Ok(scan) => {
                self.state
                    .pane_mut(side)
                    .tab_mut()
                    .set_entries(scan.entries);
                self.error[side.index()] = None;
                self.rebuild_compare_map(side);

                if let Some(name) = self.pending_select[side.index()].take() {
                    let index = self.state.pane(side).tab().rows().iter().position(|entry| {
                        entry.name() == name
                            || entry
                                .path()
                                .file_name()
                                .is_some_and(|file_name| file_name.to_string_lossy() == name)
                    });
                    if let Some(index) = index {
                        self.state.pane_mut(side).tab_mut().set_cursor(index, false);
                    }
                }
                self.sync_thumbnails(side, cx);
            }
            Err(error) => self.error[side.index()] = Some(error),
        }
        self.sync_quick_view(cx);
        let row = self.cursor_row(side);
        // `Nearest` не двигает список, если строка уже видна: фоновое
        // обновление не должно сбрасывать позицию чтения.
        self.scroll[side.index()].scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Пересобирает карту сравнения панели по прочитанным элементам.
    fn rebuild_compare_map(&mut self, side: PaneSide) {
        let mut map = HashMap::new();
        for entry in self.state.pane(side).tab().entries() {
            if entry.is_parent() || entry.is_dir() {
                continue;
            }
            let name = entry
                .path()
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
                .unwrap_or_else(|| entry.name().to_lowercase());
            map.insert(name, entry.modified());
        }
        self.compare_maps[side.index()] = Rc::new(map);
    }

    /// Переключает watcher на текущий источник активной панели.
    pub(super) fn refresh_watcher(&mut self, cx: &mut Context<Self>) {
        if self.startup_error.is_some() {
            return;
        }
        let side = self.state.active();
        let target = self.state.pane(side).tab().watch_target();

        if self.watcher.is_none() {
            if target.is_none() {
                return;
            }
            // Для этого пути наблюдение уже падало: не пересоздаём watcher на
            // каждом обновлении панели, иначе ошибка повторяется бесконечно.
            if let Some(failed) = &self.watcher_failed
                && target.as_ref().is_some_and(|target| &target.path == failed)
            {
                return;
            }
            match fm_fs::watcher::DirectoryWatcher::new() {
                Ok(watcher) => self.watcher = Some(watcher),
                Err(error) => {
                    let path = target
                        .as_ref()
                        .map(|target| target.path.clone())
                        .unwrap_or_default();
                    self.note_watcher_error(path, &error, cx);
                    return;
                }
            }
        }

        let result = self
            .watcher
            .as_mut()
            .map(|watcher| watcher.watch(target.as_ref()));
        match result {
            Some(Ok(())) => self.watcher_failed = None,
            Some(Err(error)) => {
                let path = target
                    .as_ref()
                    .map(|target| target.path.clone())
                    .unwrap_or_default();
                self.watcher = None;
                self.note_watcher_error(path, &error, cx);
            }
            None => {}
        }
    }

    /// Один раз на путь сообщает, что автообновление недоступно.
    fn note_watcher_error(&mut self, path: PathBuf, error: &FsError, cx: &mut Context<Self>) {
        if self.watcher_failed.as_deref() == Some(path.as_path()) {
            return;
        }
        self.watcher_failed = Some(path);
        self.set_notice(
            rust_i18n::t!("error.watch", message = error.to_string()).to_string(),
            true,
            cx,
        );
    }

    pub(super) fn watcher_take_dirty(&self) -> bool {
        self.watcher
            .as_ref()
            .is_some_and(|watcher| watcher.take_dirty())
    }

    pub(crate) fn retry_sandbox(&mut self, cx: &mut Context<Self>) {
        if !self.options.sandbox_enabled {
            return;
        }
        match Sandbox::open_or_create(&self.options.sandbox_root) {
            Ok(sandbox) => {
                let root = sandbox.root().to_path_buf();
                self.boundary = Some(Boundary::Sandbox(sandbox));
                self.startup_error = None;
                let sides = [PaneSide::Left, PaneSide::Right];
                for side in sides {
                    self.state.pane_mut(side).tab_mut().enter(root.clone());
                }
                self.reload(PaneSide::Left, cx);
                self.reload(PaneSide::Right, cx);
            }
            Err(error) => {
                self.startup_error = Some(error);
                cx.notify();
            }
        }
    }
}
