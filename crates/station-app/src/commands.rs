use crate::cli::{Cli, Command};
use anyhow::Result;
use station_core::config::resolve_data_dir_writable;
use station_core::hook_client::{HookArgs, run_hook_client, run_status_line};
use station_core::hooks_cli::{
    install_agent_hooks_with_data_dir, install_windows_service, is_agent_hooked,
    uninstall_agent_hooks_with_data_dir, uninstall_windows_service_in, windows_startup_dir,
};
use station_core::http::{AppState, HarnessApi, start_http_server};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn is_repo_root(dir: &Path) -> bool {
    dir.join("Cargo.toml").is_file() && dir.join("crates").join("station-app").is_dir()
}

fn is_cargo_target_output(dir: &Path) -> bool {
    let name_matches = dir
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| matches!(n.to_ascii_lowercase().as_str(), "debug" | "release" | "deps"));
    if name_matches {
        return true;
    }
    dir.ancestors().any(|a| {
        a.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| matches!(n.to_ascii_lowercase().as_str(), "target" | "cargo-target"))
    })
}

fn resolve_install_root_from(exe_path: Option<&Path>, manifest_dir: Option<&Path>) -> PathBuf {
    let repo_from_manifest = manifest_dir
        .and_then(|m| m.parent())
        .and_then(|p| p.parent())
        .filter(|root| is_repo_root(root))
        .map(Path::to_path_buf);

    if let Some(exe_dir) = exe_path.and_then(Path::parent) {
        for ancestor in exe_dir.ancestors() {
            if is_repo_root(ancestor) {
                return ancestor.to_path_buf();
            }
        }
        if exe_dir.join("assets").join("fonts").is_dir() {
            return exe_dir.to_path_buf();
        }
        if is_cargo_target_output(exe_dir)
            && let Some(repo) = repo_from_manifest
        {
            return repo;
        }
        return exe_dir.to_path_buf();
    }

    repo_from_manifest.unwrap_or_else(|| PathBuf::from("."))
}

/// Anchors default runtime `data/` to the workspace repo root (during dev/cargo runs)
/// or the executable's parent directory (when installed/portable) — never arbitrary CWD.
pub fn resolve_install_root() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let manifest = {
        #[cfg(debug_assertions)]
        {
            Some(Path::new(env!("CARGO_MANIFEST_DIR")))
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    };
    resolve_install_root_from(exe.as_deref(), manifest)
}

pub fn resolve_runtime_data_dir_with(env_dir: Option<&str>, install_root: &Path) -> PathBuf {
    resolve_data_dir_writable(install_root, env_dir)
}

pub fn resolve_runtime_data_dir() -> PathBuf {
    let root = resolve_install_root();
    let env_dir = std::env::var("OFFICE_DATA_DIR").ok();
    resolve_runtime_data_dir_with(env_dir.as_deref(), &root)
}

pub fn run_cli_command(cli: &Cli, harnesses: Option<Arc<dyn HarnessApi>>) -> Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    rt.block_on(run_cli_async(cli, harnesses))
}

async fn run_cli_async(cli: &Cli, harnesses: Option<Arc<dyn HarnessApi>>) -> Result<()> {
    let bin_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agents-station.exe"));
    let data_dir = resolve_runtime_data_dir();

    match &cli.command {
        Some(Command::Serve { lan }) => {
            let bind_lan = *lan || cli.lan;
            let host = if bind_lan { "0.0.0.0" } else { cli.host.as_str() };
            let state = Arc::new(AppState::new(data_dir, harnesses)?);
            let handle = start_http_server(state.clone(), host, cli.port).await?;
            println!("Agents Station server listening on http://{}", handle.addr);
            if cli.tunnel {
                let snap = state.tunnel.start(state.clone()).await;
                if let Some(url) = snap.url {
                    println!("Cloudflare quick tunnel: {url}");
                }
            }

            let _ = tokio::signal::ctrl_c().await;
            let _ = handle.shutdown.send(true);
            state.flush_all()?;
            Ok(())
        }
        Some(Command::Hook(args)) => {
            let mut stdin_bytes = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut stdin_bytes);
            let env: HashMap<String, String> = std::env::vars().collect();
            let out = run_hook_client(
                &HookArgs {
                    url: args.url.clone(),
                    r#async: args.r#async,
                    fast: args.fast,
                    wait: args.wait,
                    job: args.job,
                    agent: args.agent.clone(),
                    event: args.event.clone(),
                    response_json: args.response_json,
                },
                &stdin_bytes,
                &env,
            )
            .await;
            if !out.is_empty() {
                print!("{out}");
            }
            Ok(())
        }
        Some(Command::StatusLine) => {
            let mut stdin_bytes = Vec::new();
            let _ = std::io::stdin()
                .take(1024 * 1024)
                .read_to_end(&mut stdin_bytes);
            let out = run_status_line(cli.port, &data_dir, &stdin_bytes).await;
            if !out.is_empty() {
                print!("{out}");
            }
            Ok(())
        }
        Some(Command::Install {
            agent,
            settings,
            service,
            lan,
            no_hooks,
            no_vsix,
            no_service,
        }) => {
            if !*no_hooks {
                let rep = install_agent_hooks_with_data_dir(
                    agent,
                    settings.as_deref(),
                    Some(&data_dir),
                    &bin_path,
                    cli.port,
                )?;
                println!(
                    "{}: installed {} hook(s) in {}",
                    rep.agent,
                    rep.added,
                    rep.settings_path.display()
                );
            }
            if !*no_vsix {
                let home = station_core::config::home_dir();
                let ide_targets = [
                    (".vscode", Some("code")),
                    (".cursor", Some("cursor")),
                    (".windsurf", Some("windsurf")),
                    (".antigravity", None),
                    (".antigravity-ide", None),
                ];
                let mut vsix_installed = 0usize;
                for (dot_dir, cli_bin) in ide_targets {
                    let ide_home = home.join(dot_dir);
                    if ide_home.is_dir()
                        && let Ok(dest) = station_core::store::vsix::install_vsix_via_cli(
                            cli_bin, &ide_home, cli.port,
                        )
                    {
                        println!("VSIX panel installed: {}", dest.display());
                        vsix_installed += 1;
                    }
                }
                if vsix_installed == 0 {
                    println!("VSIX: no local IDE extension directory detected");
                }
            }
            if *service && !*no_service {
                let host = if *lan || cli.lan {
                    "0.0.0.0"
                } else {
                    cli.host.as_str()
                };
                let log_path = data_dir.join("server.log");
                let file = install_windows_service(&bin_path, host, cli.port, &log_path)?;
                println!("Service installed: {}", file.display());
            }
            Ok(())
        }
        Some(Command::Uninstall { agent, settings }) => {
            let removed = uninstall_agent_hooks_with_data_dir(
                agent,
                settings.as_deref(),
                Some(&data_dir),
                cli.port,
            )?;
            println!(
                "{}: {}",
                agent,
                if removed {
                    "hooks removed"
                } else {
                    "no Agents Station hooks found"
                }
            );
            Ok(())
        }
        Some(Command::Service { action, lan }) => {
            let host = if *lan || cli.lan {
                "0.0.0.0"
            } else {
                cli.host.as_str()
            };
            let log_path = data_dir.join("server.log");
            match action.as_str() {
                "install" => {
                    let file = install_windows_service(&bin_path, host, cli.port, &log_path)?;
                    println!("Service installed: {}", file.display());
                }
                "uninstall" => {
                    let ok = uninstall_windows_service_in(&windows_startup_dir())?;
                    println!(
                        "Service {}",
                        if ok { "removed" } else { "not installed" }
                    );
                }
                _ => {
                    let exists = windows_startup_dir().join("Agents Station.vbs").exists();
                    println!("Service: {}", if exists { "installed" } else { "missing" });
                }
            }
            Ok(())
        }
        Some(Command::Doctor) => {
            println!("Agents Station Doctor (port {})", cli.port);
            let url = format!("http://127.0.0.1:{}/api/doctor", cli.port);
            let live_doc = reqwest::Client::builder()
                .no_proxy()
                .timeout(std::time::Duration::from_secs(2))
                .build()
                .ok()
                .map(|c| c.get(&url).send());
            let mut printed_live = false;
            if let Some(fut) = live_doc
                && let Ok(resp) = fut.await
                && resp.status().is_success()
                && let Ok(v) = resp.json::<serde_json::Value>().await
            {
                printed_live = true;
                println!("  server:      online ({})", v["platform"].as_str().unwrap_or("unknown"));
                println!("  sessions:    {}", v["sessions"].as_u64().unwrap_or(0));
                println!("  vsix:        {}", v["vsix"].as_u64().unwrap_or(0));
                println!("  antigravity: {} recent run(s)", v["antigravityRuns"].as_u64().unwrap_or(0));
                if let Some(hooks) = v.get("hooks").and_then(|h| h.as_object()) {
                    for (k, ok) in hooks {
                        println!(
                            "  {k:<12} hooks: {}",
                            if ok.as_bool().unwrap_or(false) { "ok" } else { "missing" }
                        );
                    }
                }
            }
            if !printed_live {
                println!("  server:      offline");
                for agent in ["claude", "codex", "antigravity", "opencode"] {
                    let hooked = is_agent_hooked(agent, None, cli.port);
                    println!("  {agent:<12} hooks: {}", if hooked { "ok" } else { "missing" });
                }
            }
            Ok(())
        }
        Some(Command::Hooks { action, agent, settings }) => {
            match action.as_str() {
                "install" => {
                    let rep = install_agent_hooks_with_data_dir(
                        agent,
                        settings.as_deref(),
                        Some(&data_dir),
                        &bin_path,
                        cli.port,
                    )?;
                    println!(
                        "{}: installed {} hook(s) in {}",
                        rep.agent,
                        rep.added,
                        rep.settings_path.display()
                    );
                }
                "uninstall" | "remove" => {
                    let removed = uninstall_agent_hooks_with_data_dir(
                        agent,
                        settings.as_deref(),
                        Some(&data_dir),
                        cli.port,
                    )?;
                    println!(
                        "{}: {}",
                        agent,
                        if removed {
                            "hooks removed"
                        } else {
                            "no Agents Station hooks found"
                        }
                    );
                }
                _ => {
                    for a in ["claude", "codex", "antigravity", "opencode"] {
                        let hooked = is_agent_hooked(a, None, cli.port);
                        println!("  {a:<12} {}", if hooked { "installed" } else { "missing" });
                    }
                }
            }
            Ok(())
        }
        Some(Command::Pin) => {
            let auth = station_core::auth::AuthStore::load_or_init(&data_dir)?;
            println!("Current pairing PIN: {}", auth.current_pin());
            Ok(())
        }
        Some(Command::ResetPin) => {
            let auth = station_core::auth::AuthStore::load_or_init(&data_dir)?;
            let pin = auth.regenerate_pin()?;
            println!("New pairing PIN: {pin}");
            Ok(())
        }
        None | Some(Command::Gui) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use std::sync::Mutex;

    static ENV_CWD_TEST_LOCK: Mutex<()> = Mutex::new(());

    struct RestoreCwd(PathBuf);
    impl Drop for RestoreCwd {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
        }
    }

    fn run_cli_test_child() -> bool {
        let Ok(raw) = std::env::var("STATION_TEST_CLI_ARGS") else {
            return false;
        };
        let args: Vec<String> = serde_json::from_str(&raw).unwrap();
        run_cli_command(&Cli::parse_from(args), None).unwrap();
        true
    }

    fn cli_test_child_command(test: &str, args: &[&str], dir: &Path) -> std::process::Command {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", test, "--nocapture"])
            .env(
                "STATION_TEST_CLI_ARGS",
                serde_json::to_string(args).unwrap(),
            )
            .env("OFFICE_DATA_DIR", dir.join("data"))
            .env("APPDATA", dir);
        command
    }

    #[test]
    fn service_install_honors_global_and_subcommand_lan_flags() {
        if run_cli_test_child() {
            return;
        }
        for (global_lan, service_lan) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let tmp = tempfile::tempdir().unwrap();
            let mut args = vec!["agents-station", "--host", "localhost"];
            if global_lan {
                args.push("--lan");
            }
            args.extend(["service", "install"]);
            if service_lan {
                args.push("--lan");
            }
            let output = cli_test_child_command(
                "commands::tests::service_install_honors_global_and_subcommand_lan_flags",
                &args,
                tmp.path(),
            )
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let script = std::fs::read_to_string(
                tmp.path()
                    .join("Microsoft/Windows/Start Menu/Programs/Startup/Agents Station.vbs"),
            )
            .unwrap();
            let host = if global_lan || service_lan {
                "0.0.0.0"
            } else {
                "localhost"
            };
            assert!(script.contains(&format!("env(\"OFFICE_HOST\") = \"{host}\"")));
        }
    }

    #[test]
    fn doctor_ignores_proxy_for_local_server() {
        use std::io::Write;
        use std::time::{Duration, Instant};

        if run_cli_test_child() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port().to_string();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(2)))
                            .unwrap();
                        let mut request = [0u8; 2048];
                        stream.read(&mut request).unwrap();
                        let body = r#"{"platform":"proxy-free"}"#;
                        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                        return true;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("doctor fixture failed: {error}"),
                }
            }
            false
        });
        let mut command = cli_test_child_command(
            "commands::tests::doctor_ignores_proxy_for_local_server",
            &["agents-station", "--port", &port, "doctor"],
            tmp.path(),
        );
        for name in [
            "HTTP_PROXY",
            "http_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
        ] {
            command.env(name, "http://127.0.0.1:1");
        }
        command.env("NO_PROXY", "").env("no_proxy", "");
        let output = command.output().unwrap();
        let reached_server = server.join().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            reached_server,
            "doctor must connect directly to the local server: {stdout}"
        );
        assert!(stdout.contains("online (proxy-free)"), "{stdout}");
    }

    #[test]
    fn resolve_runtime_data_dir_ignores_unrelated_temp_cwd_when_env_unset() {
        let _serial = ENV_CWD_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let orig = std::env::current_dir().unwrap();
        let _guard = RestoreCwd(orig);
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_current_dir(tmp.path()).unwrap();

        let install_root = resolve_install_root();
        let resolved = resolve_runtime_data_dir_with(None, &install_root);

        assert_ne!(
            resolved,
            tmp.path().join("data"),
            "data_dir must not anchor to arbitrary CWD"
        );
        assert_eq!(resolved, install_root.join("data"));

        let custom = tmp.path().join("override-data");
        assert_eq!(
            resolve_runtime_data_dir_with(custom.to_str(), &install_root),
            custom
        );
    }

    #[test]
    fn resolve_install_root_anchors_installed_exe_to_exe_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let installed_exe = tmp.path().join("agents-station.exe");
        let root = resolve_install_root_from(Some(&installed_exe), None);
        assert_eq!(root, tmp.path());
    }

    #[test]
    fn resolve_runtime_data_dir_falls_back_when_install_root_unwritable() {
        let tmp = tempfile::tempdir().unwrap();
        let blocking_file = tmp.path().join("readonly-root");
        std::fs::write(&blocking_file, b"file").unwrap();
        assert_eq!(
            resolve_runtime_data_dir_with(None, &blocking_file),
            station_core::config::fallback_user_data_dir()
        );
    }
}
