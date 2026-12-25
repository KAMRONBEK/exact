import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { posix } from "node:path";
import { driverVerbs } from "../../web/tests/bar-driver.mjs";

const base = process.env.FIXTURE_ROOT ? new URL(`file://${process.env.FIXTURE_ROOT}/apps/web-fixture/`) : new URL("./", import.meta.url);
const read = (name: string) => readFileSync(new URL(name, base), "utf8");
const messagesFrom = (source: string): string[] => JSON.parse(source.match(/^  derive messages = (\[.*\])$/m)![1]);
const messages = messagesFrom(read("app.contract"));
const app = read("app.contract");
const article = read("article.contract");
const bar = Bun.TOML.parse(read("bar.toml")) as any;
const routeBytes = Bun.TOML.parse(read("../../web/ratchets/fixture_root_routes.toml"))
  .fixture_root_routes as Record<string, { script: number; script_brotli: number }>;

test("the retained timing policy describes when ceilings are judged", () => {
  expect(bar.measures.lab_record.judged).toBe(
    "The driver judges retained timing ceilings with --lab or when recording. " +
    "Take those readings on a recorded host doing nothing else. " +
    "Other readings report retained timing crossings as findings. " +
    "Zero ceilings for script work, CLS ceilings and absolute bars are judged in every reading.",
  );
});

function exists(target: string, source = app + "\n" + article) {
  if (source.includes(`testId="${target}"`)) return true;
  // These repeated targets are backed by the actual declared product/feed values.
  const product = target.match(/^product-(.+)$/);
  if (product) return source.includes('testId=`product-${p.id}`') && source.includes(`id="${product[1]}"`);
  const live = target.match(/^live-item-(\d+)$/);
  return !!live && +live[1] < messagesFrom(source).length
    && source.includes('testId=`live-item-${i}`');
}

function entrySource(row: any) {
  if (!row.entry_source) return app + "\n" + article;
  const seen = new Set<string>();
  function load(name: string): string {
    if (seen.has(name)) return "";
    seen.add(name);
    const source = read(name);
    return source + [...source.matchAll(/^use .+ from "(\.[^"]+)"$/gm)]
      .map(m => "\n" + load(posix.join(posix.dirname(name), m[1]))).join("");
  }
  return load(row.entry_source);
}

function checkTargets(row: any) {
  const source = entrySource(row);
  const steps = [...row.interaction, ...bar.measures.repeat.steps];
  const targets = [row.ready, row.away_ready, ...row.stateful_regions,
    ...steps.flatMap((step: any) => [step.target, step.outcome, ...(step.outcomes ?? [])]).filter(Boolean)];
  const missing = targets.map((target: string) => target.startsWith("$") ? row[target.slice(1)] : target)
    .filter((target: string) => !exists(target, source));
  expect([...new Set(missing)], `${row.name} targets in ${row.entry_source ?? bar.source}`).toEqual([]);
}

test("a target rendered only by another entry is refused", () => {
  const row = bar.route.find((r: any) => r.name === "counter");
  const seed = { ...row, entry_source: "counter/app.contract", ready: "marketing-page" };
  expect(exists(seed.ready)).toBe(true);
  expect(() => checkTargets(seed)).toThrow("marketing-page");
});

test("the web workload covers every route, URL section and driver target", () => {
  const table = app.split("routes nav:\n")[1].split("\n\n")[0];
  const routes = [...table.matchAll(/^  ([\w-]+)(?: "([^"]+)")?/gm)]
    .map((m) => [m[1], m[2] ?? "<unmatched>"]);
  expect(bar.route.map((r: any) => [r.name, r.pattern]).sort()).toEqual(routes.sort());
  expect(new Set(bar.route.map((r: any) => r.name)).size).toBe(routes.length);
  for (const row of bar.route) {
    checkTargets(row);
    expect(row.url_states).toContain(row.entry_url);
    expect(row.interaction.length).toBeGreaterThan(0);
    for (const name of row.measures) expect(bar.measures[name]).toBeDefined();
    expect(row.cls_max).toBe(row.client_structural_branch ? 0.1 : 0);
    for (const step of [...row.interaction, ...bar.measures.repeat.steps]) {
      expect(driverVerbs).toContain(step.op);
      if (step.op === "wait-for") expect(step.timeout_ms).toBeGreaterThan(0);
    }
  }
  const docs = bar.route.find((r: any) => r.name === "docs");
  for (const match of article.matchAll(/section id="([^"]+)"/g)) {
    expect(docs.url_states).toContain(`/docs#${match[1]}`);
  }
  const prose = [...article.matchAll(/^        text ("(?:\\.|[^"\\])*")$/gm)]
    .map((m) => JSON.parse(m[1])).join(" ");
  expect(prose.split(/\s+/).length).toBeGreaterThanOrEqual(bar.article_min_words);
  expect(article).toContain('markup="markdown"');
  expect(article).toContain('table testId="article-table"');
  for (const row of bar.route) {
    const ceiling = routeBytes[row.ratchet_document];
    expect(ceiling, row.ratchet_document).toBeDefined();
    if (!row.stateful_regions.length) {
      expect(ceiling.script).toBe(Buffer.byteLength(read("../../web/src/back-reload.js")));
      expect(ceiling.script_brotli).toBe(bar.measures.script.static_max);
    }
  }
  expect(app).not.toMatch(/^\s*(resource|mutation) /m);
  expect(app + article).not.toMatch(/https?:\/\//);
});


test("feed targets come from source messages, including the final required row", () => {
  const live = bar.route.find((r: any) => r.name === "live");
  expect(live.feed.messages).toEqual(messages);
  expect(live.feed.count).toBe(messages.length);
  for (const step of live.interaction) {
    const index = step.target?.match(/^live-item-(\d+)$/)?.[1];
    if (index) expect(messages[+index], step.target).toBeDefined();
  }
  const shortened = app.replace(', "Shelf cleared"', "");
  expect(messagesFrom(shortened)).toHaveLength(messages.length - 1);
  expect(messagesFrom(shortened)[4]).toBeUndefined();
  expect(exists("live-item-4", shortened)).toBe(false);
});

test("each route selecting INP produces a named input and presented outcome there", () => {
  expect(bar.measures.inp.presentation_allowance).toEqual({
    name: "isolated browser presentation delay", maximum_per_100: 1,
  });
  for (const row of bar.route.filter((r: any) => r.measures.includes("inp"))) {
    const inputs = row.interaction.filter((s: any) => s.measure === "inp");
    expect(inputs.length, row.name).toBe(1);
    for (const input of inputs) {
      expect(["tap", "type"]).toContain(input.op);
      expect(exists(input.target, entrySource(row)), input.target).toBe(true);
      expect(exists(input.outcome, entrySource(row)), input.outcome).toBe(true);
      expect(input.timing === "browser-navigation").toBe(row.name === "products");
      if (row.name === "products") expect(input.outcome).toBe("product-list");
      for (const outcome of input.outcomes ?? [input.outcome]) {
        expect(row.interaction.some((step: any) => step.op === "wait-for" && step.target === outcome)
          || input.op === "type" && outcome === input.target).toBe(true);
      }
      expect(row.interaction.some((s: any) => s.op === "wait-for" && s.target === input.outcome)
        || input.op === "type" && input.outcome === input.target).toBe(true);
    }
  }
  const live = bar.route.find((r: any) => r.name === "live");
  const mark = live.interaction.findIndex((s: any) => s.measure === "inp");
  expect(mark).toBeGreaterThan(live.interaction.findIndex((s: any) => s.target === "live-item-0"));
  expect(mark).toBeLessThan(live.interaction.findIndex((s: any) => s.target === "live-item-4"));
});

test("Back restores feed progress and only a fresh navigation checks restart", () => {
  const steps = bar.route.find((r: any) => r.name === "live").interaction;
  const back = steps.findIndex((s: any) => s.op === "back");
  const fresh = steps.findIndex((s: any, i: number) => i > back && s.op === "navigate" && s.url === "/live");
  expect(fresh).toBeGreaterThan(back);
  expect(steps.slice(back + 1, fresh).find((s: any) => s.target === "live-count").predicate).toContain("text=5 updates");
  expect(steps.slice(fresh + 1).find((s: any) => s.target === "live-count").predicate).toContain("text=0 updates");
  expect(app).not.toContain("task reset");
  const follow = app.split("  action follow(url: string):\n")[1].split("  action increment")[0];
  expect(follow).toContain("tick = 0");
  expect(follow.indexOf("tick = 0")).toBeLessThan(follow.indexOf("nav = next"));
  expect(article).not.toContain("task feed mount");
});

test("price text handles a singular value without a count diagnostic", () => {
  expect([...app.matchAll(/text `\$\{p.price\} \$\{p.price == 1 \? "token" : "tokens"\}`/g)]).toHaveLength(2);
  expect(app).not.toContain("${p.price} tokens");
});

test("compiled route replay resolves every driver target", () => {
  const result = Bun.spawnSync(["cargo", "test", "--locked", "-q", "-p", "exact-fixture-workload", "--test", "web"], {
    cwd: new URL("../../", import.meta.url).pathname,
    env: process.env,
  });
  expect(result.exitCode, new TextDecoder().decode(result.stderr) + new TextDecoder().decode(result.stdout)).toBe(0);
}, 60000);
