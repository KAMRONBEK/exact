//! Admission row accounting and source-kind classification.

use crate::support::{self, Lower};
use alloc::collections::BTreeMap;
use exact_plan::Plan;

#[cfg(not(any(exact_core_no_std, exact_core_product)))]
impl crate::native_tables::NativeTables {
    /// An authored test in a UIKit scene that has no device.
    #[cfg(any(not(exact_native), not(exact_core_product)))]
    pub const SILENT_UIKIT_TEST: Self = {
        let mut tables = Self::UIKIT_TEST.silent();
        tables.preview = true;
        tables
    };

    pub const fn silent(mut self) -> Self {
        if self.host.is_none() {
            self.host = Some(crate::AdmissionHost::Portable);
        }
        self.sequence_observer = true;
        self
    }

    pub(super) fn sequence_metadata(&self, key: &str) -> bool {
        self.sequence_observer
            && (key == "table.sequences"
                || key.starts_with("sequences.")
                || self.preview
                    && matches!(
                        key,
                        "table.sounds" | "command.share" | "command.requestMIDIAccess"
                    ))
    }
}

impl crate::Links {
    /// A device-free sequence records commands and refuses those that require a device.
    pub const fn silent_sequence(&self) -> bool {
        #[cfg(not(any(exact_core_no_std, exact_core_product)))]
        if let Some(native) = self.native {
            return native.preview && native.sequence_observer;
        }
        false
    }

    fn controls_support<const SELECT: u32>(
        &self,
        (kind, name): (&str, &str),
        host: crate::AdmissionHost,
    ) -> bool {
        // Host controls cannot replace a missing style link or presenter.
        match kind {
            "style" => match name {
                // Tests read these from a style snapshot, where no host draws them.
                "text_stroke_width" | "text_stroke_color" | "text_shadow" | "filter" => {
                    cfg!(not(exact_core_product)) && self.native.is_some_and(|n| n.style_snapshot)
                }
                "value-unlinked" | "outline_style" | "rotate" | "rotate_axis" | "user_select"
                | "writing_mode" => false,
                _ => true,
            },
            "prop" => name != "native-tables-unlinked",
            "value" => match name {
                // Tests read these from a style snapshot, where no host draws them.
                "style.outline_style" | "style.transform" => {
                    self.native.is_some_and(|n| n.style_snapshot)
                        && self.product.is_none()
                        && host == crate::AdmissionHost::Portable
                        && !crate::native_tables::uikit_scene(host, self.style_column)
                }
                #[cfg(any(not(exact_core_product), exact_vector_clips, exact_inset_clip))]
                "style.clip_path" | "style.svg_mask" => false,
                #[cfg(any(not(exact_core_product), exact_vector_gradients))]
                "style.stop_color" | "style.stop_opacity" => false,
                "style.scroll_behavior"
                | "style.visibility"
                | "style.filter"
                | "style.text_stroke"
                | "style.text_shadow"
                | "style.shadow_clip"
                | "style.shadow_pair"
                | "style.layout_transition"
                | "style.press_haptic"
                | "style.rotate"
                | "style.rotate_axis"
                | "style.transform_origin"
                | "style.user_select" => false,
                // An open tag can select a description whose margins the host cannot supply.
                "prop.semanticTag" | "prop.semanticTag.dl" | "prop.semanticTag.dd" => {
                    SELECT & crate::PROPERTY_WORDS == 0
                }
                _ => name.starts_with("style.") || name.starts_with("prop."),
            },
            "handlers" => name.starts_with("event."),
            "completion" => name.starts_with("timers."),
            "style-binding" | "node" | "nodes" | "timers" | "list" | "resources" | "table"
            | "theme" => true,
            // The region builder already accounted for host controls.
            _ => false,
        }
    }

    pub(super) fn supports<const DATA: bool, const SELECT: u32>(
        &self,
        key: &str,
        lookup: &impl Fn(&str) -> Option<Lower>,
        routed: bool,
        controls: Option<crate::AdmissionHost>,
    ) -> bool {
        if let Some(name) = key.strip_prefix("opcode.") {
            return (self.opcodes)(name);
        }
        if lookup(key).is_some()
            || (DATA && support::MUTATION_WORK.contains(&key))
            || (routed && key == "command.openWindow")
        {
            return true;
        }
        let Some(row) = key.split_once('.') else {
            return false;
        };
        if key != support::VISIBILITY_KEY
            && controls.is_some_and(|host| self.controls_support::<SELECT>(row, host))
        {
            return true;
        }
        let Some(data) = self.data.filter(|_| DATA) else {
            return false;
        };
        let facts = data.host_facts.is_some();
        match row {
            #[cfg(not(any(exact_core_no_std, exact_core_product)))]
            ("resource" | "completion", "exactTransport" | "exactMIDI") => {
                facts && self.silent_sequence()
            }
            ("resource" | "completion", "exactViewport") => data.viewport.is_some(),
            ("resource" | "completion", "exactGeometry" | "exactNativeChain") => {
                data.geometry.is_some()
            }
            ("resource" | "completion", "exactSurface") => facts || data.terminal_surface.is_some(),
            (
                "resource" | "completion",
                "exactTime"
                | "exactDelivery"
                | "exactActivities"
                | "exactPage"
                | exact_plan::PLACED_WIDGETS
                | exact_plan::FRAMES,
            ) => facts,
            ("send" | "completion", "startActivity" | "updateActivity" | "endActivity") => facts,
            ("resource" | "completion", "exactAccount")
            | ("send" | "completion", "exactSignIn" | "exactSignOut") => {
                data.accounts.is_some() || data.public_account
            }
            _ => false,
        }
    }
}

pub(crate) struct Sources<'a>(BTreeMap<&'a str, &'static str>);

impl<'a> Sources<'a> {
    pub(crate) fn new(p: &'a Plan) -> Self {
        let mut kinds = BTreeMap::new();
        for f in &p.fetches {
            kinds.insert(p.str(p.sources[f.source.0 as usize].name), "fetches");
        }
        for m in &p.modules {
            // App providers use the ordinary request/reply carrier. Their
            // package row still excludes them from the JavaScript directory.
            if !m.live && p.str(m.package).starts_with("local/") {
                continue;
            }
            let kind = if m.live { "modules.live" } else { "modules" };
            kinds.insert(p.str(p.sources[m.source.0 as usize].name), kind);
        }
        Self(kinds)
    }

    pub(crate) fn kind<'b>(&self, source: &'b str) -> &'b str {
        if exact_plan::host_owned_source(source) {
            source
        } else {
            self.0.get(source).copied().unwrap_or("sources")
        }
    }
}
