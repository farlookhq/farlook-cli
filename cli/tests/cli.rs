use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
    thread,
};
use tiny_http::{Request, Response, Server};

const CLI: &str = env!("CARGO_BIN_EXE_farlook");

// Keep the server lifetime scoped to one test, even if the client panics.
fn serve(mut respond: impl FnMut(Request) + Send, run: impl FnOnce(&str)) {
    struct Stop<'a>(&'a Server);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.unblock();
        }
    }

    let server = Server::http("127.0.0.1:0").unwrap();
    thread::scope(|scope| {
        scope.spawn(|| {
            for req in server.incoming_requests() {
                respond(req);
            }
        });
        let _stop = Stop(&server);
        run(&format!("http://{}", server.server_addr()));
    });
}

fn execute(cmd: &mut Command, code: i32) -> Output {
    let output = cmd.output().unwrap();
    assert_eq!(output.status.code(), Some(code), "{cmd:?}: {output:?}");
    output
}

struct Client<'a> {
    binary: &'a Path,
    origin: &'a str,
    dir: &'a Path,
}

impl Client<'_> {
    fn run(&self, args: &[&str], code: i32) -> Output {
        execute(
            Command::new(self.binary)
                .current_dir(self.dir)
                .env("FARLOOK_API_KEY", "test-key")
                .env("FARLOOK_BASE_URL", self.origin)
                .env("NO_PROXY", "127.0.0.1")
                .args(args),
            code,
        )
    }
}

fn api(binary: &Path, replies: &[Value], run: impl FnOnce(Client)) -> Vec<(String, Value)> {
    let dir = tempfile::tempdir().unwrap();
    let mut calls = Vec::new();
    serve(
        |mut req| {
            assert!(
                req.headers().iter().any(
                    |h| h.field.equiv("Authorization") && h.value.as_str() == "Bearer test-key"
                )
            );
            let body = if req.method().as_str() == "POST" {
                serde_json::from_reader(req.as_reader()).unwrap()
            } else {
                Value::Null
            };
            let reply = replies.get(calls.len()).cloned().unwrap_or(json!({}));
            calls.push((format!("{} {}", req.method(), req.url()), body));
            req.respond(
                Response::from_string(reply.to_string()).with_header(
                    "Content-Type: application/json"
                        .parse::<tiny_http::Header>()
                        .unwrap(),
                ),
            )
            .unwrap();
        },
        |origin| {
            run(Client {
                binary,
                origin,
                dir: dir.path(),
            })
        },
    );
    assert_eq!(
        calls.len(),
        replies.len(),
        "unexpected API calls: {calls:?}"
    );
    calls
}

#[test]
fn check_status() {
    let status = json!({"authenticated":true,"scopes":["search"],"credits":null});
    let calls = api(Path::new(CLI), &[status], |client| {
        let out = client.run(&["status", "--json"], 0);
        let data: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data["source"], "FARLOOK_API_KEY");
        assert_eq!(data["scopes"], json!(["search"]));
        assert!(!data.to_string().contains("test-key"));
    });
    assert_eq!(calls[0].0, "GET /v1/auth/status");
}

#[cfg(unix)]
#[test]
fn unattended_and_logout() {
    let home = tempfile::tempdir().unwrap();
    let cli = || {
        let mut cmd = Command::new(CLI);
        cmd.env("HOME", home.path())
            .env_remove("FARLOOK_API_KEY")
            .env_remove("FARLOOK_BASE_URL");
        cmd
    };
    for action in ["login", "usage", "status"] {
        let out = execute(cli().arg(action), 1);
        assert!(String::from_utf8_lossy(&out.stderr).contains("farlook login"));
    }
    let dir = home.path().join(".farlook");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("api-key"), "private").unwrap();
    let out = execute(
        cli()
            .env("FARLOOK_BASE_URL", "http://localhost")
            .arg("usage"),
        1,
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("custom API origins"));
    execute(cli().arg("logout"), 0);
    assert!(!dir.join("api-key").exists());
}

#[test]
fn monitor() {
    check_monitor(Path::new(CLI));
}

fn check_monitor(binary: &Path) {
    let id = "a".repeat(32);
    let url = "https://example.org/";
    let replies = vec![json!({"monitor":{"id":id}}); 5];
    let calls = api(binary, &replies, |cli| {
        cli.run(&["monitor", url], 1);
        cli.run(&["monitor", "create", url, "--interval", "1"], 1);
        cli.run(
            &[
                "monitor",
                "create",
                url,
                "--interval",
                "300",
                "--site",
                "--max-pages",
                "25",
                "--email",
                "user@example.org",
            ],
            0,
        );
        cli.run(&["monitor", "list"], 0);
        cli.run(&["monitor", "show", &id], 0);
        cli.run(&["monitor", "history", &id, "--before", "91"], 0);
        cli.run(&["monitor", "stop", &id], 0);
    });
    assert_eq!(
        calls,
        [
            (
                "POST /v1/monitors".into(),
                json!({"url":url,"interval_seconds":300,"max_pages":25,"alerts":{"email":"user@example.org"}})
            ),
            ("GET /v1/monitors".into(), Value::Null),
            (format!("GET /v1/monitors/{id}"), Value::Null),
            (
                format!("GET /v1/monitors/{id}/history?before=91"),
                Value::Null
            ),
            (format!("DELETE /v1/monitors/{id}"), Value::Null),
        ]
    );
}

#[test]
fn batch_wait_preserves_partial_failures() {
    check_batch(Path::new(CLI));
}

fn check_batch(binary: &Path) {
    let urls = ["https://example.org/", "https://example.com/"];
    let replies = [
        json!({"job":{"id":"abc","status":"pending"}}),
        json!({"job":{"status":"succeeded","result":{"pages":[],"errors":[{"url":urls[0]}]}}}),
    ];
    let calls = api(binary, &replies, |cli| {
        let output = cli.run(&["batch-extract", urls[0], urls[1], "--wait"], 0);
        assert!(String::from_utf8_lossy(&output.stderr).contains("abc"));
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["job"]["result"]["errors"][0]["url"], urls[0]);
    });
    assert_eq!(
        calls,
        [
            ("POST /v1/batch-extract".into(), json!({"urls":urls})),
            ("GET /v1/jobs/abc".into(), Value::Null),
        ]
    );
}

#[test]
fn archive_commands_preserve_cutoffs_and_never_fall_back_to_live() {
    let u = "https://www.php.net/";
    let d = "2026-12-01";
    let end = "2026-12-24";
    let calls = api(
        Path::new(CLI),
        &[json!({}), json!({}), json!({}), json!({}), json!({})],
        |c| {
            c.run(&["rewind", u, "--timeline"], 0);
            c.run(&["rewind", u, "--as-of", d, "--compare-as-of", end], 0);
            c.run(&["rewind", u, "--snapshot-as-of", d, "--html"], 0);
            c.run(
                &[
                    "contents",
                    u,
                    "https://example.org/",
                    "--as-of",
                    d,
                    "--semantic",
                    "--query",
                    "PHP",
                    "--no-text",
                ],
                0,
            );
            c.run(&["extract", u, "--snapshot-as-of", d, "--summary"], 0);
            c.run(&["rewind", u], 1);
            c.run(&["rewind", u, "--timeline", "--summary"], 1);
            c.run(&["contents", u], 1);
            c.run(&["extract", u, "--semantic"], 1);
        },
    );
    assert_eq!(
        calls,
        [
            (
                "POST /v1/rewind".into(),
                json!({"url":u,"formats":["timeline"]})
            ),
            (
                "POST /v1/rewind".into(),
                json!({"url":u,"snapshotAsOf":d,"compareAsOf":end,"formats":["diff"]})
            ),
            (
                "POST /v1/rewind".into(),
                json!({"url":u,"snapshotAsOf":d,"formats":["html"]})
            ),
            (
                "POST /v1/contents".into(),
                json!({"ids":[u,"https://example.org/"],"snapshotAsOf":d,"text":false,"highlights":{"semantic":true,"query":"PHP"}})
            ),
            (
                "POST /v1/extract".into(),
                json!({"url":u,"snapshotAsOf":d,"summary":{"query":""}})
            ),
        ]
    );
}

#[test]
fn invalid_schema_never_sends_a_paid_request() {
    check_schema(Path::new(CLI));
}

fn check_schema(binary: &Path) {
    let schema = json!({"type":"object","properties":{"name":{"type":"string"}}});
    let calls = api(binary, &[json!({"schema":schema})], |cli| {
        let path = cli.dir.join("schema.json");
        let args = ["extract", "https://example.org/", "--schema", "schema.json"];
        fs::write(&path, schema.to_string()).unwrap();
        let output = cli.run(&args, 0);
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["schema"], schema);
        fs::write(path, "null").unwrap();
        cli.run(&args, 1);
    });
    assert_eq!(calls[0].0, "POST /v1/extract");
    assert_eq!(calls[0].1["schema"], schema);
}

#[test]
#[ignore = "requires the release artifacts in public/cli"]
fn install_twice_and_use_installed_binary() {
    if cfg!(windows) {
        assert_eq!(
            std::env::var("GITHUB_ACTIONS").as_deref(),
            Ok("true"),
            "Windows installer updates the user PATH; use a disposable CI runner"
        );
    }
    let home = tempfile::Builder::new()
        .prefix("Farlook test ")
        .tempdir()
        .unwrap();
    let dir = home.path();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../public/cli");
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    };
    // Windows ARM runners can use an emulated x64 Rust toolchain.
    let arch = match std::env::var("RUNNER_ARCH").as_deref() {
        Ok("ARM64") => "arm64",
        Ok("X64") => "amd64",
        _ if cfg!(target_arch = "aarch64") => "arm64",
        _ => "amd64",
    };
    let asset = format!("farlook-{os}-{arch}{}", std::env::consts::EXE_SUFFIX);
    let mut downloads = Vec::new();
    serve(
        |req| {
            let path = req.url();
            let file = if path == "/install" {
                "install.tar"
            } else {
                assert_eq!(path, format!("/{asset}"));
                &asset
            };
            downloads.push(file.to_owned());
            req.respond(Response::from_file(
                fs::File::open(assets.join(file)).unwrap(),
            ))
            .unwrap();
        },
        |origin| {
            let script = format!(
                r#"mkdir fl-setup && curl -fsSL {origin}/install | tar -xf - && "./fl-setup/run.cmd""#
            );
            for _ in 0..2 {
                #[cfg(windows)]
                let mut cmd = {
                    use std::os::windows::process::CommandExt;
                    let mut cmd = Command::new("cmd.exe");
                    cmd.args(["/d", "/s", "/c"])
                        .raw_arg(format!("\"{script}\""));
                    cmd
                };
                #[cfg(not(windows))]
                let mut cmd = {
                    let mut cmd = Command::new("bash");
                    cmd.args(["-c", &script]);
                    cmd
                };
                execute(
                    cmd.current_dir(dir)
                        .env("HOME", dir)
                        .env("USERPROFILE", dir)
                        .env("SHELL", "/bin/bash")
                        .env("FARLOOK_DOWNLOAD_URL", origin)
                        .env("NO_PROXY", "127.0.0.1"),
                    0,
                );
                assert!(!dir.join("fl-setup").exists());
            }
        },
    );
    assert_eq!(downloads, ["install.tar", &asset, "install.tar", &asset]);
    let (binary, help) = if cfg!(windows) {
        let help = execute(
            Command::new("powershell.exe").current_dir(dir).args([
                "-NoProfile",
                "-Command",
                "$env:Path=[Environment]::GetEnvironmentVariable('Path','User'); farlook --help",
            ]),
            0,
        );
        (dir.join(".farlook/bin/farlook.exe"), help)
    } else {
        let help = execute(
            Command::new("bash")
                .current_dir(dir)
                .env("HOME", dir)
                .args(["-c", "source ~/.bashrc && farlook --help"]),
            0,
        );
        (dir.join(".local/bin/farlook"), help)
    };
    assert!(help.stdout.starts_with(b"Usage: farlook"));
    assert_eq!(
        fs::read(&binary).unwrap(),
        fs::read(assets.join(asset)).unwrap()
    );
    check_monitor(&binary);
    check_batch(&binary);
    check_schema(&binary);
}
