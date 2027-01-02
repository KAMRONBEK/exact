//! Target-host plan-admission diagnostics with source ranges for native checks and builds.

use exact_core_plan::{AdmissionSite, BindingKey};
use exact_diag::{ids, Applicability, Diagnostic, Fix, Range};
use exact_op::Outcome;
use exact_plan::Plan;
use exact_schema::StyleId;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) struct AdmissionContext<'a> {
    pub plan: &'a Plan,
    pub map: &'a contract::SourceMap,
    pub cwd: &'a Path,
    pub host: &'a str,
}

pub(super) type Sites = BTreeMap<String, BTreeSet<AdmissionSite>>;

pub(super) fn read_entry(root: &Path) -> std::io::Result<String> {
    let path = root.join("app.ts").canonicalize()?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(std::io::Error::other(
            "keep app.ts inside the app directory",
        ));
    }
    std::fs::read_to_string(path)
}

pub(super) fn android_queries(
    ctx: &AdmissionContext<'_>,
    request: &exact_op::Request,
    pack: bool,
    origin: bool,
) -> Result<bool, String> {
    if exact_android_tool::app_code::present(ctx.map.compiled_app_root()) {
        return Ok(false);
    }
    if let Some((manifest, _)) = ctx.map.admitted_manifest() {
        let standalone = !pack
            && request.flags.get("export-host-pack") != Some(&true)
            && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none()
            && !(cfg!(windows) && request.verb == "build");
        return exact_android_tool::queries::select(
            ctx.map.compiled_app_root(),
            manifest,
            ctx.plan,
            standalone,
            origin,
        )
        .map(|queries| queries.is_some());
    }
    Ok(false)
}

pub(super) fn release_inputs(
    ctx: &AdmissionContext<'_>,
    origin: bool,
    android_queries: bool,
) -> Option<Diagnostic> {
    let root = ctx.map.compiled_app_root();
    let manifest = ctx.map.admitted_manifest().map(|(m, _)| m);
    if ctx.host == "linux" {
        return super::linux::release_manifest(root);
    }
    // admit_ios_collection already checks providers. Android checks a collection as an ordinary plan.
    if origin || root.join("app.ts").is_file() || !exact_core_plan::has_app_sources(ctx.plan) {
        return None;
    }
    let message = match ctx.host {
        "ios" => {
            if manifest
                .is_some_and(|m| exact_apple_tool::build::queries::package(root, m).is_some())
            {
                return None;
            }
            let message =
                exact_apple_tool::build::actor::check_module(ctx.plan, ctx.map, true).err()?;
            if root.join("app.ibc").is_file() {
                return Some(Diagnostic::new(ids::CHECK_FINDING, message));
            }
            message
        }
        "android" if !android_queries => {
            if exact_android_tool::app_code::present(root) {
                return None;
            }
            // The APK stage gets app.ibc only from compiling app.ts.
            let sources = exact_core_plan::app_sources(ctx.plan).join(", ");
            format!("Android app sources require nonempty assets/app.ibc. Export {sources} from app.ts beside app.contract.")
        }
        _ => return None,
    };
    let names = exact_core_plan::app_source_names(ctx.plan).collect::<BTreeSet<_>>();
    let sites = ctx
        .plan
        .sources
        .iter()
        .filter(|s| names.contains(ctx.plan.str(s.name)))
        .map(|s| AdmissionSite::ModuleSource(s.name))
        .collect();
    Some(host_finding(
        message,
        None,
        None,
        mapped_ranges(ctx, &sites),
    ))
}

pub(super) fn check_module(
    plan: &Plan,
    map: &contract::SourceMap,
    release: bool,
    bundles: Option<&mut exact_apple_tool::build::extensions::Bundles>,
) -> Result<(), String> {
    match bundles {
        Some(bundles) => bundles.check_module(plan, map, release),
        None => exact_apple_tool::build::actor::check_module(plan, map, release),
    }
}

/// Check grants before invoking the compiler so a refusal keeps its source
/// range even on a machine without the TypeScript tools.
pub(super) fn app_module(
    ctx: &AdmissionContext<'_>,
    request: &exact_op::Request,
    bundles: Option<&mut exact_apple_tool::build::extensions::Bundles>,
) -> Option<Diagnostic> {
    if !matches!(ctx.host, "ios" | "android" | "preview")
        || !exact_core_plan::has_app_sources(ctx.plan)
    {
        return None;
    }
    let root = ctx.map.compiled_app_root();
    let entry = root.join("app.ts");
    if !entry.is_file() {
        return None;
    }
    let file = rel_display(ctx.cwd, &entry.to_string_lossy());
    let source = match read_entry(root) {
        Ok(source) => source,
        Err(e) => return Some(Diagnostic::new(ids::CHECK_FINDING, format!("{file}: {e}"))),
    };
    if let Err(error) = exact_js_ts_build::check_app_grants(&source) {
        let range = Range::in_text(file, &source, error.range.start, error.range.end);
        return Some(
            Diagnostic::new(ids::CHECK_FINDING, error.message)
                .actual("contract-ts-grants")
                .range(range),
        );
    }
    // `check_standalone` already requires the compiler for a data actor.
    if !matches!(ctx.host, "ios" | "android")
        || request.verb != "check"
        || ctx
            .map
            .admitted_manifest()
            .is_some_and(|(m, _)| !m.data_actor().is_empty())
    {
        return None;
    }
    if let Err(e) = exact_js_ts_build::Tools::resolve() {
        let message = format!(
            "Skipped compiling app.ts. A build for {} requires the TypeScript tools. {e}",
            ctx.host
        );
        return Some(Diagnostic::new(ids::CHECK_WARNING, message).actual(e.code()));
    }
    let release = request.flags.get("release") == Some(&true);
    let sources = exact_core_plan::app_sources(ctx.plan);
    let host = if ctx.host == "android" {
        exact_library_build::Host::Android
    } else {
        exact_library_build::Host::Ios
    };
    if exact_library_build::check_all_sources(root, host, &sources).is_err() {
        // The check of the compiled code reports which file answers what.
        return None;
    }
    let message = if ctx.host == "android" {
        exact_apple_tool::build::actor::check_android_module(ctx.plan, ctx.map, release).map(drop)
    } else {
        check_module(ctx.plan, ctx.map, release, bundles)
    }
    .err()?;
    Some(Diagnostic::new(ids::CHECK_FINDING, message))
}

/// The tools that an Android build of this app needs and this computer lacks. An Android build
/// runs `exact-ts-build` for any `app.ts`, also one that no source names.
pub(super) fn android_tools(ctx: &AdmissionContext<'_>, verb: &str) -> Vec<Diagnostic> {
    // Windows builds an Android app in another way, and none with an app.ts.
    if cfg!(windows) || ctx.host != "android" || verb != "check" {
        return Vec::new();
    }
    let root = ctx.map.compiled_app_root();
    let entry = root.join("app.ts").is_file();
    let driver = entry.then(contract::ts_driver).and_then(Result::err);
    let gradle = exact_android_tool::missing_gradle(ctx.plan, root).map(|e| (e, "gradle".into()));
    let missing = driver.map(|e| (e.message, e.id)).into_iter().chain(gradle);
    let warning = |(why, id): (String, String)| {
        let message = format!("An Android build of this app will stop. {why}");
        Diagnostic::new(ids::CHECK_WARNING, message).actual(id)
    };
    missing.map(warning).collect()
}

pub(super) fn check_source_fix(host: &str) -> Fix {
    Fix::command(
        "Check the source for this host",
        Applicability::None,
        ["exact", "check", host, "--json"],
    )
}

pub(super) fn source_finding(host: &str, message: String) -> Outcome {
    Outcome::refused(vec![
        Diagnostic::new(ids::CHECK_FINDING, message).fix(check_source_fix(host))
    ])
}

pub(super) const FIXED_REPAIR: &str = r#"`position="fixed"` is drawn on the web and in Linux windows only. Pin the box with `position="absolute"` directly inside a viewport-sized root and put the scrolling content in a `scroll` beside it."#;

const FORMAT_REPAIR: &str = "Remove `format` here and edit the Markdown source directly, or keep formatting commands in an entry for the web, iOS, macOS, Android or Linux.";

const DROP_ACCEPT: &str = "value.prop.dropAccept";

/// What the links of a Linux window lack when that is why it refused the plan, and where.
pub(super) fn linux_missing(
    plan: &Plan,
    message: &str,
) -> Option<(BTreeMap<String, usize>, Sites)> {
    use exact_linux_api as linux;
    let windows = [
        linux::window_links(plan),
        linux::providers::links(plan),
        linux::account::links(plan),
    ];
    let open = [(true, false), (false, false), (true, true), (false, true)];
    let links = open.into_iter().flat_map(|(opens, drawn)| {
        let windows = windows.map(|links| linux::opened(plan, links, opens, drawn));
        windows
            .into_iter()
            .chain([linux::delivery::live_links(drawn)])
    });
    links.into_iter().find_map(|links| {
        let mut sites = Sites::new();
        let missing = links
            .admit_with_sites(plan, |id, key| {
                sites.entry(key.to_owned()).or_default().insert(id);
            })
            .ok()?
            .missing;
        (!missing.is_empty() && linux::unsupported(&missing) == message).then_some((missing, sites))
    })
}

/// Report the refusals that name their places, or expand the link refusal the presenter actually
/// returned. An earlier packaging error (for example an invalid app id) keeps its own diagnostic.
pub(super) fn linux_findings(
    ctx: &AdmissionContext<'_>,
    refusals: &exact_linux_api::Refusals,
    findings: &mut Vec<Diagnostic>,
) -> bool {
    use exact_linux_api as linux;
    let plan = ctx.plan;
    let Some((missing, mut sites)) = linux_missing(plan, refusals) else {
        return push_placed(ctx, refusals, findings);
    };
    if let Some(drops) = sites.get_mut(DROP_ACCEPT) {
        // Admission names the `drop` handler, and the repair is for the attribute beside it.
        *drops = std::mem::take(drops)
            .into_iter()
            .map(|site| {
                let AdmissionSite::Handler(node, _) = site else {
                    return site;
                };
                let mut bindings = plan.node(node).bindings.iter();
                bindings
                    .find(|&id| plan.binding(id).is_prop(exact_schema::PropId::DropAccept))
                    .map_or(site, |id| AdmissionSite::NodeBinding(node, id))
            })
            .collect();
    }
    push_admission_missing(
        ctx,
        &missing,
        &sites,
        |key, _, _| {
            let remove = || format!("Remove `{key}` from the Linux entry.");
            if key == "value.style.fit" {
                return Some(LINUX_TEXT_FIT_REPAIR.into());
            }
            if key == "command.hideWindow" {
                return Some(format!("{} {}", remove(), linux::HIDE_REPAIR));
            }
            if key == "command.openURL" {
                return Some(format!("{} {}", remove(), linux::OPEN_REPAIR));
            }
            if key == "value.style.text_stroke" {
                return exact_apple_tool::admit::format_refusal_guidance(key).1;
            }
            if key == "command.openURL.reply" {
                return Some(linux::OPEN_REPLY_REPAIR.into());
            }
            if key == DROP_ACCEPT {
                return Some(linux::DROP_REPAIR.into());
            }
            if key == linux::videos::CONTROLS {
                return Some(linux::videos::CONTROLS_REPAIR.into());
            }
            binding_repair(key).is_none().then(remove)
        },
        findings,
    );
    // The app was refused before anyone looked at its videos.
    push_placed(ctx, &linux::videos::refusals(plan), findings);
    true
}

/// Reports the refusals that name their places, and answers whether there is one.
fn push_placed(
    ctx: &AdmissionContext<'_>,
    refusals: &exact_linux_api::Refusals,
    findings: &mut Vec<Diagnostic>,
) -> bool {
    let placed = refusals.list().iter().filter(|r| !r.sites.is_empty());
    let before = findings.len();
    findings.extend(placed.map(|refusal| {
        let video = |site: &AdmissionSite| match site {
            AdmissionSite::Node(id) => {
                ctx.plan.node(*id).node_type == exact_schema::NodeType::Video as u8
            }
            _ => false,
        };
        let key = match refusal.sites.iter().all(video) {
            true => Some("node.video".into()),
            false => shared_key(ctx.plan, &refusal.sites),
        };
        let ranges = mapped_ranges(ctx, &refusal.sites);
        host_finding(refusal.message.clone(), key, None, ranges)
    }));
    findings.len() > before
}

/// The property or style that all the sites bind. The sides of a shorthand have no common key.
fn shared_key(plan: &Plan, sites: &BTreeSet<AdmissionSite>) -> Option<String> {
    let key = |site: &AdmissionSite| {
        let binding = site.binding(plan)?;
        match binding.style_id() {
            Some(style) => Some(format!("style.{}", style.name())),
            None => {
                exact_schema::PropId::from_wire(binding.id).map(|p| format!("prop.{}", p.name()))
            }
        }
    };
    let mut keys = sites.iter().map(key);
    let first = keys.next()??;
    keys.all(|other| other.as_ref() == Some(&first))
        .then_some(first)
}

fn picture_in_picture(key: &str) -> bool {
    matches!(
        key,
        "command.requestPictureInPicture"
            | "command.exitPictureInPicture"
            | "handlers.event.enterpictureinpicture"
            | "handlers.event.leavepictureinpicture"
            | "handlers.event.pictureinpictureerror"
    )
}

const LINUX_TEXT_FIT_REPAIR: &str = r#"Put `text-fit` on a `text` without `markup`. Inside it, use only `text` elements without `markup`. To shrink a button title, put that `text` in a `button appearance="none"`. To cut off a long line at full size, use `white-space="nowrap" overflow="hidden" text-overflow="ellipsis"`."#;

/// The web, iOS, macOS and Linux also shrink a text that wraps. A native host of these has its own hint.
const TEXT_FIT_REPAIR: &str = r#"Put `text-fit` on a `text` that has a literal `white-space="nowrap"` and no children. To shrink a button title, put that `text` in a `button appearance="none"`. To cut off a long line at full size, use `white-space="nowrap" overflow="hidden" text-overflow="ellipsis"`."#;

const GRID_REPAIR: &str = r#"Write one literal track list, which can fit its columns to the width: `repeat(auto-fill, minmax(160px, 1fr))`. For other tracks in a wide window, put a grid for each width under an `if` that reads `exactViewport()`, not in `@media`. A `state` of type `bool` can choose between two literals, as in `(open ? "1fr 1fr" : "1fr")`, in an app that sets no `grid-column` or `grid-row`."#;

/// The values that keep a computed overflow from choosing between showing and clipping.
fn overflow_repair(plan: &Plan, sites: &BTreeSet<AdmissionSite>) -> Option<String> {
    use exact_core_plan::BindingKey;
    let mut scrolls = BTreeSet::new();
    let in_scroll = |id| {
        plan.nodes.iter().any(|node| {
            exact_schema::NodeType::from_wire(node.node_type)
                .is_some_and(exact_schema::NodeType::scrolls_by_default)
                && node.bindings.iter().any(|bound| bound == id)
        })
    };
    for site in sites {
        let (AdmissionSite::Binding(id) | AdmissionSite::NodeBinding(_, id)) = *site else {
            return None;
        };
        let binding = plan.binding(id);
        let overflow = matches!(binding.style_id()?, StyleId::OverflowX | StyleId::OverflowY);
        if !overflow || in_scroll(id) {
            return None;
        }
        exact_core_plan::binding_closed_values(plan, &binding, |value| {
            let word = value
                .as_str()
                .filter(|word| matches!(*word, "auto" | "scroll"));
            scrolls.extend(word.map(|word| format!("`{word}`")));
            Some(())
        });
    }
    let scrolls = Vec::from_iter(scrolls).join(" and ");
    (!scrolls.is_empty()).then(|| {
        format!("Take {scrolls} out of the choice and put content that scrolls in a `scroll`. A box or a text can choose between `visible`, `hidden` and `clip`.")
    })
}

/// The style attributes that a refusal is about. Its key names an inner feature.
fn authored_styles(plan: &Plan, sites: &BTreeSet<AdmissionSite>) -> Option<BTreeSet<String>> {
    use exact_core_plan::BindingKey;
    let name = |id: StyleId| format!("`{}`", id.name().replace('_', "-"));
    let styles = sites.iter().map(|site| site.binding(plan)?.style_id());
    styles.map(|id| id.map(name)).collect()
}

/// Names the attributes for which Android refuses an audio.
fn audio_repair(plan: &Plan) -> Option<String> {
    use exact_core_plan::native_tables::{audio_takes, is_audio};
    use exact_core_plan::BindingKey;
    use exact_schema::PropId;
    let audios = plan.nodes.iter().filter(|node| is_audio(plan, node));
    let bindings = audios.flat_map(|node| node.bindings.iter());
    let names = bindings.map(|id| plan.binding(id)).filter_map(|b| {
        let timed = [PropId::StartTime, PropId::EndTime];
        let refused = timed.iter().any(|&id| b.is_prop(id)) || !audio_takes(plan, &b);
        let name = PropId::from_wire(b.id).filter(|_| refused)?.name();
        Some(format!("`{name}`"))
    });
    let names = Vec::from_iter(names.collect::<BTreeSet<_>>()).join(", ");
    (!names.is_empty())
        .then(|| format!("Remove {names} from the audio. Android has no such player setting."))
}

fn omit_call(host: &str) -> String {
    format!("To keep the call on the other hosts, put it under `if page.platform != \"{host}\":`, with `resource page = exactPage() as shape Page` in the component and `type Page = {{ platform: string }}` in the file.")
}

/// A target may supply a more specific repair for the same binding.
fn binding_repair(key: &str) -> Option<&'static str> {
    Some(match key {
        "style.view_timeline_name" | "style.view_timeline_axis" | "style.view_timeline_inset" =>
            exact_apple_tool::admit::VIEW_TIMELINE_HINT,
        "select.options" => "For a changing list, put a button for each choice in a column.",
        "select.child" => "Return only option elements inside a select.",
        _ if picture_in_picture(key) => "Keep the video inline on this host. Remove the picture-in-picture commands and listeners.",
        "command.requestFullscreen" | "handlers.event.fullscreenchange" => "Remove this use from the native entry. Only the web can show an individual element full screen.",
        "handlers.event.compositionstart" => exact_core_link::COMPOSITION_START_REPAIR,
        "command.requestFullscreen.window" | "command.exitFullscreen" => "Remove this call from this entry. Only the web, macOS, Linux and Windows can show a whole page or window full screen.",
        "handlers.event.toggle" => "Remove `toggle` here. On a row with `delete=`, only iOS, Android and macOS report it, and on a `scroll` with `SwipeActions` iOS, macOS and the web. For a popover, change your state in the action that shows or hides it.",
        "handlers.event.-exact-detent-change" => "Only iOS reports the selected sheet stop. Remove -exact-detent-change and display the requested stop.",
        "handlers.event.accessibilityfocuschange" => "Only iOS reports accessibility focus. Remove `accessibilityfocuschange` and keep the controls on screen.",
        "handlers.event.truncationchange" => "Remove `truncationchange` here and always offer the full text. The web, iOS, macOS, Android, Linux and Windows tell whether a text is cut.",
        "handlers.event.select" => "Remove `select` here. The web reports the selection of any text field with it, and Linux the formats in a `textarea` with `markup=\"markdown\"`.",
        "handlers.event.compositionend" => "Use submit on a single-line input.",
        "handlers.event.scrolldragstart" => "Use `scroll` for movement and `scrollend` when it stops. Only Android, standalone iOS apps and macOS report the start of a drag.",
        "handlers.event.scrolldragend" => "Use `scrollend` when movement stops, including momentum. Only Android, standalone iOS apps and macOS report release or cancellation.",
        "handlers.event.pointerdown" | "handlers.event.pointermove" | "handlers.event.pointerup" => "This host does not report it yet. The web, iOS, macOS, Android, Linux and Windows do. Here use `press` for a tap or `longpress` for a hold.",
        "handlers.event.scrollsnapchange" => "The web, standalone iOS apps, macOS, Android and Windows report which element a scroller came to rest on. Here, keep the offset that `scroll` reports and work out the element from the width of a card and the gap in `scrollend`.",
        "handlers.event.pinch" | "handlers.event.pinchrelease" => "The web, Android, iOS and macOS report a pinch. Here, put buttons beside it that run the same action.",
        "stdlib.elementFromPoint" | "stdlib.elementsFromPoint" => "Only the web, Android and Linux answer what is under a point. Put the handler on each element that can be under it, or compare the point with `frame(id)`.",
        "style.overscroll_behavior_x" | "style.overscroll_behavior_y" => "Leave it out for this host. Only the web takes `overscroll-behavior-x`, and only the web, macOS and Linux take `overscroll-behavior-y`. To keep it there, put the style in a file that a `use` line reads `by platform`.",
        "command.format" => FORMAT_REPAIR,
        "command.motion" => exact_core_link::MOTION_REPAIR,
        "command.motion.then" => exact_core_link::MOTION_THEN_REPAIR,
        "command.captureScreenshot" | "handlers.event.capture" => "Keep `captureScreenshot` and `capture` in an entry for Android, iOS, macOS or a Windows Rust surface.",
        "command.openFind" => "Remove `openFind` from this entry. Only iOS and macOS open the system's Find bar in an `iframe` or a `textarea -exact-find=true`.",
        "command.setSelectionRange.then" => "Remove `then=` from this call. Only the web, iOS, macOS and Linux can say what a field has selected.",
        "command.showModal.target" => "Give this id to a `dialog` for `showModal`. To open this popover, use a button with `popovertarget`.",
        "style.content_transition" => "Omit `-exact-content-transition` here. Use `font-variant-numeric=\"tabular-nums\"` for a readout that updates in place.",
        "style.fit" => "Omit `text-fit`. `white-space=\"nowrap\" overflow=\"hidden\" text-overflow=\"ellipsis\"` cuts off a long line at its font size.",
        "value.style.fit" => TEXT_FIT_REPAIR,
        "style.animation_start_time" => "Omit `-exact-animation-start-time` here. This host starts no animation at a time of `performanceNow()`. Put the element under an `if` that becomes true when its animation should start.",
        "style.symbol_variable_value_mode" => "Omit `-exact-symbol-variable-value-mode` here. Only iOS and macOS support this symbol mode.",
        "value.style.symbol_variable_value_mode" => "Set `-exact-symbol-variable-value-mode` on the image itself.",
        "style.symbol_color_rendering_mode" => "Omit `-exact-symbol-color-rendering-mode` here. Only iOS and macOS support this symbol mode.",
        "value.style.symbol_color_rendering_mode" => "Set `-exact-symbol-color-rendering-mode` on the image itself.",
        "style.symbol_scale" => "Omit `-exact-symbol-scale` here. Only iOS and macOS draw a symbol at another scale of its font.",
        "value.style.symbol_scale" => "Set `-exact-symbol-scale` on each image, not on a box around it.",
        "style.symbol_value" => "Omit `-exact-symbol-value` here. Only iOS and macOS draw variable system symbols.",
        "value.style.symbol_value" => "Set `-exact-symbol-value` on an image to a number from 0 to 1 or `none`.",
        "style.max_text_size" => "Omit `-exact-max-text-size` in this entry. Only iOS stops text from growing in part of a page. Here all text follows the reader's setting, so let the row wrap.",
        "style.text_decoration_color" => "Omit `text-decoration-color`, or the colour in `text-decoration`, in this entry. The web, iOS, macOS, Android, Linux and Windows draw it. Here `text-decoration` draws the line in the text's own colour.",
        "style.text_underline_offset" => "Omit `text-underline-offset` in this entry. The web, iOS, macOS, Android, Linux and Windows draw an underline at a distance. Here it is where the font puts it.",
        "value.style.text_underline_offset" => "Give `text-underline-offset` a length such as `4px`, `0.2em` or `1vw`, a percentage of the font size, `auto`, or a `calc()`, `min()`, `max()` or `clamp()` of px, rem, viewport units and percentages. It cannot read `env()`.",
        "value.style.grid_template_columns" | "value.style.grid_template_rows" => "Write at most 4,096 tracks on each axis. A native host sizes a track by a length in px or rem, a percentage, `fr`, `auto`, `min-content`, `max-content`, `minmax()`, `fit-content()` or the `min()` of two lengths.",
        "style.writing_mode" => contract::WRITING_MODE_REPAIR,
        "layout.position.fixed" => FIXED_REPAIR,
        "style.field_sizing" => "Omit `field-sizing`. For a fixed-height textarea set `rows` to the desired line count.",
        "value.style.control_size" => exact_apple_tool::admit::CONTROL_SIZE_HINT,
        "style.control_size" => "Omit `-exact-control-size` to use the default size for this control.",
        _ if key.ends_with(exact_core_link::COMPUTED) => "Write a literal value here, or put an element for each value under an `if`.",
        "style-binding.control-inheritance" => "Give this control a fixed `appearance`.",
        "handlers.event.paste" => "Use `input` or `change` to read the updated field value, including pasted text.",
        exact_core_plan::presentation::SWIPE_HAPTIC => "Omit `haptic` or write `haptic=none`. A swipe on this host plays no cue.",
        "prop.decorations" => "Omit `decorations` on this host. The web and standalone iOS and macOS apps can highlight `text` and plain fields. Android and Linux support plain fields.",
        "value.SwipeActions" => "Use explicit action buttons on this host. SwipeActions requires iOS, macOS or the web.",
        "node.Audio" => "Use audio on the web, on Android or in a standalone iOS or macOS app. Omit controls on native hosts. On Android, omit the event handlers that this check refuses.",
        "timers.tolerance_ms" => "No host groups timers yet. Remove `tolerance=`, and the timer runs at its deadline.",
        "timers.wait.1" => "No host runs `wait=frame` yet. Remove it, and the timer runs at its deadline. To act on the next frame, use `every(frame, action)` in a task with `when`, and let the action end that condition.",
        "timers.wait.2" => "Only macOS runs `wait=update`. Remove it, and the timer runs at its deadline.",
        "timers.wait.3" | "timers.wait.4" => "No host runs `wait=scrollend` or `wait=idle` yet. Remove `wait=` and `max=`, and the timer runs at its deadline.",
        "handlers.event.seeked" => "Use `seeked` on a `video` in a standalone iOS or macOS app, or on the web. Remove it from other native elements.",
        "handlers.ratechange-target" => "Put `ratechange` on a `video`. The speed of an `audio` changes only when the app binds another `playbackRate`.",
        "handlers.event.ratechange" => "Remove `ratechange` here. The player on this host has no speed menu, so the speed is the `playbackRate` that the app binds.",
        "handlers.audio-target" | "handlers.event.waiting" => exact_apple_tool::admit::AUDIO_BUFFER_HINT,
        "handlers.player-target" => "Put this handler on a `video` or an `audio`.",
        "prop.audiovisualBackgroundPlaybackPolicy" => "Remove audiovisualBackgroundPlaybackPolicy from this entry. Background video playback requires the web or a standalone iOS or Android app.",
        "prop.wakelock" => "Omit `wakelock`. This target cannot keep the screen awake on request.",
        "prop.orientationlock" => "Omit `orientationlock`. This target cannot change the orientation policy for a mounted view.",
        _ => return exact_core_plan::lists::repair_for(key),
    })
}

/// Keep the AppKit repair only at the bindings the presenter refused.
pub(super) fn prefer_keyframe_refusal(
    missing: &mut BTreeMap<String, usize>,
    sites: &mut Sites,
    refusals: &[exact_macos::MacosAdmissionRefusal],
) {
    let Some(motion) = refusals
        .iter()
        .find(|r| r.key.as_deref() == Some("host.macos.keyframe-animations"))
    else {
        return;
    };
    for key in [
        exact_core_link::COMPUTED,
        "regions.style-binding.computed",
        "value.style.animation",
        "value.style.exit_animation",
    ] {
        let (Some(count), Some(ids)) = (missing.get_mut(key), sites.get_mut(key)) else {
            continue;
        };
        let before = ids.len();
        ids.retain(|site| {
            let id = match *site {
                AdmissionSite::Binding(id) | AdmissionSite::NodeBinding(_, id) => id,
                _ => return true,
            };
            !motion.sites.contains(&AdmissionSite::Binding(id))
        });
        *count -= before - ids.len();
        if *count == 0 {
            missing.remove(key);
        }
    }
}

/// Remove only the computed bindings for which UIKit gives a specific repair.
pub(super) fn prefer_style_refusals(
    plan: &Plan,
    missing: &mut BTreeMap<String, usize>,
    sites: &mut Sites,
    refusals: &mut Vec<exact_apple_tool::IosAdmissionRefusal>,
) {
    use exact_apple_tool::admit::collect_paint_refusals;
    use exact_core_link::{refused_filter, unlinked_uikit_paint, COMPUTED, FILTER_VALUE};
    use AdmissionSite::{Binding, NodeBinding};
    let mut covered = sites.get(FILTER_VALUE).cloned().unwrap_or_default();
    if missing.get(FILTER_VALUE) == Some(&covered.len()) {
        let gaps = covered.iter().map(|&site| (FILTER_VALUE, site));
        if collect_paint_refusals(plan, gaps, [], refusals) {
            missing.remove(FILTER_VALUE);
        }
    }
    // A rejected filter can stop link generation before it reports other open paints.
    if refused_filter(plan, |key| sites.get(key)) {
        let other = unlinked_uikit_paint(plan, missing);
        collect_paint_refusals(plan, other, sites.values().flatten().copied(), refusals);
    }
    let (Some(count), Some(ids)) = (missing.get_mut(COMPUTED), sites.get_mut(COMPUTED)) else {
        return;
    };
    let styles = refusals
        .iter()
        .filter(|r| r.key.as_deref().and_then(host_style).is_some())
        .flat_map(exact_apple_tool::IosAdmissionRefusal::sites);
    covered.extend(styles);
    let before = ids.len();
    let mut shared = BTreeSet::new();
    for &site in &covered {
        let NodeBinding(_, id) = site else { continue };
        if ids.remove(&Binding(id)) {
            shared.insert(Binding(id));
        }
    }
    for (owner, id) in contract::binding_declarations(plan, shared) {
        ids.insert(owner.map_or(Binding(id), |n| NodeBinding(n, id)));
    }
    ids.retain(|site| !covered.contains(site));
    *count = count.saturating_sub(before) + ids.len();
    if *count == 0 {
        missing.remove(COMPUTED);
    }
}

/// A bad opener or action can disqualify the whole menu. Report the cause once.
pub(super) fn name_bar_buttons(
    ctx: &AdmissionContext<'_>,
    refusals: &mut Vec<exact_apple_tool::IosAdmissionRefusal>,
) {
    let popover = Some("host.ios.unpresented-popover");
    let menu = refusals.iter_mut().find(|r| r.key.as_deref() == popover);
    let Some(menu) = menu else { return };
    if let Some((id, rule)) = exact_apple_stamp::classify::menu_button_error(ctx.plan, &menu.nodes)
    {
        menu.message = rule;
        menu.guidance = None;
        menu.nodes = vec![id];
    } else {
        let boxed = ctx.map.boxed_bar_buttons(ctx.plan, &menu.nodes);
        let Some((_, style)) = boxed.first() else {
            return;
        };
        menu.message = format!(
            "A native iOS header menu needs a native button. On this header button, {style}."
        );
        menu.guidance = Some("Remove the unsupported style, or set `appearance=\"none\"` on the `header` to draw it in the page.".into());
        menu.nodes = boxed.into_iter().map(|(id, _)| id).collect();
    }
    let menus = |k: &String| k.starts_with("host.ios.unpresented-role.menu");
    refusals.retain(|r| !r.key.as_ref().is_some_and(menus));
}

fn ios_module_refusal(
    plan: &Plan,
    ids: &BTreeSet<AdmissionSite>,
    ranges: Vec<Range>,
) -> Diagnostic {
    let mut calls = BTreeSet::new();
    for row in &plan.modules {
        let source = plan.sources[row.source.0 as usize].name;
        if ids.contains(&AdmissionSite::ModuleSource(source)) {
            let (name, package) = (plan.str(row.declared), plan.str(row.package));
            calls.insert(format!("`{name}` from `{package}`"));
        }
    }
    let blur = calls.len() == 1 && calls.contains("`dismiss` from `@exact/keyboard`");
    let calls = calls.into_iter().collect::<Vec<_>>().join(", ");
    if blur {
        let repair = "Call `blur()`, which needs no package and works on every host.";
        let message = format!("The iOS host has no linked provider for {calls}. {repair}");
        return host_finding(
            message,
            Some("modules.send".into()),
            Some(repair.into()),
            ranges,
        );
    }
    let repair = "Create an app-owned module with `exact module new <slug>`. Implement the operation in `modules/<slug>/ios/` and import it from `local/<slug>`.";
    let message = format!(
        "The iOS host has no linked provider for {calls}. Grants cannot add a provider. {repair}"
    );
    host_finding(
        message,
        Some("modules.send".into()),
        Some(repair.into()),
        ranges,
    )
    .fix(super::help::step(
        "module",
        "Show how to create an app-owned module",
    ))
}

fn module_consequence(
    plan: &Plan,
    key: &str,
    sites: &Sites,
    refused: &BTreeSet<AdmissionSite>,
) -> bool {
    let missing = |name| refused.contains(&AdmissionSite::ModuleSource(name));
    // A completion can also belong to a resource. Keep mixed findings independent.
    if matches!(key, "send.modules" | "completion.modules") {
        return sites.get(key).is_some_and(|uses| {
            uses.iter()
                .all(|site| matches!(site, AdmissionSite::Send(name) if missing(*name)))
        });
    }
    key.strip_prefix("command.")
        .and_then(|name| plan.module_named(name))
        .is_some_and(|row| missing(plan.sources[row.source.0 as usize].name))
}

fn occurrences(n: usize) -> String {
    let plural = if n == 1 { "" } else { "s" };
    format!("{n} occurrence{plural}")
}

fn push_percentage_repair(
    ctx: &AdmissionContext<'_>,
    key: &str,
    repair: contract::percentages::Repair,
    findings: &mut Vec<Diagnostic>,
) {
    let (hint, mut ranges) = repair.advice();
    for r in &mut ranges {
        let file = ctx.map.compiled_app_root().join(&r.file);
        r.file = rel_display(ctx.cwd, &file.to_string_lossy());
    }
    let host = ctx.host;
    let uses = occurrences(ranges.len().max(1));
    let message = format!("The percentage is too precise for `{host}` ({uses}). {hint}");
    let mut finding = host_finding(message, Some(key.to_owned()), Some(hint), ranges);
    // Literal shorthands have a separate capability key for each side.
    if let Some(root) = findings.iter_mut().find(|d| {
        d.range.is_some()
            && d.range == finding.range
            && d.related
                .iter()
                .map(|r| &r.range)
                .eq(finding.related.iter().map(|r| &r.range))
            && d.expected == finding.expected
    }) {
        finding.message = format!("The same declaration also sets `{key}`.");
        finding.expected = None;
        root.consequences.push(finding);
    } else {
        findings.push(finding);
    }
}

/// Keep repeated uses together, but never suggest a blur for a sibling style.
fn push_mixed_filter_repairs(
    ctx: &AdmissionContext<'_>,
    sites: &BTreeSet<AdmissionSite>,
    findings: &mut Vec<Diagnostic>,
) -> bool {
    use exact_core_link::{paint_refusal, COMPUTED};
    use exact_core_plan::BindingKey;
    let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
    for &site in sites {
        let Some(style) = site.binding(ctx.plan).and_then(|b| b.style_id()) else {
            return false;
        };
        groups.entry(style).or_default().insert(site);
    }
    if groups.len() < 2 || !groups.contains_key(&StyleId::Filter) {
        return false;
    }
    for group in groups.into_values() {
        let gaps: Vec<_> = group.iter().map(|&site| (COMPUTED, site)).collect();
        let (message, repair) = paint_refusal(ctx.plan, &gaps);
        findings.push(host_finding(
            message,
            Some(COMPUTED.into()),
            Some(repair.into()),
            mapped_ranges(ctx, &group),
        ));
    }
    true
}

/// Emit ranged per-construct diagnostics for a `core-plan` admission refusal.
pub(super) fn push_admission_missing(
    ctx: &AdmissionContext<'_>,
    missing: &BTreeMap<String, usize>,
    admission_sites: &Sites,
    guidance_for: impl Fn(&str, usize, Option<&BTreeSet<AdmissionSite>>) -> Option<String>,
    findings: &mut Vec<Diagnostic>,
) {
    let sources: BTreeMap<&Path, &str> = ctx.map.compiled_sources().collect();
    let mut module = admission_sites
        .get("modules.send")
        .filter(|_| ctx.host == "ios" && missing.contains_key("modules.send"))
        .map(|ids| {
            let ranges = mapped_ranges(ctx, ids);
            (ids, ios_module_refusal(ctx.plan, ids, ranges))
        });
    for (key, &total) in missing {
        let mut count = total;
        if key == "modules.send" && module.is_some() {
            continue;
        }
        let host = ctx.host;
        let mut sites = admission_sites.get(key);
        let remaining;
        if let Some(ids) = sites.filter(|_| contract::percentages::applies(key)) {
            if let Some(repair) = contract::percentages::repair(ctx.plan, ctx.map, ids) {
                count -= repair.covered.len();
                remaining = ids - &repair.covered;
                push_percentage_repair(ctx, key, repair, findings);
                if count == 0 {
                    continue;
                }
                sites = Some(&remaining);
            }
        }
        if host == "ios"
            && key == exact_core_link::COMPUTED
            && count > 1
            && sites.is_some_and(|ids| {
                ids.len() == count && push_mixed_filter_repairs(ctx, ids, findings)
            })
        {
            continue;
        }
        if host == "preview" && key == "node.SvgFe" {
            let mut filters = BTreeMap::<_, BTreeSet<_>>::new();
            for (i, node) in ctx.plan.nodes.iter().enumerate() {
                if node.node_type == exact_schema::NodeType::SvgFe as u8 {
                    if let Some(tag) =
                        exact_core_plan::literal_text(ctx.plan, &node, exact_schema::PropId::Fe)
                    {
                        filters
                            .entry(tag)
                            .or_default()
                            .insert(AdmissionSite::Node(exact_plan::NodesId(i as u32)));
                    }
                }
            }
            if filters.values().map(BTreeSet::len).sum::<usize>() == count {
                for (tag, ids) in filters {
                    let hint = "Remove the inline filter and its references or target web.";
                    findings.push(host_finding(
                        format!("The preview cannot draw SVG `{tag}`. {hint}"),
                        Some(format!("node.{tag}")),
                        Some(hint.into()),
                        mapped_ranges(ctx, &ids),
                    ));
                }
                continue;
            }
        }
        if key == "regions.container" {
            push_regions(ctx, &sources, sites, findings);
            continue;
        }
        let ranges = match sites {
            Some(ids) => mapped_ranges(ctx, ids),
            None => ranges_for_key(ctx, &sources, key),
        };
        let uses = occurrences(count);
        let (msg, hint) = if let Some(repair) = exact_core_plan::native_tables::video_repair(key) {
            let message =
                format!("The `{host}` player cannot apply this setting ({uses}). {repair}");
            (message, Some(repair))
        } else if host == "ios" && key == "value.style.user_select" && sites.is_some_and(|ids| ids.iter().any(|site| {
            matches!(site, AdmissionSite::NodeBinding(id, _) if exact_core_plan::paragraph_context_menu(ctx.plan, &ctx.plan.node(*id)))
        })) {
            let hint = "Keep `user-select=\"text\"` and put the action on a separate button on iOS. macOS and the web support both on the same paragraph.";
            (format!("On iOS, a context menu (`contextmenu` or `contextPopover`) and `user-select=\"text\"` need the same long press to open the context menu and the edit menu. {hint}"), Some(hint.into()))
        } else if matches!(host, "macos" | "ios") && key == "value.style.user_select" && sites.is_some_and(|ids| ids.iter().any(|site| {
            matches!(site, AdmissionSite::NodeBinding(id, binding)
                if ctx.plan.node(*id).node_type == exact_schema::NodeType::View as u8
                    && exact_core_plan::selection_binding(ctx.plan, &ctx.plan.binding(*binding)))
        })) {
            let hint = "Put `user-select=\"text\"` on a column or row around the paragraphs. Move event handlers, focus attributes and `href` to a separate control.";
            (format!("The {host} host cannot apply `user-select` to this box ({uses}). {hint}"), Some(hint.into()))
        } else if let Some(refusal) = (key == "theme.contextual")
            .then(|| exact_core_plan::modes::refusal(ctx.plan))
            .flatten()
        {
            (refusal, None)
        } else {
            let computed = key.ends_with(exact_core_link::COMPUTED);
            let styles = sites.and_then(|ids| authored_styles(ctx.plan, ids));
            let styles = styles.filter(|_| computed || key.contains("style."));
            let names = Vec::from_iter(styles.into_iter().flatten()).join(", ");
            let hint = if computed && names.contains("grid-template") {
                Some(GRID_REPAIR.into())
            } else if let Some(repair) = sites
                .filter(|_| computed)
                .and_then(|ids| overflow_repair(ctx.plan, ids))
            {
                Some(repair)
            } else {
                let audio = (host, key.as_str()) == ("android", "node.Audio");
                let audio = audio.then(|| audio_repair(ctx.plan)).flatten();
                (audio.or_else(|| guidance_for(key, count, sites)))
                    .or_else(|| binding_repair(key).map(String::from))
            };
            let elsewhere = !matches!(
                key.as_str(),
                "command.requestMIDIAccess" | "command.sendMIDI" | "command.restartSession"
            );
            let hint = match key.starts_with("command.") && host != "preview" && elsewhere {
                true => Some(match hint {
                    Some(hint) => format!("{}. {}", hint.trim_end_matches('.'), omit_call(host)),
                    None => omit_call(host),
                }),
                false => hint,
            };
            let what = match names.as_str() {
                "" => format!("`{}` ({uses})", contract::written_name(key)),
                _ if computed => format!("a computed {names} (`{key}`, {uses})"),
                _ if key.starts_with("value.") => format!("this value of {names} (`{key}`, {uses})"),
                _ => format!("{names} (`{key}`, {uses})"),
            };
            let mut msg = format!("The {host} host does not take {what}");
            if let Some(h) = &hint {
                msg.push_str("; fix: ");
                msg.push_str(h);
            }
            (msg, hint)
        };
        let finding = host_finding(msg, Some(key.clone()), hint, ranges);
        if let Some((ids, root)) = &mut module {
            if module_consequence(ctx.plan, key, admission_sites, ids) {
                root.consequences.push(finding);
                continue;
            }
        }
        findings.push(finding);
    }
    if let Some((_, root)) = module {
        findings.push(root);
    }
}

pub(super) fn host_finding(
    message: String,
    key: Option<String>,
    hint: Option<String>,
    mut ranges: Vec<Range>,
) -> Diagnostic {
    let mut diag = Diagnostic::new(ids::CHECK_FINDING, message);
    diag.actual = key;
    diag.expected = hint;
    // Compare the displayed paths so a Windows prefix cannot change the primary site.
    ranges.sort_unstable_by(|x, y| (&x.file, x.start, x.end).cmp(&(&y.file, y.start, y.end)));
    let mut ranges = ranges.into_iter();
    if let Some(range) = ranges.next() {
        diag = diag.range(range);
        for range in ranges {
            let key = diag.actual.as_deref().unwrap_or("this construct");
            let note = format!("Another authored use of `{key}`.");
            diag = diag.related(range, note);
        }
    }
    diag
}

/// One `rotate` declaration sets an angle and an axis. If a host refuses both, name it once.
pub(super) fn join_rotations(findings: &mut Vec<Diagnostic>) {
    let places = |d: &Diagnostic, row: &str| -> Vec<Range> {
        let of_row = d.actual.as_deref().is_some_and(|key| key.ends_with(row));
        let related = d.related.iter().map(|other| &other.range);
        let ranges = d.range.iter().chain(related).filter(|_| of_row);
        ranges.cloned().collect()
    };
    let angles: Vec<_> = findings
        .iter()
        .flat_map(|d| places(d, "style.rotate"))
        .collect();
    findings.retain(|d| {
        let axes = places(d, "style.rotate_axis");
        axes.is_empty() || axes.iter().any(|range| !angles.contains(range))
    });
}

pub(super) fn refusal_ranges(
    ctx: &AdmissionContext<'_>,
    key: Option<&str>,
    sites: &BTreeSet<AdmissionSite>,
) -> Vec<Range> {
    if sites.is_empty() {
        return key
            .map(|key| ranges_for_key(ctx, &ctx.map.compiled_sources().collect(), key))
            .unwrap_or_default();
    }
    mapped_ranges(ctx, sites)
}

/// The pictures and media that the plan names and the app does not hold. The web, Linux and
/// Windows read each file while they check the plan, and need no such list.
pub(super) fn missing_files(ctx: &AdmissionContext<'_>) -> Vec<Diagnostic> {
    let mut missing = BTreeMap::<String, BTreeSet<AdmissionSite>>::new();
    for (node, binding, name) in exact_static_web::named_files(ctx.plan) {
        if !ctx.map.compiled_app_root().join(&name).is_file() {
            let site = AdmissionSite::NodeBinding(node, binding);
            missing.entry(name).or_default().insert(site);
        }
    }
    let finding = |(name, sites): (String, _)| {
        let hint = "Add the file to the app or correct its path.";
        let message = format!("The app has no file `{name}`. {hint}");
        host_finding(
            message,
            Some(name),
            Some(hint.into()),
            mapped_ranges(ctx, &sites),
        )
    };
    missing.into_iter().map(finding).collect()
}

fn host_style(key: &str) -> Option<(usize, &str)> {
    let (index, name) = key.strip_prefix("host.ios.node.")?.split_once(".style.")?;
    Some((index.parse().ok()?, name))
}

/// UIKit and the engine can reject the same authored style independently.
pub(super) fn reported_host_style(
    previous: &[Diagnostic],
    key: Option<&str>,
    ranges: &[Range],
) -> bool {
    let Some((_, name)) = key.and_then(host_style) else {
        return false;
    };
    let [range] = ranges else { return false };
    previous.iter().any(|diag| {
        let key = diag.actual.as_deref().unwrap_or("");
        key.strip_prefix("value.")
            .unwrap_or(key)
            .strip_prefix("style.")
            == Some(name)
            && (diag.range.as_ref() == Some(range)
                || diag.related.iter().any(|loc| &loc.range == range))
    })
}

fn push_regions(
    ctx: &AdmissionContext<'_>,
    sources: &BTreeMap<&Path, &str>,
    sites: Option<&BTreeSet<AdmissionSite>>,
    findings: &mut Vec<Diagnostic>,
) {
    let key = "regions.container";
    let move_region = "Move the conditional or loop to a container such as a `column`.";
    let mut report = |ranges: Vec<Range>, hint: &str| {
        let uses = occurrences(ranges.len().max(1));
        findings.push(host_finding(
            format!("{} host does not admit `{key}` ({uses}). {hint}", ctx.host),
            Some(key.into()),
            Some(hint.into()),
            ranges,
        ));
    };
    let Some(ids) = sites else {
        let ranges = ranges_for_key(ctx, sources, key);
        let hint = if (exact_core_plan::REGIONS.interval)(ctx.plan).is_none() && !ranges.is_empty()
        {
            "Wrap the root `svg` in a `column`. The conditional selects whole drawings and needs a stable parent."
        } else {
            move_region
        };
        return report(ranges, hint);
    };
    // Admission marks a leaf that received a region, or the offending run inside a paragraph.
    let parents: BTreeSet<_> = exact_core_plan::mount_parents(ctx.plan)
        .map(AdmissionSite::Node)
        .filter(|id| ids.contains(id))
        .collect();
    if !parents.is_empty() {
        let mut ranges = region_ranges(ctx, sources, |id| {
            parents.contains(&AdmissionSite::Node(id))
        });
        if ranges.is_empty() {
            ranges = mapped_ranges(ctx, &parents);
        }
        report(ranges, move_region);
    }
    let runs = ids - &parents;
    if !runs.is_empty() {
        report(mapped_ranges(ctx, &runs), "Keep only text runs inside the paragraph. Move other elements to a surrounding `column`.");
    }
}

fn region_ranges(
    ctx: &AdmissionContext<'_>,
    sources: &BTreeMap<&Path, &str>,
    rejected: impl Fn(exact_plan::NodesId) -> bool,
) -> Vec<Range> {
    ctx.plan
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.parent.is_some_and(&rejected))
        .filter_map(|(i, _)| ctx.map.region(i))
        .filter_map(|(file, (start, _))| span_to_range(ctx.cwd, sources, file, start))
        .collect()
}

fn ranges_for_key(
    ctx: &AdmissionContext<'_>,
    sources: &BTreeMap<&Path, &str>,
    key: &str,
) -> Vec<Range> {
    let to_range = |(file, span)| span_to_range(ctx.cwd, sources, file, span);
    if let Some(mut range) = exact_macos::admit::declaration_range(ctx.map, key) {
        range.file = rel_display(ctx.cwd, &range.file);
        return vec![range];
    }
    if key == "regions.container" {
        if let Some(span) = (exact_core_plan::REGIONS.interval)(ctx.plan) {
            let leaves = region_ranges(ctx, sources, |id| {
                exact_schema::NodeType::from_wire(ctx.plan.node(id).node_type)
                    .is_some_and(|kind| !kind.can_hold_children())
            });
            if !leaves.is_empty() {
                return leaves;
            }
            return region_ranges(ctx, sources, |id| id == span.parent);
        }
    }
    if key == "table.tools" {
        return ctx.map.tool_names().filter_map(to_range).collect();
    }
    if matches!(key, "stdlib.t" | "table.texts") {
        return ctx.map.translation_calls().filter_map(to_range).collect();
    }
    if matches!(key, "header.locale" | "header.format" | "table.locales") {
        let directory = ctx.map.compiled_app_root().join("strings");
        return ctx
            .plan
            .locales
            .iter()
            .map(|table| {
                // The catalog filename declares the locale, including for a data-only catalog.
                let path = directory.join(format!("{}.json", ctx.plan.str(table.name)));
                let file = rel_display(ctx.cwd, &path.to_string_lossy());
                Range::in_text(&file, "", 0, 0)
            })
            .collect();
    }
    if let Some((index, name)) = host_style(key) {
        return ctx
            .map
            .named_binding_source(index, name)
            .and_then(to_range)
            .into_iter()
            .collect();
    }
    relative_ranges(ctx, ctx.map.admission_key_ranges(ctx.plan, ctx.host, key))
}

fn mapped_ranges(ctx: &AdmissionContext<'_>, ids: &BTreeSet<AdmissionSite>) -> Vec<Range> {
    relative_ranges(ctx, ctx.map.admission_ranges(ctx.plan, ids))
}

fn relative_ranges(ctx: &AdmissionContext<'_>, mut ranges: Vec<Range>) -> Vec<Range> {
    for range in &mut ranges {
        range.file = rel_display(ctx.cwd, &range.file);
    }
    ranges
}

pub(super) fn rel_display(cwd: &Path, file: &str) -> String {
    let relative = |path: &Path, dir: &Path| {
        let rel = path.strip_prefix(dir).ok()?;
        Some(
            rel.to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
        )
    };
    let path = Path::new(file);
    relative(path, cwd)
        .or_else(|| relative(&path.canonicalize().ok()?, &cwd.canonicalize().ok()?))
        .unwrap_or_else(|| file.to_string())
}

fn span_to_range(
    cwd: &Path,
    sources: &BTreeMap<&Path, &str>,
    file: &Path,
    span: contract_syntax::Span,
) -> Option<Range> {
    let text = sources.get(file).copied()?;
    let (start, end) = contract::edits::span_byte_range(text, span)?;
    let display = rel_display(cwd, &file.to_string_lossy());
    Some(Range::in_text(&display, text, start, end))
}

#[test]
fn select_repairs_distinguish_host_support_from_invalid_children() {
    for name in ["elementFromPoint", "elementsFromPoint"] {
        assert!(binding_repair(&format!("stdlib.{name}"))
            .unwrap()
            .contains("Only the web, Android and Linux"));
    }
    assert!(binding_repair("select.options")
        .unwrap()
        .contains("button for each choice"));
    assert!(binding_repair("select.child")
        .unwrap()
        .contains("only option"));
}
