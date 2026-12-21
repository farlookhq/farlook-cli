use super::{Client, Command};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

const SITE: &str = "https://farlook.dev";
const HINT: &str = "Run farlook login or set FARLOOK_API_KEY (https://farlook.dev/dashboard/keys).";

fn file() -> Result<PathBuf> {
    let home = env::home_dir()
        .filter(|p| p.is_absolute())
        .context("Missing home directory. Set FARLOOK_API_KEY.")?;
    Ok(home.join(".farlook").join("api-key"))
}

fn save(path: &Path, key: &str) -> Result<()> {
    let dir = path.parent().context("Invalid credential path")?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(e) = builder.create(dir)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    let meta = dir.symlink_metadata()?;
    ensure!(meta.is_dir(), "Expected a private .farlook directory");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            meta.permissions().mode() & 0o022 == 0,
            "Remove group and public write access to ~/.farlook"
        );
    }
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(key.as_bytes())?;
    temp.persist(path)?;
    Ok(())
}

pub fn verify(api: &Client) -> Result<Value> {
    let status = api
        .call("auth/status", None)
        .context("Could not verify API key. Check the key and connection.")?;
    ensure!(
        status["authenticated"] == true && status["scopes"].is_array(),
        "Unexpected authentication response"
    );
    Ok(status)
}

pub fn display(status: &Value, source: &str) {
    eprintln!("Connected to Farlook ({source})");
    eprintln!("Scopes: {}", status["scopes"]);
    if let Some(balance) = status["credits"].as_i64() {
        eprintln!("Balance: {balance} credits");
    }
}

pub fn connect(command: &Command) -> Result<(Client, &'static str)> {
    let base = env::var("FARLOOK_BASE_URL").unwrap_or_else(|_| SITE.into());
    let login = matches!(command, Command::Login);
    if let Ok(key) = env::var("FARLOOK_API_KEY")
        && !key.trim().is_empty()
    {
        ensure!(
            !login,
            "Unset FARLOOK_API_KEY before login. Run farlook status to check the environment key."
        );
        return Ok((Client::new(&base, &key)?, "FARLOOK_API_KEY"));
    }
    ensure!(
        base == SITE || base == format!("{SITE}/"),
        "Set FARLOOK_API_KEY for custom API origins."
    );
    let path = file()?;
    if !login {
        match fs::read_to_string(&path) {
            Ok(key) if !key.trim().is_empty() => {
                return Ok((Client::new(SITE, &key)?, "saved key"));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => (),
        }
    }
    ensure!(
        !matches!(command, Command::Status { .. })
            && io::stdin().is_terminal()
            && io::stderr().is_terminal()
            && env::var_os("CI").is_none(),
        HINT
    );
    eprintln!("Create an API key at {SITE}/dashboard/keys");
    eprintln!("After verification the key will be saved in ~/.farlook/api-key.");
    let input = rpassword::prompt_password("Enter API key (hidden): ")?;
    let key = input.trim();
    ensure!(!key.is_empty(), "No key entered.");
    let api = Client::new(SITE, key)?;
    let status = verify_and_save(&api, &path, key)?;
    display(&status, "saved key");
    Ok((api, "saved key"))
}

fn verify_and_save(api: &Client, path: &Path, key: &str) -> Result<Value> {
    let status = verify(api)?;
    save(path, key)?;
    Ok(status)
}

#[test]
fn failed_verification_preserves_private_key() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join(".farlook/api-key");
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr());
    let mut api = Client::new(&base, "first").unwrap();
    let worker = std::thread::spawn(move || {
        for code in [200, 401] {
            let req = server
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(req.url(), "/v1/auth/status");
            req.respond(
                tiny_http::Response::from_string(
                    r#"{"authenticated":true,"scopes":["search"],"credits":null}"#,
                )
                .with_status_code(code),
            )
            .unwrap();
        }
    });
    verify_and_save(&api, &path, "first").unwrap();
    api.auth = "Bearer second".into();
    assert!(verify_and_save(&api, &path, "second").is_err());
    worker.join().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "first");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}

pub fn logout() -> Result<()> {
    match fs::remove_file(file()?) {
        Ok(()) => eprintln!("Saved key removed."),
        Err(e) if e.kind() == io::ErrorKind::NotFound => eprintln!("No saved key."),
        Err(e) => return Err(e.into()),
    }
    if env::var_os("FARLOOK_API_KEY").is_some() {
        eprintln!("FARLOOK_API_KEY is still set.");
    }
    Ok(())
}
