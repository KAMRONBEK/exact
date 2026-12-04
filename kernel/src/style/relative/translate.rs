//! Retained viewport-relative `translate` and `:active translate` lengths
//! (LLP 1001 §1, LLP 1123 D5).

use super::LengthSpec;
use crate::{StyleId, StyleProps, StyleValueError, Vec2, ViewportUnit};

/// One axis of a retained viewport-relative `translate` or `:active translate`
/// length (LLP 1001 §1, LLP 1123 D5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TranslateLength {
    /// Fixed pixels on this axis.
    Points(f32),
    /// A single non-container viewport unit (`vw`..`dvh`).
    Viewport(ViewportUnit, f32),
}

impl TranslateLength {
    /// Whether this axis reads a viewport dimension.
    pub fn reads_viewport(self) -> bool {
        matches!(self, Self::Viewport(..))
    }

    /// Whether this axis's viewport basis changed between `old` and `new`.
    pub(crate) fn reads_viewport_change(self, old: &crate::Env, new: &crate::Env) -> bool {
        matches!(self, Self::Viewport(u, _) if u.basis(old) != u.basis(new))
    }

    /// Resolve this axis to pixels under `env`.
    pub fn px(self, env: &crate::Env) -> f32 {
        match self {
            Self::Points(px) => px,
            Self::Viewport(u, n) => u.resolve_px(n, env),
        }
    }
}

impl StyleProps {
    /// Write resolved pixel offsets for `Translate` or `PressTranslate`,
    /// retaining its `LengthSpec::Translate`. Returns `false` if unchanged.
    pub(crate) fn set_resolved_vec2(&mut self, id: StyleId, v: Vec2) -> bool {
        debug_assert!(matches!(id, StyleId::Translate | StyleId::PressTranslate));
        if !v.x.is_finite() || !v.y.is_finite() {
            return false;
        }
        let had = self.mask.has(id);
        let slot = match id {
            StyleId::Translate => &mut self.translate,
            StyleId::PressTranslate => &mut self.press_translate,
            _ => return false,
        };
        if had && *slot == v {
            return false;
        }
        *slot = v;
        self.mask.set(id);
        true
    }

    /// Set `Translate` or `PressTranslate` with retained viewport lengths
    /// (LLP 1001 §1), storing provisional px at CSS's unset viewport until the
    /// kernel resolves against `env`.
    pub fn set_viewport_translate(
        &mut self,
        id: StyleId,
        axes: [TranslateLength; 2],
    ) -> Result<(), StyleValueError> {
        if !matches!(id, StyleId::Translate | StyleId::PressTranslate) {
            return Err(StyleValueError::WrongKind {
                style: id,
                expected: "Translate or PressTranslate",
            });
        }
        for axis in axes {
            let valid = match axis {
                TranslateLength::Points(px) => px.is_finite(),
                TranslateLength::Viewport(u, n) => !u.is_container() && n.is_finite(),
            };
            if !valid {
                return Err(StyleValueError::WrongKind {
                    style: id,
                    expected: "finite px or non-container viewport lengths",
                });
            }
        }
        let env = crate::Env::default();
        let provisional = Vec2 {
            x: axes[0].px(&env),
            y: axes[1].px(&env),
        };
        match id {
            StyleId::Translate => self.translate = provisional,
            StyleId::PressTranslate => self.press_translate = provisional,
            _ => unreachable!(),
        }
        let retained = axes
            .iter()
            .any(|a| a.reads_viewport())
            .then_some(LengthSpec::Translate(axes));
        self.relative.put(id, retained);
        self.mask.set(id);
        Ok(())
    }
}
