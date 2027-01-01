//! The package holds the movie files that the plan names. A video can also play an
//! address from a server that the app reads or that app.json grants (LLP 1042).
use super::*;
use exact_core_plan::native_tables;
use exact_grants::{origin_of, Grant, GrantSet, HttpMethod, Operation};

pub struct Videos {
    grants: GrantSet,
}

const SOURCE: &str = "Use an MP4 under assets/ or an HTTPS address for an MP4 or .m3u8 playlist. Grant its server with `net.fetch` in app.json or read it with a `source` whose `url` writes its server.";
const START: &str = "Remove `-exact-video-start` or give the video an HTTPS .m3u8 playlist.";

fn grants(plan: &Plan, app: &App) -> GrantSet {
    let mut grants = GrantSet::none();
    for line in &app.grants {
        if line.split_whitespace().next() == Some("net.fetch") && !line.contains(['\n', '\r']) {
            if let Ok(set) = GrantSet::parse(line) {
                for grant in set.iter() {
                    if !matches!(grant, Grant::FetchMethods { methods, .. } if !methods.contains(&HttpMethod::Get))
                    {
                        grants = grants.with(grant.clone());
                    }
                }
            }
        }
    }
    for request in &plan.fetches {
        let method = plan.str(request.method);
        let reads = method == "GET"
            || method == "POST"
                && plan
                    .sources
                    .get(request.source.0 as usize)
                    .is_some_and(|s| plan.resources.iter().any(|r| r.source == s.name));
        if !reads {
            continue;
        }
        let url = plan.str(request.url);
        if exact_linux_api::read_url(url) {
            if let Ok(origin) = origin_of(url) {
                grants = grants.with(Grant::Fetch(origin));
            }
        }
    }
    grants
}

fn names(plan: &Plan, node: &NodesRow) -> Result<Option<BTreeSet<String>>, &'static str> {
    let source = node
        .bindings
        .iter()
        .map(|id| plan.binding(id))
        .find(|b| b.is_prop(PropId::Src))
        .ok_or(SOURCE)?;
    Ok(exact_linux_api::image_sources(plan, node, &source))
}

impl Videos {
    /// Every file that a video can name, also beside an idle or remote alternative.
    pub(crate) fn files(plan: &Plan) -> BTreeSet<String> {
        plan.nodes
            .iter()
            .filter(|n| n.node_type == NodeType::Video as u8)
            .filter_map(|node| names(plan, &node).ok().flatten())
            .flatten()
            .filter(|name| name.starts_with("assets/"))
            .collect()
    }

    pub fn permits(&self, url: &str) -> bool {
        exact_linux_api::read_url(url)
            && !url.chars().any(char::is_control)
            && origin_of(url).is_ok_and(|origin| {
                self.grants.permits(&Operation::FetchMethod {
                    origin,
                    method: HttpMethod::Get,
                })
            })
    }

    pub fn read(plan: &Plan, app: &App) -> Result<Option<Self>, Refusal> {
        let mut videos = None;
        for (index, node) in plan.nodes.iter().enumerate() {
            if node.node_type != NodeType::Video as u8 {
                continue;
            }
            let refusal = |message: &str| Refusal {
                message: message.into(),
                sites: vec![AdmissionSite::Node(NodesId(index as u32))],
            };
            if native_tables::is_audio(plan, &node) {
                return Err(refusal(
                    "Windows does not play an `audio` in a packaged app yet.",
                ));
            }
            let all = videos.get_or_insert_with(|| Self {
                grants: grants(plan, app),
            });
            let bindings = || node.bindings.iter().map(|id| plan.binding(id));
            if let Some(poster) = bindings().find(|b| b.is_prop(PropId::Poster)) {
                if exact_linux_api::image_sources(plan, &node, &poster)
                    .is_some_and(|keys| keys.iter().any(|s| s.starts_with("symbol:")))
                {
                    return Err(refusal("Use a picture file or HTTPS address for `poster` on Windows. A symbol cannot be a video poster."));
                }
            }
            let best = bindings().any(|b| b.is_prop(PropId::VideoStart));
            let names = names(plan, &node).map_err(refusal)?;
            if bindings().any(|b| b.is_prop(PropId::VideoCuts))
                && !names
                    .as_ref()
                    .is_some_and(|all| all.iter().all(|name| name.starts_with("assets/")))
            {
                return Err(refusal(
                    "Use an MP4 under assets/ with `-exact-video-cuts`. Write its path directly or choose between paths in the app.",
                ));
            }
            if best
                && names
                    .as_ref()
                    .is_some_and(|all| !all.iter().any(|s| exact_linux_api::videos::stream(s)))
            {
                return Err(refusal(START));
            }
            if bindings().any(|b| native_tables::requests_playback_controls(plan, &b)) {
                return Err(refusal(
                    "Give the video your own buttons. Windows does not supply playback controls.",
                ));
            }
            let Some(names) = names else {
                if all.grants.is_empty() {
                    return Err(refusal(SOURCE));
                }
                continue;
            };
            for name in names {
                if name.is_empty() || all.permits(&name) {
                    continue;
                }
                if !name.starts_with("assets/")
                    || !exact_plan::is_portable_asset_path(&name)
                    || !name.to_ascii_lowercase().ends_with(".mp4")
                {
                    return Err(refusal(SOURCE));
                }
            }
        }
        Ok(videos)
    }
}
