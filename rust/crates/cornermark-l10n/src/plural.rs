//! CLDR cardinal plural categories, hand-written per language as the Swift app has them
//! (`Sources/CornermarkL10n/PluralRules.swift`), so the port picks the same forms.

use crate::Language::{self, *};

/// A CLDR plural category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PluralCategory {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

impl PluralCategory {
    pub const ALL: [PluralCategory; 6] = [Self::Zero, Self::One, Self::Two, Self::Few, Self::Many, Self::Other];

    /// The catalog's name for it: `zero`, `one`, `two`, `few`, `many`, `other`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::Two => "two",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }

    pub fn from_name(name: &str) -> Option<PluralCategory> {
        Self::ALL.into_iter().find(|c| c.as_str() == name)
    }
}

impl Language {
    /// The CLDR cardinal plural category of the whole number `n`. Counts in the interface are
    /// never fractional, so only the integer branches of each rule are written out.
    pub fn plural_category(self, n: i64) -> PluralCategory {
        use PluralCategory::*;
        let i = n.unsigned_abs();
        let (mod10, mod100) = (i % 10, i % 100);
        let millions = i != 0 && i.is_multiple_of(1_000_000);
        match self {
            Id | Ja | Ko | Ms | Th | Vi | ZhHans | ZhHant => Other,
            En | Bg | Da | De | El | Fi | Hu | Nb | Nl | Sv | Ta | Tr => {
                if i == 1 {
                    One
                } else {
                    Other
                }
            }
            Es | It | Ca | PtPt => {
                if i == 1 {
                    One
                } else if millions {
                    Many
                } else {
                    Other
                }
            }
            Fr | PtBr => {
                if i <= 1 {
                    One
                } else if millions {
                    Many
                } else {
                    Other
                }
            }
            Bn | Fa | Hi => {
                if i <= 1 {
                    One
                } else {
                    Other
                }
            }
            Fil => {
                if matches!(mod10, 4 | 6 | 9) {
                    Other
                } else {
                    One
                }
            }
            He => match i {
                1 => One,
                2 => Two,
                _ => Other,
            },
            Ar => match (i, mod100) {
                (0, _) => Zero,
                (1, _) => One,
                (2, _) => Two,
                (_, 3..=10) => Few,
                (_, 11..=99) => Many,
                _ => Other,
            },
            Cs | Sk => match i {
                1 => One,
                2..=4 => Few,
                _ => Other,
            },
            Pl => {
                if i == 1 {
                    One
                } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                    Few
                } else {
                    Many
                }
            }
            Ru | Uk | Hr | Sr => {
                if mod10 == 1 && mod100 != 11 {
                    One
                } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                    Few
                } else if matches!(self, Ru | Uk) {
                    Many
                } else {
                    Other
                }
            }
            Ro => {
                if i == 1 {
                    One
                } else if i == 0 || (1..=19).contains(&mod100) {
                    Few
                } else {
                    Other
                }
            }
        }
    }

    /// The categories a translation must spell out: every one a whole number can reach, plus
    /// `other`, which is always the fallback. In [`PluralCategory`] order.
    pub fn required_plural_categories(self) -> Vec<PluralCategory> {
        let mut seen = vec![PluralCategory::Other];
        for n in (0..=1_000).chain([1_000_000, 2_000_000, 10_000_000]) {
            let c = self.plural_category(n);
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
        seen.sort();
        seen
    }
}
