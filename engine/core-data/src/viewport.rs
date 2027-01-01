//! Synchronous viewport resources observe the destination record at the host's sample.
use super::{Plan, TypeKind, TypesId, Value};
use alloc::vec::Vec;
use exact_core::layout_seam::{LayoutEnv, SegmentRect, ViewportFold};
use exact_plan::pointers::{keywords, Pointers};
use exact_plan::Items;

/// Android uses the browser's dynamic range bit for its font scale preference.
/// Native viewport samples always report standard dynamic range.
pub const ANDROID_LARGE_TEXT: u32 = 1 << 10;

/// Complete host viewport sample observed synchronously by `exactViewport()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub points: [f32; 2],
    pub safe_area: [f32; 4],
    pub keyboard_height: f32,
    pub preferences: u32,
    pub fold: ViewportFold,
    /// Only iOS maps the host body font to a Dynamic Type category.
    pub ios_accessibility_text_size: Option<bool>,
}

impl Default for Sample {
    fn default() -> Self {
        Self::from_points([0.0, 0.0])
    }
}

impl Sample {
    pub fn with_host_body(mut self, ios: bool, points: f32) -> Self {
        // The first accessibility category uses a 28 point preferred body font.
        self.ios_accessibility_text_size = ios.then_some(points >= 28.);
        self
    }

    pub fn resize(&mut self, next: Self, host: f32) -> Option<Self> {
        let next = next.with_host_body(self.ios_accessibility_text_size.is_some(), host);
        (*self != next).then(|| core::mem::replace(self, next))
    }

    pub const fn from_points(points: [f32; 2]) -> Self {
        Self {
            points,
            safe_area: [0.0; 4],
            keyboard_height: 0.0,
            preferences: 0,
            fold: ViewportFold::continuous(),
            ios_accessibility_text_size: None,
        }
    }

    pub const fn from_env(env: &LayoutEnv) -> Self {
        Self {
            points: env.viewport,
            safe_area: env.safe_area,
            keyboard_height: env.keyboard_height,
            preferences: 0,
            fold: env.fold,
            ios_accessibility_text_size: None,
        }
    }
}

pub type Project = fn(&Plan, TypesId, &Sample) -> Option<Value>;

// One field loop serves every record reader. The caller owns the stack budget.
#[inline(never)]
fn build_record<const N: usize>(
    fields: exact_plan::FieldsRange,
    build: &mut dyn FnMut(exact_plan::FieldsId) -> Option<Value>,
) -> Option<Value> {
    let count = fields.len as usize;
    if count == 0 {
        return Some(Value::Record(Items::default()));
    }
    let mut scratch = [const { Value::Unit }; N];
    if let Some(slots) = scratch.get_mut(..count) {
        for (slot, index) in slots.iter_mut().zip(fields.iter()) {
            *slot = build(index)?;
        }
        return Some(Value::Record(Items::from(&*slots)));
    }
    let mut out = Vec::with_capacity(count);
    for index in fields.iter() {
        out.push(build(index)?);
    }
    Some(Value::record(out))
}

pub(crate) fn collect_record<const N: usize>(
    fields: exact_plan::FieldsRange,
    mut build: impl FnMut(exact_plan::FieldsId) -> Option<Value>,
) -> Option<Value> {
    build_record::<N>(fields, &mut build)
}

/// Read and validate a record in declaration order. `N` bounds stack scratch.
pub fn project_record<const N: usize>(
    plan: &Plan,
    ty: TypesId,
    mut read: impl FnMut(&str, TypesId) -> Option<Value>,
) -> Option<Value> {
    checked_record::<N>(plan, ty, &mut read)
}

#[inline(never)]
fn checked_record<const N: usize>(
    plan: &Plan,
    ty: TypesId,
    read: &mut dyn FnMut(&str, TypesId) -> Option<Value>,
) -> Option<Value> {
    let record = plan.type_(ty);
    let members = (record.kind == TypeKind::Record).then_some(record.fields)?;
    collect_record::<N>(members, |index| {
        let field = plan.field(index);
        read(plan.str(field.name), field.ty).filter(|v| v.conforms(plan, field.ty))
    })
}

fn project_segment(plan: &Plan, ty: TypesId, seg: SegmentRect) -> Option<Value> {
    project_record::<4>(plan, ty, |name, _| {
        Some(match name {
            "x" => Value::Number(f64::from(seg.x)),
            "y" => Value::Number(f64::from(seg.y)),
            "width" => Value::Number(f64::from(seg.width)),
            "height" => Value::Number(f64::from(seg.height)),
            _ => return None,
        })
    })
}

/// A native window has no page zoom, so what is visible is the window itself.
fn project_visual(plan: &Plan, ty: TypesId, [width, height]: [f32; 2]) -> Option<Value> {
    project_record::<5>(plan, ty, |name, _| {
        Some(Value::Number(match name {
            "width" => width.into(),
            "height" => height.into(),
            "offsetLeft" | "offsetTop" => 0.0,
            "scale" => 1.0,
            _ => return None,
        }))
    })
}

fn project_segments(plan: &Plan, list_ty: TypesId, fold: &ViewportFold) -> Option<Value> {
    let list = plan.type_(list_ty);
    if list.kind != TypeKind::List {
        return None;
    }
    let elem = list.elem?;
    let active = fold.active_segments();
    if plan.list_length_violation(list_ty, active.len()).is_some() {
        return None;
    }
    let mut stack = [const { Value::Unit }; 4];
    for (slot, &seg) in stack.iter_mut().zip(active.iter()) {
        *slot = project_segment(plan, elem, seg)?;
    }
    Some(Value::List(Items::from(&stack[..active.len()])))
}

pub fn project(plan: &Plan, ty: TypesId, sample: &Sample) -> Option<Value> {
    let record = plan.type_(ty);
    if record.kind != TypeKind::Record {
        return None;
    }
    let [width, height] = sample.points;
    let [safe_top, safe_right, safe_bottom, safe_left] = sample.safe_area;
    let prefs = sample.preferences as usize;
    let posture = if sample.fold.posture == 1 {
        "folded"
    } else {
        "continuous"
    };
    // Only a test sets the pointer bits of plan analysis's Preferences.
    let finger = cfg!(not(exact_core_product)) && prefs & 32 != 0;
    let phone = finger || cfg!(any(target_os = "ios", target_os = "android"));
    let pointers = Pointers::read(sample.preferences, phone);
    let (pointer, hover) = keywords(pointers.touch);
    // The display-mode bits of plan analysis's Preferences.
    let fullscreen = (prefs >> 11) & 7 == 2;
    let display = if fullscreen {
        "fullscreen"
    } else if cfg!(target_os = "ios") {
        "standalone"
    } else {
        "browser"
    };
    collect_record::<26>(record.fields, |index| {
        let field = plan.field(index);
        let name = plan.str(field.name);
        if name == "segments" {
            return project_segments(plan, field.ty, &sample.fold);
        }
        if name == "visualViewport" {
            return project_visual(plan, field.ty, sample.points);
        }
        let value = match name {
            "width" => Value::Number(width.into()),
            "height" => Value::Number(height.into()),
            "devicePixelRatio" => Value::NONE,
            "keyboardHeight" => Value::Number(f64::from(sample.keyboard_height)),
            "safeAreaTop" => Value::Number(f64::from(safe_top)),
            "safeAreaRight" => Value::Number(f64::from(safe_right)),
            "safeAreaBottom" => Value::Number(f64::from(safe_bottom)),
            "safeAreaLeft" => Value::Number(f64::from(safe_left)),
            // Same wire bits as plan analysis's Preferences, without linking
            // the compiler's viewport analysis into a generated product.
            "screenReader" => Value::str(["unknown", "off", "unknown", "on"][(prefs >> 17) & 3]),
            "prefersReducedMotion" => Value::Bool(prefs & 1 != 0),
            #[cfg(any(not(exact_core_product), exact_resource_usage))]
            "prefersReducedResourceUsage" => Value::Bool(prefs & (1 << 25) != 0),
            "prefersReducedTransparency" => Value::Bool(prefs & 2 != 0),
            "prefersContrast" => {
                Value::str(["no-preference", "more", "less", "custom"][(prefs >> 2) & 3])
            }
            "differentiateWithoutColor" => Value::Bool(prefs & (1 << 19) != 0),
            "showBorders" => Value::Bool(prefs & (1 << 20) != 0),
            "prefersColorScheme" => Value::str(if prefs & 16 != 0 { "dark" } else { "light" }),
            "colorGamut" => Value::str("srgb"),
            "dynamicRange" => Value::str("standard"),
            "displayMode" => Value::str(display),
            "fullscreen" => Value::Bool(fullscreen),
            #[cfg(any(not(exact_core_product), exact_mac_sidebar_list))]
            "@sidebarSmall" => Value::Bool(prefs & (1 << 27) != 0),
            #[cfg(any(not(exact_core_product), exact_mac_sidebar_list))]
            "@sidebarLarge" => Value::Bool(prefs & (1 << 29) != 0),
            #[cfg(any(
                not(exact_core_product),
                exact_glass_availability,
                not(any(target_os = "ios", target_os = "macos"))
            ))]
            "liquidGlassAvailable" => Value::Bool(prefs & (1 << 28) != 0),
            "arrangementAvailable" => Value::Bool(sample.preferences & (1 << 31) != 0),
            "devicePosture" => Value::str(posture),
            "horizontalViewportSegments" => Value::Number(f64::from(sample.fold.cols.max(1))),
            "verticalViewportSegments" => Value::Number(f64::from(sample.fold.rows.max(1))),
            "pointer" => Value::str(pointer),
            "hover" => Value::str(hover),
            "anyPointer" => {
                let kinds = [Value::str("coarse"), Value::str("fine")];
                let from = usize::from(!pointers.coarse);
                let to = 1 + usize::from(pointers.fine);
                Value::List(Items::from(&kinds[from..to]))
            }
            "anyHover" => Value::str(keywords(!pointers.fine).1),
            "update" => Value::str("fast"),
            "accessibilityTextSize" => match plan.type_(field.ty).kind {
                TypeKind::Bool => Value::Bool(sample.ios_accessibility_text_size.unwrap_or(
                    cfg!(any(not(exact_core_product), exact_android_large_text))
                        && sample.preferences & ANDROID_LARGE_TEXT != 0,
                )),
                TypeKind::Number => Value::Number(1.0),
                _ => Value::str("normal"),
            },
            "gpuTier" => Value::str("unknown"),
            // A product links these for a host that reports the turn.
            #[cfg(any(not(exact_core_product), exact_screen_turn))]
            "orientationType" => {
                Value::str(exact_plan::orientation::screen_type(sample.preferences))
            }
            #[cfg(any(not(exact_core_product), exact_screen_turn))]
            "orientationAngle" => {
                Value::Number(exact_plan::orientation::screen_angle(sample.preferences).into())
            }
            _ => return None,
        };
        value.conforms(plan, field.ty).then_some(value)
    })
}

/// Split queries share the viewport transaction, including its first evaluation and rollback.
pub fn project_splits(plan: &Plan, ty: TypesId, sample: &Sample) -> Option<Value> {
    use exact_core::layout_seam::Constraints;
    use exact_core_eval::routes::{SplitSpec, ViewportGeometry};

    let record = plan.type_(ty);
    if plan.str(record.name) != Plan::SPLIT_READ {
        return project(plan, ty, sample);
    }
    if record.kind != TypeKind::Record || record.fields.len != 1 || plan.router.is_none() {
        return None;
    }
    collect_record::<1>(record.fields, |id| {
        let field = plan.field(id);
        let index = plan.str(field.name).parse::<usize>().ok()?;
        let row = plan.route_splits.get(index)?;
        let split = SplitSpec {
            route: row.route.0 as usize,
            width: row.width,
            min_width: row.min_width,
            min_pane: row.min_pane,
            max_pane: row.max_pane,
        };
        let [w, h] = sample.points;
        let width = Constraints::from_points(w, h).map_or(0, |c| (c.width / 64) as u32);
        let geometry = ViewportGeometry::for_split(width, sample.fold.cols, sample.preferences);
        (plan.type_(field.ty).kind == TypeKind::Bool).then(|| Value::Bool(!split.is_open(geometry)))
    })
}
