import { expect, test } from 'bun:test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { staticPublication } from '../serve/static-publication.mjs';
import { webPublisher, withBrowserApp } from './support/browser.mjs';

const CONTRACT = `type Part = { path: string, start: number, end: number? }
type Sent = { status: number, etag: string?, tags: string[] }
component App:
  state path = ""
  resource note = greet("Ada", ["a", "b"]) as shape string
  mutation sent as shape Sent
  action choose(files: Picked[]):
    path = files.map(file => file.path).join("")
  action send(start: number, end: number?):
    send sent = sendPart(Part(path=path, start=start, end=end))
  action stray:
    send sent = sendPart(Part(path="app:/data/other", start=0, end=none))
  action crash:
    send sent = sendPart(Part(path="", start=0, end=none))
  action hang:
    send sent = sendPart(Part(path="hang", start=0, end=none))
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button "Tap" press=tap
      text \`\${taps} taps\` testId="taps"
      text note testId="note"
      text path testId="path"
      input type="file" aria-label="Clip" change=choose testId="file"
      button "Part" press=send(1, some(4))
      button "Rest" press=send(4, some(6))
      button "Past" press=send(4, some(9))
      button "Stray" press=stray
      button "Crash" press=crash
      button "Hang" press=hang
      if pending(sent):
        text "Sending" testId="answer"
      else:
        match failure(sent):
          some(f):
            text f.message testId="answer"
          none:
            text \`\${sent?.status ?? 0} \${sent?.etag ?? "-"} \${(sent?.tags ?? []).length}\` testId="answer"
`;

const APP = `export function pickFiles(files: File[]) {
  return files.map(file => ({path: URL.createObjectURL(file), name: file.name, type: file.type, size: file.size}))
}`;

const RUST = `use exact_app::{http, Error};
use exact_types::{Part, Sent};
use std::cell::Cell;

exact_app::export!(Upload: greet, sendPart);

#[derive(Default)]
struct Upload(Cell<u32>);

impl Upload {
    async fn greet(&self, name: String, marks: Vec<String>) -> Result<String, Error> {
        Ok(format!("{name} {}", marks.len()))
    }

    async fn send_part(&self, part: Part) -> Result<Sent, Error> {
        assert!(!part.path.is_empty(), "no path");
        if part.path == "hang" {
            std::future::pending::<()>().await;
        }
        self.0.set(self.0.get() + 1);
        let request = http::put("/part").header("x-asked", self.0.get().to_string());
        let request = match part.end {
            Some(end) => request.body_file_range(part.path, part.start as u64, (end - part.start) as u64),
            None => request.body_file(part.path),
        };
        let reply = request.send().await?;
        Ok(Sent {
            status: reply.status.into(),
            etag: reply.header("etag").map(str::to_owned),
            tags: reply.body.split(|b| *b == b',').map(|_| "t".to_owned()).collect(),
        })
    }
}
`;

async function publish(app, contract, rust, script, c) {
  const site = join(app, 'site');
  const write = (file, text) => writeFileSync(join(app, file), text);
  write('app.json', JSON.stringify({
    app: {id: 'org.exact.fixture.rust-upload', name: 'Upload'},
    modules: ['app-sources'],
    grants: ['net.fetch self'],
    host: {web: {csp: {'img-src': ['https://pictures.example.com']}}},
  }));
  write('app.contract', contract);
  if (script) write('app.ts', script);
  write('app.rs', rust);
  if (c) write('app.c', c);
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--json']);
  expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
  writeFileSync(site + '.json', build.stdout);
  return {site, policy: (await staticPublication(site)('/')).found.policy};
}

function serve({site, policy}, answer) {
  return Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      const file = Bun.file(join(site, path === '/' ? 'index.html' : path));
      if (request.method !== 'GET' || !await file.exists()) return answer(path, request);
      return new Response(file, path === '/' ? {headers: {'content-security-policy': policy}} : {});
    },
  });
}

async function open(browser, url) {
  const page = await browser.newPage();
  page.on('pageerror', error => console.error(error.message));
  page.setDefaultTimeout(10000);
  await page.goto(url);
  return page;
}

async function click(page, name, field, text) {
  await page.getByRole('button', {name, exact: true}).click();
  const output = page.getByTestId(field);
  await output.filter({hasText: text}).waitFor().catch(async error => {
    throw Error(`${name} showed ${await output.textContent()} instead of ${text}: ${error}`);
  });
}

test('a compiled source sends a range of a picked file', async () => {
  await withBrowserApp('rust-upload', async (app, browser) => {
    const published = await publish(app, CONTRACT, RUST, APP);
    expect(published.policy).toContain("'wasm-unsafe-eval'");
    const received = [];
    const answers = [
      new Response(null, {status: 307, headers: {location: '/moved'}}), new Response(null, {status: 503}),
      new Response(null, {status: 308, headers: {location: '/moved'}}),
      new Response('a,b,c', {status: 200, headers: {etag: 'e1'}}), new Response('', {status: 200}),
    ];
    const server = serve(published, async (path, request) => {
      const {headers} = request;
      received.push([path, await request.text(), headers.get('content-length'), headers.get('content-type'), headers.get('x-asked')]);
      return answers.shift();
    });
    try {
      const page = await open(browser, server.url.href);
      const answer = (button, text) => click(page, button, 'answer', text);
      const choose = async text => {
        const path = page.getByTestId('path');
        const before = await path.textContent();
        await page.getByTestId('file').setInputFiles({name: 'clip.mp4', mimeType: 'video/mp4', buffer: Buffer.from(text)});
        await path.filter({hasText: 'blob:'}).waitFor();
        await page.waitForFunction(last => document.querySelector('[data-testid=path]').textContent !== last, before);
      };
      await page.getByTestId('note').filter({hasText: 'Ada 2'}).waitFor();
      await choose('abcdef');
      await answer('Part', '503 - 1');
      await answer('Part', '200 e1 3');
      await answer('Rest', '200 - 1');
      const sent = [
        ['/part', 'bcd', '3', null, '1'], ['/moved', 'bcd', '3', null, '1'],
        ['/part', 'bcd', '3', null, '2'], ['/moved', 'bcd', '3', null, '2'],
        ['/part', 'ef', '2', null, '3'],
      ];
      expect(received).toEqual(sent);
      await answer('Past', 'exceeds remaining bytes 2');
      await answer('Stray', 'private');
      await choose('ab');
      await answer('Part', 'exceeds remaining bytes 1');
      await page.evaluate(() => URL.revokeObjectURL(document.querySelector('[data-testid=path]').textContent));
      await answer('Part', 'picked file');
      await answer('Hang', 'Sending');
      await click(page, 'Tap', 'taps', '1 taps');
      await answer('Crash', /unreachable|trap|panic/i);
      expect(received).toEqual(sent);
    } finally {
      server.stop(true);
    }
  });
}, 180000);

const WORK = `component App:
  state path = ""
  mutation told as shape string
  action choose(files: Picked[]):
    path = files.map(file => file.path).join("")
  action ask(kind: string):
    send told = tell(kind, path)
  view:
    column:
      input type="file" aria-label="Clip" change=choose testId="file"
      text path testId="path"
${['get', 'post', 'cached', 'miss', 'large', 'denied', 'transfer', 'escape'].map(kind => `      button "${kind}" press=ask("${kind}")`).join('\n')}
      if pending(told):
        text "Asking" testId="told"
      else:
        match failure(told):
          some(f):
            text f.message testId="told"
          none:
            text told ?? "-" testId="told"
`;

const WORK_RUST = `use exact_app::{http, Error};

exact_app::export!(Work: tell);

#[derive(Default)]
struct Work;

impl Work {
    async fn tell(&self, kind: String, path: String) -> Result<String, Error> {
        let request = match kind.as_str() {
            "transfer" => {
                let mut events = http::transfer_events();
                let info = http::background_upload("/start", path).id("part").start().await?;
                let event = events.next().await.unwrap();
                assert!(matches!(event, http::TransferEvent::Completed { status: 201, bytes_done: 6, .. }));
                let saved = http::background_transfer("part").await?.unwrap();
                assert_eq!(saved.bytes_done, info.bytes_done);
                assert!(http::forget_background_transfer("part").await?);
                return Ok(format!("{} {} {}", info.status.unwrap(), info.bytes_done,
                    String::from_utf8_lossy(&info.response_body.unwrap())));
            }
            "escape" => http::put("/escape").body_file(path),
            "cached" => http::get("/get").header("Cache-Control", "only-if-cached"),
            "miss" => http::get("/missing").header("Cache-Control", "only-if-cached"),
            "denied" => http::get("https://denied.invalid/path"),
            "post" => http::post("/post").body("{}"),
            other => http::get(format!("/{other}")),
        };
        let reply = request.send().await?;
        Ok(format!("{} {}", reply.status, reply.body.len()))
    }
}
`;

const UPLOAD_C = `#include "exact_types.h"

typedef struct { int unused; } App;

static void done(exact_call *call, const exact_transfer_reply *reply, void *context) {
    (void)context;
    if (!reply->ok) {
        exact_fail_str(call, reply->code, reply->message);
        return;
    }
    exact_answer_sendClip(call, exact_str_lit("sent"));
}

static void sendClip(App *app, exact_call *call, exact_str path) {
    (void)app;
    exact_str file = exact_str_dup(path);
    exact_transfer_opts opts = {0};
    opts.upload = true;
    opts.url = "/clip";
    opts.file_path = file.data;
    exact_transfer_start(call, &opts, done, NULL, NULL);
    exact_str_free(&file);
}

EXACT_EXPORT(App, sendClip);
`;

test('compiled HTTP obeys cache policy, upload redirects and origin grants', async () => {
  await withBrowserApp('rust-work', async (app, browser) => {
    const contract = WORK.replace('  view:', '  action clip:\n    send told = sendClip(path)\n  view:');
    const published = await publish(app, contract, WORK_RUST, APP, UPLOAD_C);
    const received = [];
    const other = Bun.serve({hostname: '127.0.0.1', port: 0, fetch() {
      received.push('ungranted');
      return new Response('leaked', {headers: {'access-control-allow-origin': '*'}});
    }});
    const server = serve(published, async (path, request) => {
      received.push([path, request.method, await request.text()]);
      if (path === '/post') return new Response('ok');
      if (path === '/escape') return Response.redirect(other.url.href, 307);
      if (path === '/start') return new Response(null, {status: 308, headers: {location: '/finish'}});
      if (path === '/finish') return new Response('saved', {status: 201});
      return new Response(new Uint8Array(path === '/large' ? 16777217 : 9), {headers: {'cache-control': 'max-age=600'}});
    });
    try {
      const page = await open(browser, server.url.href);
      const ask = (name, text) => click(page, name, 'told', text);
      await ask('get', '200 9');
      await ask('post', '200 2');
      await ask('cached', '200 9');
      await ask('miss', /504|cache|fetch/i);
      await ask('denied', 'Grant net.fetch');
      await ask('large', '200 16777217');
      await page.getByTestId('file').setInputFiles({name: 'clip', mimeType: 'text/plain', buffer: Buffer.from('abcdef')});
      await page.getByTestId('path').filter({hasText: 'blob:'}).waitFor();
      const [entry] = new Bun.Glob('assets/app.*.mjs').scanSync(published.site);
      const result = await page.evaluate(async entry => {
        const {sendClip} = await import('/' + entry);
        const create = URL.createObjectURL;
        let temporary;
        URL.createObjectURL = file => temporary = create.call(URL, file);
        try {
          const answer = await sendClip(new File(['xyz'], 'direct.txt'));
          const live = await fetch(temporary).then(() => true, () => false);
          return [answer, temporary.startsWith('blob:'), live];
        } finally {
          URL.createObjectURL = create;
        }
      }, entry);
      expect(result).toEqual(['sent', true, false]);
      await ask('transfer', '201 6 saved');
      await ask('escape', /fetch|redirect/i);
      expect(received).toEqual([
        ['/get', 'GET', ''], ['/post', 'POST', '{}'], ['/large', 'GET', ''],
        ['/clip', 'PUT', 'xyz'], ['/start', 'PUT', 'abcdef'], ['/finish', 'PUT', 'abcdef'], ['/escape', 'PUT', 'abcdef'],
      ]);
    } finally {
      other.stop(true);
      server.stop(true);
    }
  });
}, 180000);

test('a compiled source that fails to start leaves no worker and can retry', async () => {
  await withBrowserApp('rust-start', async (app, browser) => {
    const published = await publish(app, WORK, WORK_RUST, APP);
    const sent = [];
    const server = serve(published, path => {
      sent.push(path);
      return new Response('ok');
    });
    try {
      const page = await browser.newPage();
      const workers = [];
      page.on('worker', worker => workers.push(worker));
      page.setDefaultTimeout(10000);
      let failures = 0;
      await page.route('**/*.wasm', route => {
        if (failures++ < 2) return route.fulfill({contentType: 'application/wasm', body: 'broken'});
        return route.continue();
      });
      await page.goto(server.url.href);
      for (const name of ['get', 'post']) {
        await click(page, name, 'told', /WebAssembly|magic word|compile/i);
        expect(sent).toEqual([]);
      }
      await click(page, 'get', 'told', '200 2');
      expect(sent).toEqual(['/get']);
      expect(failures).toBe(3);
      expect(workers).toEqual([]);
    } finally {
      server.stop(true);
    }
  });
}, 180000);
