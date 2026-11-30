//! Маски имён для выделения файлов.
//!
//! Поддержка минимальная и предсказуемая: `*` — любая последовательность,
//! `?` — один символ. Несколько масок разделяются `;` или `,`. Сравнение
//! без учёта регистра, как в Проводнике Windows.

/// Совпадает ли имя с одной маской.
pub fn matches(name: &str, mask: &str) -> bool {
    let mask = mask.trim();
    if mask.is_empty() {
        return false;
    }
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let mask: Vec<char> = mask.to_lowercase().chars().collect();

    let (mut name_ix, mut mask_ix) = (0, 0);
    let mut star: Option<usize> = None;
    let mut star_name_ix = 0;

    while name_ix < name.len() {
        match mask.get(mask_ix) {
            Some('*') => {
                star = Some(mask_ix);
                mask_ix += 1;
                star_name_ix = name_ix;
            }
            Some('?') => {
                name_ix += 1;
                mask_ix += 1;
            }
            Some(c) if *c == name[name_ix] => {
                name_ix += 1;
                mask_ix += 1;
            }
            _ => {
                let Some(star_ix) = star else {
                    return false;
                };
                star_name_ix += 1;
                mask_ix = star_ix + 1;
                name_ix = star_name_ix;
            }
        }
    }

    mask[mask_ix..].iter().all(|c| *c == '*')
}

/// Совпадает ли имя хотя бы с одной маской из строки `a;b,c`.
pub fn matches_any(name: &str, masks: &str) -> bool {
    masks.split([';', ',']).any(|mask| matches(name, mask))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_match_names() {
        assert!(matches("report.txt", "*.txt"));
        assert!(matches("report.txt", "report.*"));
        assert!(matches("report.txt", "rep?rt.txt"));
        assert!(matches("a-long-name.log", "a*log"));
        assert!(matches("REPORT.TXT", "*.txt"));
        assert!(!matches("report.txt", "*.rs"));
        assert!(!matches("report.txt", "report?.txt"));
    }

    #[test]
    fn star_matches_everything_and_empty_mask_matches_nothing() {
        assert!(matches("anything", "*"));
        assert!(matches("", "*"));
        assert!(!matches("anything", ""));
        assert!(!matches("anything", "   "));
    }

    #[test]
    fn semicolon_and_comma_split_masks() {
        assert!(matches_any("photo.png", "*.jpg;*.png"));
        assert!(matches_any("photo.png", "*.jpg, *.png"));
        assert!(!matches_any("photo.gif", "*.jpg; *.png"));
    }

    #[test]
    fn question_mark_requires_exactly_one_character() {
        assert!(matches("a", "?"));
        assert!(!matches("", "?"));
        assert!(matches("abc", "a?c"));
    }
}
