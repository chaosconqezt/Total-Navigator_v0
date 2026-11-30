//! Атрибуты файла и их правка: платформенно-нейтральная модель.
//!
//! Числовые маски совпадают с Windows `FILE_ATTRIBUTE_*`; на других
//! платформах они не применяются, но тип остаётся общим, чтобы UI и `fm-fs`
//! не зависели от `cfg`.

use std::time::SystemTime;

/// Только чтение.
pub const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
/// Скрытый.
pub const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
/// Системный.
pub const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
/// Архивный.
pub const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
/// Точка повторной обработки (ссылка или junction).
pub const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// «Обычный» файл: допустим только сам по себе, без других атрибутов.
pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

/// Атрибут, который умеет показывать и менять диалог свойств.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributeKind {
    ReadOnly,
    Hidden,
    System,
    Archive,
}

impl AttributeKind {
    /// Порядок строк в диалоге и в сводке по отметкам.
    pub const ALL: [Self; 4] = [Self::ReadOnly, Self::Hidden, Self::System, Self::Archive];

    pub const fn mask(self) -> u32 {
        match self {
            Self::ReadOnly => FILE_ATTRIBUTE_READONLY,
            Self::Hidden => FILE_ATTRIBUTE_HIDDEN,
            Self::System => FILE_ATTRIBUTE_SYSTEM,
            Self::Archive => FILE_ATTRIBUTE_ARCHIVE,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::ReadOnly => 0,
            Self::Hidden => 1,
            Self::System => 2,
            Self::Archive => 3,
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::ReadOnly => "dialog.properties.readonly",
            Self::Hidden => "dialog.properties.hidden",
            Self::System => "dialog.properties.system",
            Self::Archive => "dialog.properties.archive",
        }
    }
}

/// Решение по одному атрибуту: не трогать, установить или снять.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttributeChange {
    #[default]
    Keep,
    Set,
    Clear,
}

/// Что именно записать в файл.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttributePatch {
    pub set_mask: u32,
    pub clear_mask: u32,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

impl AttributePatch {
    pub fn is_empty(&self) -> bool {
        self.set_mask == 0
            && self.clear_mask == 0
            && self.modified.is_none()
            && self.created.is_none()
    }

    /// Новые атрибуты из текущих: чужие биты (reparse, normal и т.д.)
    /// сохраняются, меняются только попавшие в маски.
    pub fn apply(&self, current: u32) -> u32 {
        let mut next = (current | self.set_mask) & !self.clear_mask;
        // `FILE_ATTRIBUTE_NORMAL` допустим только сам по себе.
        if next & !FILE_ATTRIBUTE_NORMAL != 0 {
            next &= !FILE_ATTRIBUTE_NORMAL;
        }
        next
    }
}

/// Наличие атрибута в наборе отмеченных элементов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributePresence {
    None,
    All,
    Mixed,
}

/// Сводка атрибутов и общих дат для пакетной правки.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttributeSummary {
    pub total: usize,
    /// Сколько элементов имеют каждый атрибут, в порядке [`AttributeKind::ALL`].
    pub set_counts: [usize; 4],
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

impl AttributeSummary {
    pub fn presence(&self, kind: AttributeKind) -> AttributePresence {
        match self.set_counts[kind.index()] {
            0 => AttributePresence::None,
            count if count == self.total => AttributePresence::All,
            _ => AttributePresence::Mixed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_preserves_unrelated_bits() {
        let patch = AttributePatch {
            set_mask: FILE_ATTRIBUTE_HIDDEN,
            clear_mask: FILE_ATTRIBUTE_READONLY,
            ..AttributePatch::default()
        };
        let current = FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_REPARSE_POINT;
        assert_eq!(
            patch.apply(current),
            FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_REPARSE_POINT
        );
    }

    #[test]
    fn patch_drops_normal_when_another_attribute_is_set() {
        let patch = AttributePatch {
            set_mask: FILE_ATTRIBUTE_ARCHIVE,
            ..AttributePatch::default()
        };
        assert_eq!(patch.apply(FILE_ATTRIBUTE_NORMAL), FILE_ATTRIBUTE_ARCHIVE);
        assert_eq!(
            patch.apply(FILE_ATTRIBUTE_NORMAL | FILE_ATTRIBUTE_ARCHIVE),
            FILE_ATTRIBUTE_ARCHIVE
        );
    }

    #[test]
    fn empty_patch_is_a_no_op() {
        let patch = AttributePatch::default();
        assert!(patch.is_empty());
        assert_eq!(patch.apply(FILE_ATTRIBUTE_HIDDEN), FILE_ATTRIBUTE_HIDDEN);
    }

    #[test]
    fn presence_distinguishes_all_none_and_mixed() {
        let summary = AttributeSummary {
            total: 4,
            set_counts: [4, 0, 2, 1],
            ..AttributeSummary::default()
        };
        assert_eq!(
            summary.presence(AttributeKind::ReadOnly),
            AttributePresence::All
        );
        assert_eq!(
            summary.presence(AttributeKind::Hidden),
            AttributePresence::None
        );
        assert_eq!(
            summary.presence(AttributeKind::System),
            AttributePresence::Mixed
        );
        assert_eq!(
            summary.presence(AttributeKind::Archive),
            AttributePresence::Mixed
        );
    }
}
