use std::path::PathBuf;

pub(super) fn find_repo_root() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors() {
            if dir.join("backend").join("Cargo.toml").is_file()
                && dir.join("native-gui").join("Cargo.toml").is_file()
            {
                return Some(dir.to_path_buf());
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for dir in cwd.ancestors() {
            if dir.join("backend").join("Cargo.toml").is_file()
                && dir.join("native-gui").join("Cargo.toml").is_file()
            {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

/// `untamo --test-session`: delegate to the repository-root `untamo` launcher,
/// which starts the isolated backend, prints server/user/password/device/alarm
/// information, and opens this egui app already logged in for that session.
pub fn launch_test_session() -> Result<(), String> {
    let Some(root) = find_repo_root() else {
        return Err(
            "cannot locate repository root; run `cargo demo --test-session` from the repo root"
                .to_owned(),
        );
    };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = std::process::Command::new(cargo);
    command.current_dir(&root).arg("run").arg("--quiet");
    if !cfg!(debug_assertions) {
        command.arg("--release");
    }
    command.args(["--bin", "untamo", "--", "--test-session"]);
    let status = command
        .status()
        .map_err(|error| format!("failed to launch test session: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("test session exited with {status}"))
    }
}

pub(crate) fn parse_ring_alarm<I: IntoIterator<Item = String>>(args: I) -> Option<String> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--ring" {
            return args.next().filter(|value| !value.is_empty());
        }
        if let Some(value) = arg.strip_prefix("--ring=") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

pub(super) fn ring_alarm_from_args() -> Option<String> {
    parse_ring_alarm(std::env::args().skip(1))
}
