//! Development-only runner. The application never links this package.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode, ExitStatus},
    time::{Duration, Instant},
};

fn bounded(cmd: &mut Command, seconds: u64) -> Result<ExitStatus> {
    let mut child = cmd.spawn().with_context(|| format!("starting {cmd:?}"))?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() >= Duration::from_secs(seconds) {
            let _ = child.kill();
            child.wait()?;
            bail!("{cmd:?} exceeded {seconds}s");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn ui(run: &Path, profile: &str) -> Result<()> {
    let build = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--features",
            "verify-ui",
            "--profile",
            profile,
            "--message-format=json-render-diagnostics",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    ensure!(build.status.success(), "UI build failed");
    let mut binary = None;
    for line in std::str::from_utf8(&build.stdout)?.lines() {
        let event: Value = serde_json::from_str(line)?;
        if event["target"]["name"] == "bettererdisplay"
            && let Some(path) = event["executable"].as_str()
        {
            binary = Some(path.to_owned());
        }
    }
    let binary = binary.context("Cargo did not emit the app executable")?;
    fs::write(run.join("binary.txt"), &binary)?;
    let home = tempfile::tempdir()?;
    let frames = run.join("frames");
    fs::create_dir(&frames)?;
    let status = bounded(Command::new(binary).arg("--verify-ui").arg(frames).env("HOME", home.path()), 30)?;
    ensure!(status.success(), "GPUI journey failed with {status}");
    Ok(())
}

fn read_trust(report: &Value) -> Result<bool> {
    let trusted = report["local_trust"].as_bool().context("missing local trust")?;
    ensure!(report["fresh_trust"] == trusted, "inconsistent macOS trust readings");
    ensure!(report["enabled"].is_boolean(), "missing media key setting");
    Ok(trusted)
}

fn validate(report: &Value, trusted: bool, expected: Option<&str>) -> Result<&'static str> {
    ensure!(report["allow"].is_null(), "unexpected permission banner in the panel");
    let state = if trusted { "granted" } else { "denied" };
    let (listener, button) = match (report["enabled"] == true, trusted) {
        (false, _) => ("Disabled", Value::Null),
        (true, true) => ("Active", Value::Null),
        (true, false) => ("NeedsAccess", Value::Bool(true)),
    };
    ensure!(report.get("grant_access") == Some(&button), "unexpected Settings permission control");
    ensure!(report["listener"] == listener, "expected {listener} listener");
    if let Some(want) = expected {
        ensure!(want == state, "expected {want}, macOS reported {state}");
    }
    Ok(state)
}

fn live(folder: &Path, mut expected: Option<&str>) -> Result<ExitCode> {
    let app = Path::new("build/BettererDisplay.app").canonicalize()?;
    let exe = app.join("Contents/MacOS/BettererDisplay");
    let mut previous = None;
    for n in 1..=2 {
        let output = folder.join(format!("{n}.json"));
        let errors = folder.join(format!("{n}.stderr"));
        fs::File::create(&output)?;
        fs::File::create(&errors)?;
        let status = bounded(
            Command::new("/usr/bin/open")
                .args(["-n", "-g", "-W", "--stdout"])
                .arg(&output)
                .arg("--stderr")
                .arg(errors)
                .arg(&app)
                .args(["--args", "--verify-live"]),
            22,
        )?;
        ensure!(status.success(), "launch failed with {status}");
        let report: Value = serde_json::from_slice(&fs::read(output)?)?;
        println!("{report}");
        ensure!(report["executable"].as_str() == exe.to_str(), "unexpected executable");
        let pid = report["pid"].as_u64().context("missing PID")?;
        ensure!(previous != Some(pid), "missing independent relaunch");
        previous = Some(pid);
        match validate(&report, read_trust(&report)?, expected) {
            Ok(state) => expected = Some(state),
            Err(error) => {
                eprintln!("FAIL: {error}");
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    println!("PASS: consistent trust and controls on both launches. Opposite state and upgrade retention unverified.");
    Ok(ExitCode::SUCCESS)
}

fn run() -> Result<ExitCode> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.split_first() {
        Some((mode, args)) if mode == "live" => {
            return live(Path::new(args.first().context("missing evidence path")?), args.get(1).map(String::as_str));
        }
        Some((mode, [run, profile])) if mode == "ui" => ui(Path::new(run), profile)?,
        Some((mode, [exe])) if mode == "probe" => {
            let status = bounded(Command::new(exe).arg("--check-accessibility"), 10)?;
            ensure!(matches!(status.code(), Some(20 | 21)), "unexpected Accessibility probe status {status}");
        }
        _ => bail!("expected live DIR [granted|denied], ui DIR PROFILE or probe EXE"),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("UNVERIFIED: {error:#}");
        ExitCode::from(2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn granted_requires_settings_button_to_be_absent_and_reported() {
        let mut report = json!({"enabled":true,"local_trust":true,"fresh_trust":true,
            "allow":null,"grant_access":null,"listener":"Active"});
        assert!(validate(&report, read_trust(&report).unwrap(), Some("granted")).is_ok());
        report["allow"] = json!(true);
        assert!(validate(&report, read_trust(&report).unwrap(), None).is_err());
        report["allow"] = Value::Null;
        report.as_object_mut().unwrap().remove("grant_access");
        assert!(validate(&report, read_trust(&report).unwrap(), None).is_err());
    }

    #[test]
    fn disabled_keys_need_no_listener_or_permission_button() {
        let mut report = json!({"enabled":false, "local_trust":false, "fresh_trust":false,
            "grant_access":null,"listener":"Disabled"});
        assert!(validate(&report, read_trust(&report).unwrap(), None).is_ok());
        report["grant_access"] = json!(true);
        assert!(validate(&report, false, None).is_err());
    }

    #[test]
    fn denied_requires_visible_settings_button_and_consistent_trust() {
        let mut report = json!({"enabled":true,"local_trust":false,"fresh_trust":false,
            "grant_access":true,"listener":"NeedsAccess"});
        assert!(validate(&report, read_trust(&report).unwrap(), Some("denied")).is_ok());
        assert!(validate(&report, read_trust(&report).unwrap(), Some("granted")).is_err());
        report["allow"] = json!(true);
        assert!(validate(&report, false, None).is_err());
        report["allow"] = Value::Null;
        report["grant_access"] = json!(false);
        assert!(validate(&report, read_trust(&report).unwrap(), None).is_err());
        report["fresh_trust"] = json!(true);
        assert!(read_trust(&report).is_err());
    }
}
