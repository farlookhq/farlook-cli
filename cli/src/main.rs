use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Parser};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::PathBuf,
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};
use ureq::{Agent, http::Uri};
mod auth;

#[derive(Args)]
struct Content {
    #[arg(long, value_parser = ["markdown", "text", "html"])]
    format: Option<String>,
}

#[derive(Args)]
struct Analysis {
    /// Request an AI summary.
    #[arg(long)]
    summary: bool,
    /// Return matching passages.
    #[arg(long)]
    highlights: bool,
    /// Request semantic highlights.
    #[arg(long)]
    semantic: bool,
    /// Focus the summary or highlights on this topic.
    #[arg(long)]
    query: Option<String>,
}

impl Analysis {
    fn apply(self, body: &mut Value, allowed: bool) -> Result<()> {
        ensure!(
            self.query.is_none() || self.summary || self.highlights || self.semantic,
            "--query needs --summary, --highlights or --semantic"
        );
        ensure!(
            allowed || !(self.summary || self.highlights || self.semantic),
            "analysis requires an archived Markdown page"
        );
        if self.summary {
            body["summary"] = json!({"query": self.query.as_deref().unwrap_or_default()});
        }
        if self.highlights || self.semantic {
            body["highlights"] =
                json!({"query": self.query.unwrap_or_default(), "semantic": self.semantic});
        }
        Ok(())
    }
}

#[derive(Parser)]
#[command(
    name = "farlook",
    version,
    after_help = "Run farlook login or set FARLOOK_API_KEY. Custom FARLOOK_BASE_URL requires FARLOOK_API_KEY."
)]
enum Command {
    /// Verify and save your workspace API key.
    Login,
    /// Verify the active key and show permissions and available credits.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Remove the saved key from this computer.
    Logout,
    Search {
        query: String,
        #[arg(long, value_parser=clap::value_parser!(u8).range(1..=10))]
        limit: Option<u8>,
        #[command(flatten)]
        content: Content,
    },
    Extract {
        url: String,
        #[arg(long)]
        schema: Option<PathBuf>,
        /// Read an archived page instead of fetching the live URL.
        #[arg(long, alias = "as-of")]
        snapshot_as_of: Option<String>,
        #[command(flatten)]
        analysis: Analysis,
        #[command(flatten)]
        content: Content,
    },
    /// Read an archived page, list captures or compare two cutoffs.
    Rewind {
        url: String,
        /// UTC day (YYYY-MM-DD) or capture timestamp.
        #[arg(long, alias = "as-of", required_unless_present = "timeline")]
        snapshot_as_of: Option<String>,
        /// Later UTC cutoff for a line diff.
        #[arg(long, conflicts_with_all = ["timeline", "html"])]
        compare_as_of: Option<String>,
        #[arg(long, conflicts_with = "html")]
        timeline: bool,
        /// Request raw archived HTML instead of Markdown.
        #[arg(long)]
        html: bool,
        #[command(flatten)]
        analysis: Analysis,
    },
    /// Read up to ten archived URLs at a common UTC cutoff.
    Contents {
        #[arg(required=true, num_args=1..=10)]
        urls: Vec<String>,
        #[arg(long, alias = "as-of")]
        snapshot_as_of: String,
        #[arg(long)]
        no_text: bool,
        #[command(flatten)]
        analysis: Analysis,
    },
    BatchExtract {
        #[arg(required=true, num_args=1..=20)]
        urls: Vec<String>,
        #[arg(long)]
        wait: bool,
        #[command(flatten)]
        content: Content,
    },
    Map {
        url: String,
        #[arg(long)]
        wait: bool,
        #[command(flatten)]
        content: Content,
    },
    Crawl {
        url: String,
        #[arg(long, value_parser=clap::value_parser!(u8).range(1..=20))]
        limit: Option<u8>,
        #[arg(long)]
        wait: bool,
        #[command(flatten)]
        content: Content,
    },
    Research {
        query: String,
        #[arg(long,value_parser=["mini","pro"])]
        mode: Option<String>,
        #[arg(long)]
        wait: bool,
        #[command(flatten)]
        content: Content,
    },
    Job {
        id: String,
        #[arg(long)]
        wait: bool,
    },
    Usage,
    /// Manage server-side schedules. Each successful check costs one credit.
    Monitor {
        #[command(subcommand)]
        action: MonitorAction,
    },
}

#[derive(clap::Subcommand)]
enum MonitorAction {
    /// Schedule checks on Farlook until stopped, even after closing the terminal.
    Create {
        url: String,
        #[arg(long,default_value_t=3600,value_parser=clap::value_parser!(u64).range(300..=86400))]
        interval: u64,
        /// Discover and monitor same-origin pages (default 20, max 500).
        #[arg(long)]
        site: bool,
        #[arg(long,requires="site",value_parser=clap::value_parser!(u16).range(2..=500))]
        max_pages: Option<u16>,
        /// Notify a verified workspace member.
        #[arg(long)]
        email: Option<String>,
        /// Use FARLOOK_SLACK_WEBHOOK_URL.
        #[arg(long)]
        slack: bool,
        /// Use FARLOOK_WEBHOOK_URL and FARLOOK_WEBHOOK_SECRET.
        #[arg(long)]
        webhook: bool,
    },
    List,
    Show {
        id: String,
    },
    /// Get up to 50 changes from the past 365 days.
    History {
        id: String,
        #[arg(long,value_parser=clap::value_parser!(i64).range(1..))]
        before: Option<i64>,
    },
    /// Delete the schedule and its saved snapshot.
    Stop {
        id: String,
    },
}

struct Client {
    agent: Agent,
    base: String,
    auth: String,
}

impl Client {
    fn new(base: &str, key: &str) -> Result<Self> {
        let uri: Uri = base.parse().context("invalid FARLOOK_BASE_URL")?;
        let host = uri.host().context("missing API host")?;
        ensure!(
            uri.path() == "/" && uri.query().is_none() && !base.contains(['@', '#']),
            "expected an API origin"
        );
        ensure!(
            uri.scheme_str() == Some("https")
                || (uri.scheme_str() == Some("http")
                    && matches!(host, "127.0.0.1" | "localhost" | "[::1]")),
            "FARLOOK_BASE_URL must be HTTPS or local HTTP"
        );
        rustls::crypto::ring::default_provider()
            .install_default()
            .map_err(|_| anyhow::anyhow!("TLS initialization failed"))?;
        let agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(150)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into();
        Ok(Self {
            agent,
            base: base.trim_end_matches('/').to_owned(),
            auth: format!("Bearer {}", key.trim()),
        })
    }

    fn call(&self, path: &str, body: Option<Value>) -> Result<Value> {
        self.request(path, body, false)
    }

    fn request(&self, path: &str, body: Option<Value>, delete: bool) -> Result<Value> {
        let url = format!("{}/v1/{path}", self.base);
        let mut response = if let Some(body) = body {
            let req = self
                .agent
                .post(&url)
                .header("Authorization", &self.auth)
                .header("Accept", "application/json")
                .header("Idempotency-Key", uuid::Uuid::new_v4().simple().to_string());
            req.send_json(body)?
        } else {
            let req = if delete {
                self.agent.delete(&url)
            } else {
                self.agent.get(&url)
            };
            req.header("Authorization", &self.auth)
                .header("Accept", "application/json")
                .call()?
        };
        let status = response.status();
        if !status.is_success() {
            let error = response
                .body_mut()
                .with_config()
                .limit(8192)
                .read_json::<Value>()
                .unwrap_or_default();
            let message = error["message"]
                .as_str()
                .or_else(|| error["error"].as_str())
                .unwrap_or_default();
            bail!("HTTP {status}: {message}");
        }
        let data: Value = serde_json::from_reader(response.body_mut().as_reader())?;
        ensure!(data.is_object(), "unexpected API response");
        Ok(data)
    }

    fn job(&self, id: &str) -> Result<Value> {
        ensure!(
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "invalid job ID"
        );
        self.call(&format!("jobs/{id}"), None)
    }

    fn wait(&self, mut data: Value) -> Result<Value> {
        let id = data["job"]["id"]
            .as_str()
            .context("missing job ID")?
            .to_owned();
        eprintln!("Job: {id}");
        let deadline = Instant::now() + Duration::from_secs(900);
        let mut delay = 2;
        while matches!(data["job"]["status"].as_str(), Some("pending" | "running")) {
            ensure!(
                Instant::now() < deadline,
                "timeout; resume with farlook job {id} --wait"
            );
            thread::sleep(Duration::from_secs(delay));
            delay = (delay * 2).min(15);
            data = self.job(&id)?;
        }
        if data["job"]["status"] != "succeeded" {
            println!("{data}");
            bail!("job status: {}", data["job"]["status"]);
        }
        Ok(data)
    }

    fn submit(&self, path: &str, mut body: Value, content: Content) -> Result<Value> {
        if let Some(format) = content.format {
            body["formats"] = json!([format]);
        }
        self.call(path, Some(body))
    }
}

fn run(command: Command) -> Result<ExitCode> {
    use Command::*;
    if matches!(command, Logout) {
        auth::logout()?;
        return Ok(ExitCode::SUCCESS);
    }
    let (api, source) = auth::connect(&command)?;
    let (data, wait) = match command {
        Login => return Ok(ExitCode::SUCCESS),
        Logout => unreachable!(),
        Status { json } => {
            let mut status = auth::verify(&api)?;
            status["source"] = json!(source);
            if !json {
                auth::display(&status, source);
                return Ok(ExitCode::SUCCESS);
            }
            (status, false)
        }
        Usage => (api.call("usage", None)?, false),
        Job { id, wait } => (api.job(&id)?, wait),
        Monitor { action } => {
            let data = match &action {
                MonitorAction::Create {
                    url,
                    interval,
                    site,
                    max_pages,
                    email,
                    slack,
                    webhook,
                } => {
                    let mut body = json!({"url":url,"interval_seconds":interval});
                    if *site {
                        body["max_pages"] = json!(max_pages.unwrap_or(20));
                    }
                    if let Some(email) = email {
                        body["alerts"]["email"] = json!(email);
                    }
                    if *slack {
                        body["alerts"]["slack"] = json!(
                            env::var("FARLOOK_SLACK_WEBHOOK_URL")
                                .context("set FARLOOK_SLACK_WEBHOOK_URL")?
                        );
                    }
                    if *webhook {
                        body["alerts"]["webhook"] = json!({
                            "url":env::var("FARLOOK_WEBHOOK_URL").context("set FARLOOK_WEBHOOK_URL")?,
                            "secret":env::var("FARLOOK_WEBHOOK_SECRET").context("set FARLOOK_WEBHOOK_SECRET")?
                        });
                    }
                    api.call("monitors", Some(body))?
                }
                MonitorAction::List => api.call("monitors", None)?,
                MonitorAction::Show { id }
                | MonitorAction::Stop { id }
                | MonitorAction::History { id, .. } => {
                    ensure!(
                        id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()),
                        "invalid monitor ID"
                    );
                    let mut path = format!("monitors/{id}");
                    if let MonitorAction::History { before, .. } = action {
                        path.push_str("/history");
                        if let Some(cursor) = before {
                            path.push_str(&format!("?before={cursor}"));
                        }
                    }
                    api.request(&path, None, matches!(action, MonitorAction::Stop { .. }))?
                }
            };
            (data, false)
        }
        Search {
            query,
            limit,
            content,
        } => {
            let mut body = json!({"query":query});
            if let Some(n) = limit {
                body["max_results"] = json!(n);
            }
            (api.submit("search", body, content)?, false)
        }
        Rewind {
            url,
            snapshot_as_of,
            compare_as_of,
            timeline,
            html,
            analysis,
        } => {
            let mut body = json!({"url":url});
            if let Some(date) = snapshot_as_of {
                body["snapshotAsOf"] = json!(date);
            }
            let format = if let Some(end) = compare_as_of {
                body["compareAsOf"] = json!(end);
                "diff"
            } else if timeline {
                "timeline"
            } else if html {
                "html"
            } else {
                "markdown"
            };
            body["formats"] = json!([format]);
            analysis.apply(&mut body, format == "markdown")?;
            (api.call("rewind", Some(body))?, false)
        }
        Contents {
            urls,
            snapshot_as_of,
            no_text,
            analysis,
        } => {
            let mut body = json!({"ids":urls, "snapshotAsOf":snapshot_as_of, "text":!no_text});
            analysis.apply(&mut body, true)?;
            (api.call("contents", Some(body))?, false)
        }
        Extract {
            url,
            schema,
            snapshot_as_of,
            analysis,
            content,
        } => {
            let mut body = json!({"url":url});
            ensure!(
                !analysis.summary || schema.is_none(),
                "choose --schema or --summary"
            );
            analysis.apply(&mut body, snapshot_as_of.is_some())?;
            if let Some(date) = snapshot_as_of {
                body["snapshotAsOf"] = json!(date);
            }
            if let Some(file) = schema {
                let schema: Value = serde_json::from_slice(&fs::read(file)?)?;
                ensure!(schema["type"] == "object", "expected an object schema");
                body["schema"] = schema;
            }
            (api.submit("extract", body, content)?, false)
        }
        BatchExtract {
            urls,
            wait,
            content,
        } => (
            api.submit("batch-extract", json!({"urls":urls}), content)?,
            wait,
        ),
        Map { url, wait, content } => (api.submit("map", json!({"url":url}), content)?, wait),
        Crawl {
            url,
            limit,
            wait,
            content,
        } => {
            let mut body = json!({"url":url});
            if let Some(n) = limit {
                body["max_pages"] = json!(n);
            }
            (api.submit("crawl", body, content)?, wait)
        }
        Research {
            query,
            mode,
            wait,
            content,
        } => {
            let mut body = json!({"query":query});
            if let Some(mode) = mode {
                body["mode"] = json!(mode);
            }
            (api.submit("research", body, content)?, wait)
        }
    };
    let data = if wait { api.wait(data)? } else { data };
    println!("{data}");
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let command = match Command::try_parse() {
        Ok(cmd) => cmd,
        Err(err) => {
            let _ = err.print();
            return if err.use_stderr() && env::args_os().len() > 1 {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    run(command).unwrap_or_else(|err| {
        eprintln!("{err:#}");
        ExitCode::FAILURE
    })
}
