//! `proseguard update`: replace this program with the newest release.
//!
//! The installer of that release downloads the program into a temporary
//! directory and checks it, and then the new file replaces the running one.
//! This is the only command that uses the network.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result, bail};
use semver::Version;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const CURRENT: &str = env!("CARGO_PKG_VERSION");

pub fn run(only_check: bool, out: &mut impl Write) -> Result<()> {
    if cfg!(debug_assertions) && !only_check {
        bail!(
            "`proseguard update` cannot replace a development build. Build the new version from source, or install a release from {REPOSITORY}/releases."
        );
    }
    let current = Version::parse(CURRENT)?;
    let latest = latest_release()?;
    if latest <= current {
        writeln!(out, "proseguard {current} is the newest release.")?;
        return Ok(());
    }
    let program = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .context("Cannot find the path of this program")?;
    let command = if installed_by_homebrew(&program) {
        "brew upgrade racetozero/tap/proseguard"
    } else {
        "proseguard update"
    };
    if only_check {
        writeln!(
            out,
            "proseguard {latest} is available. This is {current}. Run `{command}`."
        )?;
        return Ok(());
    }
    if installed_by_homebrew(&program) {
        bail!("Homebrew installed this proseguard, so Homebrew must update it. Run `{command}`.");
    }

    let directory = tempfile::tempdir().context(
        "Cannot make a temporary directory. Set TMPDIR to a directory that you can write to",
    )?;
    install(&latest, directory.path())?;
    let name = format!("proseguard{}", std::env::consts::EXE_SUFFIX);
    self_replace::self_replace(directory.path().join(name)).with_context(|| {
        format!(
            "Cannot replace {}. Check that you can write to its directory, or run the installer from {REPOSITORY}/releases",
            program.display()
        )
    })?;
    writeln!(out, "Updated proseguard from {current} to {latest}.")?;
    Ok(())
}

fn latest_release() -> Result<Version> {
    let url = REPOSITORY.replace("https://github.com/", "https://api.github.com/repos/")
        + "/releases/latest";
    let answer: serde_json::Value = serde_json::from_slice(&download(&url)?)
        .with_context(|| format!("{url} did not return JSON. Try again later"))?;
    let tag = answer["tag_name"].as_str().unwrap_or_default();
    tag.trim_start_matches('v')
        .parse()
        .with_context(|| format!("The newest release has the tag {tag:?}, which is not a version"))
}

fn download(url: &str) -> Result<Vec<u8>> {
    let mut curl = Command::new("curl");
    curl.args(["-fsSL", "--proto", "=https", "--max-time", "60", url]);
    let output = finish(curl).with_context(|| {
        format!("Cannot download {url}. Check that curl is installed and that you can reach GitHub")
    })?;
    Ok(output.stdout)
}

/// Run the installer of a release. The unmanaged mode puts the program in one
/// directory and changes nothing else.
fn install(version: &Version, directory: &Path) -> Result<()> {
    let (name, mut installer) = if cfg!(windows) {
        let mut powershell = Command::new("powershell.exe");
        powershell.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
        ("proseguard-installer.ps1", powershell)
    } else {
        ("proseguard-installer.sh", Command::new("/bin/sh"))
    };
    let script = directory.join(name);
    let url = format!("{REPOSITORY}/releases/download/v{version}/{name}");
    std::fs::write(&script, download(&url)?)
        .with_context(|| format!("Cannot write {}", script.display()))?;
    installer
        .arg(&script)
        .env("PROSEGUARD_UNMANAGED_INSTALL", directory);
    finish(installer).with_context(|| {
        format!(
            "The installer of {version} failed. Try again, or install it from {REPOSITORY}/releases"
        )
    })?;
    Ok(())
}

/// Run a command without input. Its error output becomes the error.
fn finish(mut command: Command) -> Result<Output> {
    let output = command.stdin(Stdio::null()).output()?;
    if !output.status.success() {
        bail!(
            "{}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output)
}

/// Homebrew keeps programs in `Cellar/proseguard/VERSION/bin`.
fn installed_by_homebrew(program: &Path) -> bool {
    program
        .ancestors()
        .nth(3)
        .is_some_and(|directory| directory.ends_with("Cellar/proseguard"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homebrew_programs_are_known_by_their_path() {
        for (path, expected) in [
            ("/opt/homebrew/Cellar/proseguard/0.0.1/bin/proseguard", true),
            (
                "/home/linuxbrew/.linuxbrew/Cellar/proseguard/1.2.3/bin/proseguard",
                true,
            ),
            ("/opt/homebrew/bin/proseguard", false),
            ("/Users/me/.cargo/bin/proseguard", false),
            ("proseguard", false),
        ] {
            assert_eq!(installed_by_homebrew(Path::new(path)), expected, "{path}");
        }
    }

    #[test]
    fn a_failed_command_reports_its_error_output() {
        let mut cargo = Command::new(env!("CARGO"));
        cargo.arg("--no-such-option");
        let error = finish(cargo).unwrap_err().to_string();
        assert!(error.contains("--no-such-option"), "{error}");
    }
}
