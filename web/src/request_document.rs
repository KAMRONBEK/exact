//! The interactive document of a request: the published page of its route, with the markup and
//! the answers of the settled view (LLP 1153.004 §8).
use super::*;
use crate::routes::requests::{GUARDED_REQUEST_HEAD, GUARDED_SHELL_HEAD};
use crate::{plan::Facts, projection::Page, request_answers};
use exact_core_engine::DevStyleSnapshot;
use exact_core_plan::WorkFailure;

/// The client fetches a longer answer itself.
const ANSWER_BYTES: usize = 512 * 1024;

/// What a projection of the published plan starts from, as on a thread of the publisher.
pub(super) struct Recipe {
    pub(super) facts: Box<dyn Fn() -> Facts + Send + Sync>,
    pub(super) census: Box<dyn Fn() -> Census + Send + Sync>,
    pub(super) mode_css: BTreeMap<(String, usize), String>,
    turn_candidate: bool,
    title: String,
    /// The resources whose failures the app reads, not only that they failed.
    failure_reads: BTreeSet<usize>,
    /// The resources that the browser asks for when no host answers a public source, and when one
    /// does.
    browser_asks: [BTreeSet<String>; 2],
    digest: String,
    /// Whether a published script reads answers for this plan, in a document or in a file.
    reads: bool,
}

/// The published page of one route around the parts that a request replaces.
pub(super) struct Shell {
    /// Up to the title, up to the images to preload, up to the metadata, up to the markup, and
    /// from the first script after it.
    pub parts: [String; 5],
    classes: Vec<crate::css_sheet::Class>,
    keys: crate::tab_keys::Selection,
    pattern: bool,
    row_paths: bool,
    place_boxes: bool,
    /// The published script that hides a guarded page.
    guarded: Option<&'static str>,
}

/// The script `head` with the address that the server decided for, as the browser spells it:
/// `location.search` leaves out a lone `?`.
fn hides_elsewhere(head: &str, url: &str) -> String {
    let at = match url.split_once('?') {
        Some((path, "")) => path,
        _ => url,
    };
    let tag = format!("<script data-exact-at=\"{}\">", projection::escape(at));
    head.replacen("<script>", &tag, 1)
}

impl Recipe {
    pub(super) fn new(
        plan: &Plan,
        census: &Census,
        shared: &Pages,
        files: &BTreeMap<String, Vec<u8>>,
        public: &BTreeSet<String>,
    ) -> Self {
        let digest = crate::web_keep::plan_digest12(plan);
        let check = request_answers::check(&digest);
        let scripts = files
            .iter()
            .filter(|(name, _)| name.ends_with(".html") || name.ends_with(".js"));
        let mut scripts = scripts.filter_map(|(_, bytes)| std::str::from_utf8(bytes).ok());
        Self {
            reads: scripts.any(|text| text.contains(&check)),
            digest,
            facts: Box::new(plan.facts.worker()),
            census: Box::new(census.inputs()),
            mode_css: shared.control_mode_css.iter().cloned().collect(),
            turn_candidate: shared.turn_candidate,
            title: shared.title.clone(),
            failure_reads: request_answers::failure_reads(plan),
            browser_asks: [&BTreeSet::new(), public].map(|public| {
                let rows = plan.resources.iter();
                rows.filter(|row| needs_browser(plan, row, public))
                    .map(|row| plan.str(row.name).to_owned())
                    .collect()
            }),
        }
    }

    /// Projects the markup alone. The published scripts serve every view of the route.
    fn page(
        &self,
        view: &DevStyleSnapshot,
        documents: &[(String, String)],
        shell: &Shell,
        answered: bool,
    ) -> Result<Page, Refusal> {
        let source = Plan::with_facts(view.plan(), (self.facts)());
        let mut census = (self.census)();
        census.drawings.clone_from(&source.facts.drawings);
        census.mode_css.clone_from(&self.mode_css);
        census.tab_keys.clone_from(&shell.keys);
        census.pattern_cover = shell.pattern;
        census.markup_only = true;
        census.request_placement = shell.place_boxes;
        census.answered = answered;
        census.css_sheet = crate::css_sheet::Sheet::of(&shell.classes);
        let mut plan = Plan::for_projection(&source, view.plan());
        plan.facts.variable_address = shell.row_paths;
        let page = projection::project_plan(
            plan,
            view,
            None,
            documents,
            &mut census,
            (true, self.turn_candidate),
        )
        .map_err(|d| *d)?;
        match census.refusals.pop_first() {
            Some(((site, ..), d)) => Err(Refusal::at(site, d)),
            None => Ok(page),
        }
    }

    fn title(&self, page: &Page) -> String {
        projection::escape(page.head.title.as_deref().unwrap_or(&self.title))
    }
}

impl Shell {
    /// Divides the published page. The markup that a request renders must take the place of the
    /// published one, so the same projection of the published view has to write it again.
    pub(super) fn new(
        plan: &Plan,
        census: &Census,
        recipe: &Recipe,
        shared: &Pages,
        (url, file): (&str, &str),
        html: &str,
    ) -> Result<Self, Refusal> {
        let whole = || Refusal::from("The published page has no reader of answers");
        if !recipe.reads {
            return Err(whole());
        }
        let mut heads = [GUARDED_REQUEST_HEAD, GUARDED_SHELL_HEAD].into_iter();
        let guarded = heads.find(|head| html.contains(head));
        let html = html.replacen(guarded.unwrap_or_default(), "", 1);
        let (before, rest) = html.split_once("<title>").ok_or_else(whole)?;
        let (title, rest) = rest.split_once("</title>").ok_or_else(whole)?;
        let (head, body) = rest.split_once("</head><body").ok_or_else(whole)?;
        let mut start = body.find('>').ok_or_else(whole)? + 1;
        while body[start..].starts_with("<script") {
            start += body[start..].find("</script>").ok_or_else(whole)? + "</script>".len();
        }
        let content = &body[start..];
        let first_script = content.find("<script").ok_or_else(whole)?;
        let mut shell = Self {
            parts: Default::default(),
            // Use only a script whose hash the published page already allows.
            place_boxes: content[first_script..].starts_with(&projection::placement_script()),
            classes: census.css_sheet.classes_in(head),
            keys: shared.keys.get(file).cloned().unwrap_or_default(),
            pattern: shared.shells.contains(file)
                || !plan.query_params.is_empty() && !url.contains('?'),
            row_paths: shared.row_paths.contains(file),
            guarded,
        };
        let view = plan.boot_document(url, true).map_err(|d| d.message)?;
        let page = recipe.page(&view, &shared.routes, &shell, false)?;
        let (head, rest) =
            output::before_metadata(head, census.pointer.sheets().1).ok_or_else(whole)?;
        let tags = crate::head::tags(&page.head);
        let rest = rest.strip_prefix(&tags).ok_or_else(whole)?;
        // The images stand before the first style, also where the published page asks for none.
        let (head, sheets) = head.split_at(head.find("<style").ok_or_else(whole)?);
        let preloads = crate::output::image_preloads(&page);
        let head = head.strip_suffix(&preloads).ok_or_else(whole)?;
        // The placement scripts belong to the markup, even when its rows change on a request.
        let scripts = content
            .strip_prefix(&page.html)
            .filter(|tail| tail.starts_with("<script") && recipe.title(&page) == title)
            .ok_or("A request cannot render the published view of this page")?;
        shell.parts = [
            format!("{before}<title>"),
            format!("</title>{head}"),
            sheets.to_owned(),
            format!("{rest}</head><body{}", &body[..start]),
            scripts.to_owned(),
        ];
        Ok(shell)
    }

    pub(super) fn document(
        &self,
        recipe: &Recipe,
        settled: &DevStyleSnapshot,
        documents: &[(String, String)],
        (requested, url): (&str, &str),
        answers: Answers,
        language: Option<&str>,
    ) -> Result<Answer, Answer> {
        let page = recipe
            .page(settled, documents, self, true)
            .map_err(Answer::refused)?;
        let [title, images, metadata, markup, scripts] = &self.parts;
        let localized;
        let title = if let Some(tag) = non_base_language(settled.plan(), language) {
            let dir = pick(settled.plan().direction_in(tag) == "rtl", r#" dir="rtl""#);
            let (_, rest) = title
                .split_once("><head>")
                .ok_or_else(|| Answer::refused("Missing document head"))?;
            localized = format!(r#"<!doctype html><html lang="{tag}"{dir}><head>{rest}"#);
            &localized
        } else {
            title
        };
        let visible;
        let markup = if language.is_some() {
            visible = markup.replacen(crate::texts::HIDE, "", 1);
            &visible
        } else {
            markup
        };
        let hides = self.guarded.map(|head| hides_elsewhere(head, requested));
        let html: [&str; 11] = [
            title,
            &recipe.title(&page),
            images,
            &crate::output::image_preloads(&page),
            metadata,
            &crate::head::tags(&page.head),
            hides.as_deref().unwrap_or_default(),
            markup,
            &page.html,
            &answers.script(&recipe.digest, url, language),
            scripts,
        ];
        Ok(Answer {
            left_out: answers.left_out,
            ..Answer::document(page.head.status.unwrap_or(200), html.concat())
        })
    }
}

/// The replies that settled a page, in the shape that the client's own transport gives them.
#[derive(Default)]
pub(super) struct Answers {
    pub waves: usize,
    replies: BTreeMap<usize, BTreeMap<String, serde_json::Value>>,
    pub left_out: BTreeSet<String>,
    browser_asks: BTreeSet<String>,
    failure_reads: BTreeSet<usize>,
}

/// What the document says of `reply` if it gives a value ([`Answers::keep`]). For a `keep`
/// resource it adds the headers that decide whether the browser may store the answer, and for a
/// live one the tag that the next ask names.
pub(super) fn sent(plan: &exact_plan::Plan, request: &Request, reply: &Reply) -> serde_json::Value {
    match reply {
        Reply::Response {
            status: status @ 200..=299,
            body,
            headers,
        } => {
            let mut sent = json!({"status": status, "body": String::from_utf8_lossy(body)});
            let named = |header| {
                let named = headers.iter();
                let named = named.filter(|(name, _)| name.eq_ignore_ascii_case(header));
                named.map(|(_, value)| value.as_str()).collect::<Vec<_>>()
            };
            let mut rows = plan.resources.iter();
            let row = rows.find(|row| plan.str(row.name) == request.target());
            if row.is_some_and(|row| row.keep) {
                for (key, header) in [("cc", "cache-control"), ("vary", "vary")] {
                    sent[key] = json!(named(header).join(","));
                }
            }
            if row.is_some_and(|row| crate::live_reads::live(plan, plan.str(row.source))) {
                if let Some(tag) = named("etag").first() {
                    sent["etag"] = json!(tag.strip_prefix("W/").unwrap_or(tag));
                }
            }
            sent
        }
        Reply::Response { status, .. } => json!({"status": status}),
        Reply::Failed { kind, .. } => json!({"kind": format!("{kind:?}")}),
        Reply::Called(_) => json!({"kind": "Called"}),
        Reply::CalledTable(_) | Reply::Durable(_) => {
            unreachable!("a request reads over HTTP or from its host")
        }
    }
}

impl Answers {
    pub(super) fn new(recipe: &Recipe, resolves: bool) -> Self {
        Self {
            browser_asks: recipe.browser_asks[usize::from(resolves)].clone(),
            failure_reads: recipe.failure_reads.clone(),
            ..Self::default()
        }
    }

    /// Whether the browser asks for `target`, as [`needs_browser`] decided at preparation.
    pub(super) fn needs_browser(&mut self, target: &str) -> bool {
        let asks = self.browser_asks.contains(target);
        if asks {
            self.left_out.insert(target.to_owned());
        }
        asks
    }

    /// Whether an answer is too long to send twice. The browser asks for it. The document holds no
    /// body of a failure, so one of any length stays.
    pub(super) fn leaves_out(
        &mut self,
        engine: &mut CoreEngine,
        request: &Request,
        reply: &Reply,
    ) -> bool {
        let long = matches!(reply, Reply::Response { status: 200..=299, body, .. }
        if body.len() > ANSWER_BYTES && match request {
            Request::Get(work) => engine.reads_body(&work.capability, body),
            Request::Ask(_) => true,
        });
        if long {
            self.left_out.insert(request.target().into());
        }
        long
    }

    /// Keeps what [`sent`] says for the client, after the engine has read the reply. If that gave no
    /// value, the document holds nothing of the body but the reason, and that only for an app that
    /// reads it.
    pub(super) fn keep(
        &mut self,
        engine: &CoreEngine,
        request: &Request,
        mut sent: serde_json::Value,
    ) {
        let plan = engine.plan();
        let mut rows = plan.resources.iter();
        let Some(index) = rows.position(|r| plan.str(r.name) == request.target()) else {
            return;
        };
        let reads = engine.document.as_ref();
        if let Some(failure) = reads.and_then(|reads| reads.failure.as_ref()) {
            if sent.get("body").is_some() {
                sent = json!({"kind": "Decode"});
            }
            if self.failure_reads.contains(&index) {
                if let Value::Option(Some(record)) = WorkFailure::option(Some(failure)) {
                    if let Value::Record(fields) = &*record {
                        sent["code"] = json!(fields[0].as_str());
                        sent["reason"] = json!(fields[2].as_str());
                    }
                }
            }
        }
        self.replies
            .entry(index)
            .or_default()
            .insert(request.address().to_owned(), sent);
    }

    fn script(&self, digest: &str, url: &str, language: Option<&str>) -> String {
        let lang = language
            .map(|tag| format!(r#" data-exact-language="{tag}""#))
            .unwrap_or_default();
        let indices = crate::resource::comma(self.replies.keys()).replace(',', " ");
        let data = json!(self.replies).to_string();
        // The opening script cannot tell what it does not start, so it asks for the whole page.
        let rest = pick(!self.left_out.is_empty(), r#" data-exact-rest="1""#);
        format!(
            r#"<script type="application/json" {}="{indices}" data-exact-plan="{digest}" data-exact-url="{}" data-exact-waves="{}"{rest}{lang}>{}</script>"#,
            request_answers::MARK,
            projection::escape(url),
            self.waves,
            crate::sanitize::escape_inline_script(&data)
        )
    }
}
