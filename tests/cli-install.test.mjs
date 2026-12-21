import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { readFile, mkdtemp, rm, readdir } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";

const run = promisify(execFile);
const windows = process.platform === "win32";

test("install twice, then run the installed CLI outside the project", async t => {
  if (windows && !process.env.GITHUB_ACTIONS) return t.skip("Windows installer updates the user PATH");
  const cwd = await mkdtemp(join(tmpdir(), "Farlook test "));
  t.after(() => rm(cwd, { recursive: true, force: true }));
  const server = createServer(async (req, res) => {
    const file = req.url === "/install" ? "install.tar" : req.url.slice(1);
    if (!/^(install\.tar|farlook-[a-z0-9-]+(\.exe)?)$/.test(file)) return res.writeHead(404).end();
    try {
      res.end(await readFile(join("public/cli", file)));
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  t.after(() => server.close());
  const origin = `http://127.0.0.1:${server.address().port}`;
  const env = { ...process.env, HOME: cwd, SHELL: "/bin/bash", FARLOOK_DOWNLOAD_URL: origin };
  delete env.NODE_TEST_CONTEXT;
  const command = `mkdir fl-setup && curl -fsSL ${origin}/install | tar -xf - && "./fl-setup/run.cmd"`;
  const install = () => windows
    ? run("cmd.exe", ["/d", "/s", "/c", `"${command}"`], { cwd, env, windowsVerbatimArguments: true })
    : run("bash", ["-c", command], { cwd, env });
  for (let i = 0; i < 2; i++) {
    try {
      console.log((await install()).stdout);
    } catch (error) {
      console.log(error.stdout, await readdir(cwd));
      throw error;
    }
  }
  assert.ok(!(await readdir(cwd)).includes("fl-setup"));
  const { stdout } = windows
    ? await run("powershell.exe", ["-NoProfile", "-Command", "$env:Path=[Environment]::GetEnvironmentVariable('Path','User'); farlook --help"], { cwd })
    : await run("bash", ["-c", "source ~/.bashrc && farlook --help"], { cwd, env });
  assert.match(stdout, windows ? /^Usage: farlook\.exe / : /^Usage: farlook /);
  const binary = windows ? join(process.env.USERPROFILE, ".farlook/bin/farlook.exe") : join(cwd, ".local/bin/farlook");
  const result = await run(process.execPath, ["test", resolve("tests/cli.test.mjs")], {
    env: { ...env, FARLOOK_TEST_BINARY: binary },
  });
  console.log(result.stdout);
});
