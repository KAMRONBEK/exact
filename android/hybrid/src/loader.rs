use super::*;
use exact_core_engine::HttpOwner;

impl Session {
    pub(crate) fn pump_loader(&mut self, now_ms: u64) {
        #[cfg(all(exact_native, exact_geometry_observers))]
        {
            self.sizes.now_ms = self.sizes.now_ms.max(now_ms);
        }
        #[cfg(all(exact_native, exact_dialogs))]
        {
            self.dialogs.last_now_ms = self.dialogs.last_now_ms.max(now_ms);
        }
        #[cfg(exact_local_calls)]
        self.pump_with_local_calls(now_ms);
        #[cfg(all(exact_app_library, not(exact_local_calls)))]
        self.pump_with_app_libraries(now_ms);
        #[cfg(all(
            feature = "ibex-carrier",
            not(exact_local_calls),
            not(exact_app_library)
        ))]
        core_engine::pump_loader_with_ibex(
            &mut self.engine,
            &mut self.loader,
            &mut self.transport,
            &mut self.ibex,
            now_ms,
        );
        #[cfg(not(any(feature = "ibex-carrier", exact_local_calls, exact_app_library)))]
        let _ = self
            .loader
            .pump(core(&mut self.engine), &mut self.transport, now_ms);
        #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
        self.engine.settle();
        let end = self.engine.next_turn_index();
        #[cfg(any(test, exact_android_diagnostics))]
        for index in std::mem::replace(&mut self.next_report, end)..end {
            if self.error.is_empty() {
                self.error = turn_refusal(&self.engine, index).unwrap_or_default();
            }
            log_warning(turn_warning(&self.engine, index));
            log_warning(self.engine.next_limit());
        }
        #[cfg(any(test, exact_android_diagnostics))]
        self.unset_warnings()
            .for_each(|line| log_warning(Some(line)));
        self.engine.forget_turns(end);
        #[cfg(exact_rust_sources)]
        self.dispatch_sources(now_ms);
    }

    /// Take newly issued HTTP requests queued by the loader since the previous call.
    pub fn take_http_requests(&mut self) -> Vec<PendingHttp> {
        let mut started = std::mem::take(&mut self.transport.started);
        for request in &mut started {
            let exchange = self.transport.exchanges.get(&request.id);
            let asker = exchange.and_then(|x| self.loader.asker(x));
            request.picture = asker.is_some_and(|cap| cap.picture.is_some());
            let owner = asker.and_then(|cap| self.engine.http_owner(cap));
            request.write = exact_service_http::is_write_request(&request.method, &request.headers)
                && !matches!(owner, Some(HttpOwner::Resource(_)));
            let limit = asker.and_then(|cap| self.engine.request_limit(cap));
            request.limit = limit.unwrap_or(0);
            #[cfg(exact_local_calls)]
            if let Some(seal) = self.engine.account_seal() {
                // Only a checked seal can produce the NUL prefix. The fetch encoder
                // rejects NUL in both literal headers and interpolated arguments.
                for (key, value) in &mut request.headers {
                    if key.eq_ignore_ascii_case("Authorization") {
                        if let Some(name) = value
                            .strip_prefix("Bearer \u{1}")
                            .and_then(|v| v.strip_prefix(seal))
                            .and_then(|v| v.strip_suffix('\u{1}'))
                        {
                            *value = format!("\0{name}");
                        }
                    }
                }
            }
        }
        started
    }

    /// Take IDs of already-dispatched HTTP requests cancelled by the loader (`LLP 1240.001` D4),
    /// and of those whose picture the host can free.
    pub fn take_aborted_http(&mut self) -> Vec<u64> {
        #[cfg(any(exact_source_pictures, not(target_os = "android")))]
        self.transport
            .aborted
            .append(&mut self.transport.released.lock().unwrap());
        std::mem::take(&mut self.transport.aborted)
    }

    /// Take the updated `EXKP` kept-answers image when a committed turn changed a `keep` resource
    /// (`LLP 1240.002` D4); returns `None` on unrelated turns.
    pub fn take_kept(&mut self) -> Option<Vec<u8>> {
        self.engine.take_kept()
    }

    /// Deliver an HTTP response for a previously issued request.
    pub fn complete_http(
        &mut self,
        id: u64,
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        now_ms: u64,
    ) -> bool {
        let Some(exchange) = self.transport.exchanges.remove(&id) else {
            return false;
        };
        #[cfg(any(exact_source_pictures, not(target_os = "android")))]
        if (200..300).contains(&status) {
            let asker = self.loader.asker(&exchange);
            if let Some(picture) = asker.and_then(|cap| cap.picture.as_ref()) {
                let released = self.transport.released.clone();
                picture.on_release(move || released.lock().unwrap().push(id));
            }
        }
        let verdict = self.loader.complete(
            &exchange,
            Reply::Response {
                status,
                headers,
                body,
            },
            now_ms,
        );
        self.pump_loader(now_ms);
        matches!(verdict, Verdict::Queued | Verdict::Accepted)
    }

    /// Deliver an HTTP transport failure for a previously issued request.
    pub fn fail_http(&mut self, id: u64, now_ms: u64) -> bool {
        self.fail_http_with(id, FailureKind::Network, "network error".into(), now_ms)
    }

    /// Deliver a typed HTTP transport failure (`Network`, `Refused`, or `Timeout`) with detail
    /// (`LLP 1240.001` D4).
    pub fn fail_http_with(
        &mut self,
        id: u64,
        kind: FailureKind,
        message: String,
        now_ms: u64,
    ) -> bool {
        let Some(exchange) = self.transport.exchanges.remove(&id) else {
            return false;
        };
        let verdict = self
            .loader
            .complete(&exchange, Reply::Failed { kind, message }, now_ms);
        self.pump_loader(now_ms);
        matches!(verdict, Verdict::Queued | Verdict::Accepted)
    }
}

#[cfg(exact_picture_cache)]
impl Session {
    /// A store needs the account even when the last row has left. Prefix the HTTP
    /// frame with the account and one source and refresh bit per request.
    pub(crate) fn picture_frame(
        &mut self,
        config: &str,
        requests: &[PendingHttp],
    ) -> Result<Vec<u8>, String> {
        fn text(bytes: &mut Vec<u8>, value: &str) -> Result<(), String> {
            let len = u32::try_from(value.len()).map_err(|_| "pictureCache name too long")?;
            bytes.extend(len.to_le_bytes());
            bytes.extend(value.as_bytes());
            Ok(())
        }
        let (slot, sources) = config
            .split_once(',')
            .ok_or("missing pictureCache sources")?;
        let account = self
            .engine
            .slot_by_name(slot)
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if self.transport.picture_account.as_deref() != Some(account) {
            self.transport.picture_account = Some(account.into());
        } else if requests.is_empty() {
            return Ok(Vec::new());
        }
        let mut bytes = Vec::new();
        text(&mut bytes, account)?;
        let frame = crate::encode_http_requests(requests)?;
        bytes.extend(&frame[..4]);
        for request in requests {
            let cap = self
                .transport
                .exchanges
                .get(&request.id)
                .and_then(|x| self.loader.asker(x));
            let mut selected = ("", false);
            if let Some(picture) = cap.and_then(|c| c.picture.as_ref()) {
                picture.with_source(|name, refresh, _| {
                    if let Some(source) = sources.split(',').find(|s| *s == name) {
                        selected = (source, refresh);
                    }
                });
            }
            text(&mut bytes, selected.0)?;
            bytes.push(u8::from(selected.1));
        }
        bytes.extend(frame);
        Ok(bytes)
    }
}

#[cfg(all(test, exact_picture_cache))]
#[test]
fn picture_frame_distinguishes_a_refresh_and_reports_an_idle_account() {
    let plan = contract::compile(
        r#"source thumb(token: string) -> Image
  url "https://photos.example/thumb"
  header "Authorization" "Bearer {token}"

component App
  state account = "a"
  resource picture = thumb(account)
  action again()
    refresh picture
  view
    button "Again" press=again
"#,
    )
    .unwrap()
    .encode();
    let mut session = Session::boot(
        &plan,
        1,
        exact_engine_api::DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let frame = |session: &mut Session| {
        let requests = session.take_http_requests();
        session.picture_frame("account,thumb", &requests).unwrap()
    };
    assert!(frame(&mut session).starts_with(b"\x01\0\0\0a\x01\0\0\0\x05\0\0\0thumb\0"));
    assert!(frame(&mut session).is_empty());
    session.take_and_acknowledge_delta().unwrap();
    let scene = session.snapshot();
    let node = session.roots()[0];
    let generation = scene.item(node).unwrap().node.generation;
    assert!(session.press(scene.header.revision, node, generation, 1));
    assert!(frame(&mut session).starts_with(b"\x01\0\0\0a\x01\0\0\0\x05\0\0\0thumb\x01"));
}
