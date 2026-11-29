//! Глобальное состояние приложения: левая/правая панели, активная панель.

use std::path::Path;

use crate::pane::Pane;

/// Сторона окна с панелью.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaneSide {
    Left,
    Right,
}

impl PaneSide {
    pub const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    pub const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Состояние всего окна: обе панели и активная сторона.
pub struct AppState {
    panes: [Pane; 2],
    active: PaneSide,
}

impl AppState {
    /// Обе панели стартуют в `start`; `boundary` — верхняя граница навигации.
    pub fn new(start: impl AsRef<Path>, boundary: impl AsRef<Path>) -> Self {
        let start = start.as_ref();
        let boundary = boundary.as_ref();
        Self {
            panes: [Pane::new(start, boundary), Pane::new(start, boundary)],
            active: PaneSide::Left,
        }
    }

    pub fn active(&self) -> PaneSide {
        self.active
    }

    pub fn set_active(&mut self, side: PaneSide) {
        self.active = side;
    }

    /// Переключает активную панель и возвращает новую.
    pub fn toggle_active(&mut self) -> PaneSide {
        self.active = self.active.other();
        self.active
    }

    pub fn pane(&self, side: PaneSide) -> &Pane {
        &self.panes[side.index()]
    }

    pub fn pane_mut(&mut self, side: PaneSide) -> &mut Pane {
        &mut self.panes[side.index()]
    }

    pub fn active_pane(&self) -> &Pane {
        self.pane(self.active)
    }

    pub fn active_pane_mut(&mut self) -> &mut Pane {
        let active = self.active;
        self.pane_mut(active)
    }

    pub fn other_pane(&self) -> &Pane {
        self.pane(self.active.other())
    }

    pub fn other_pane_mut(&mut self) -> &mut Pane {
        let other = self.active.other();
        self.pane_mut(other)
    }

    /// Каталог, куда операции копирования/переноса кладут файлы.
    pub fn target_dir(&self) -> Option<&Path> {
        self.other_pane().tab().path()
    }
}
