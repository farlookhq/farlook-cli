import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";

async function fixture(t, respond) {
  const dir = await mkdtemp(join(tmpdir(), "farlook-"));
  const server = createServer(async (req, res) => {
    let data = "";
    for await (const chunk of req) data += chunk;
    const result = respond(req, data && JSON.parse(data));
    res.writeHead(result.error ? 502 : 200, { "Content-Type": "application/json" });
    res.end(JSON.stringify(result));
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  t.after(async () => {
    server.close();
    await rm(dir, { recursive: true, force: true });
  });
  const env = {
    FARLOOK_API_KEY: "test-key",
    FARLOOK_BASE_URL: `http://127.0.0.1:${server.address().port}`,
  };
  const platform = process.platform === "win32" ? "windows" : process.platform;
  const arch = process.arch === "x64" ? "amd64" : process.arch;
  const binary = process.env.FARLOOK_TEST_BINARY ?? `public/cli/farlook-${platform}-${arch}${platform === "windows" ? ".exe" : ""}`;
  const run = (...args) => promisify(execFile)(binary, args, { env });
  return { dir, run };
}

test("monitor manages server schedules without polling or extracting locally", async t => {
  const id = "a".repeat(32);
  const url = "https://example.org/";
  const requests = [];
  const { run } = await fixture(t, (req, data) => {
    requests.push([req.method, req.url]);
    if (req.method === "POST") assert.deepEqual(data, { url, interval_seconds: 300, max_pages: 25, alerts: { email: "user@example.org" } });
    return { monitor: { id } };
  });
  await assert.rejects(run("monitor", url), { code: 1 });
  await assert.rejects(run("monitor", "create", url, "--interval", "1"), { code: 1 });
  await run("monitor", "create", url, "--interval", "300", "--site", "--max-pages", "25", "--email", "user@example.org");
  await run("monitor", "list");
  await run("monitor", "show", id);
  await run("monitor", "history", id, "--before", "91");
  await run("monitor", "stop", id);
  assert.deepEqual(requests, [
    ["POST", "/v1/monitors"], ["GET", "/v1/monitors"],
    ["GET", `/v1/monitors/${id}`], ["GET", `/v1/monitors/${id}/history?before=91`], ["DELETE", `/v1/monitors/${id}`],
  ]);
});

test("batch waits on the submitted job and keeps partial failures in stdout", async t => {
  const urls = ["https://example.org/", "https://example.com/"];
  const paths = [];
  const { run } = await fixture(t, (req, data) => {
    paths.push(req.url);
    assert.equal(req.headers.authorization, "Bearer test-key");
    if (req.method === "POST") {
      assert.deepEqual(data, { urls });
      return { job: { id: "abc", status: "pending" } };
    }
    return { job: { status: "succeeded", result: { pages: [], errors: [{ url: urls[0] }] } } };
  });
  const { stdout, stderr } = await run("batch-extract", ...urls, "--wait");
  assert.deepEqual(paths, ["/v1/batch-extract", "/v1/jobs/abc"]);
  assert.match(stderr, /abc/);
  assert.equal(JSON.parse(stdout).job.result.errors[0].url, urls[0]);
});

test("schema files are submitted as objects and invalid files never make a paid request", async t => {
  let requests = 0;
  const { run, dir } = await fixture(t, (req, data) => {
    requests++;
    return { schema: data.schema };
  });
  const path = join(dir, "schema.json");
  const schema = { type: "object", properties: { name: { type: "string" } } };
  await writeFile(path, JSON.stringify(schema));
  const extract = () => run("extract", "https://example.org/", "--schema", path);
  assert.deepEqual(JSON.parse((await extract()).stdout).schema, schema);
  await writeFile(path, "null");
  await assert.rejects(extract(), { code: 1 });
  assert.equal(requests, 1);
});
