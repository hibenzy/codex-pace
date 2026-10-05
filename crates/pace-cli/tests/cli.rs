use std::process::Command;

#[test]
fn invalid_invocation_reports_usage_only_on_stderr() {
    let output = Command::new(env!("CARGO_BIN_EXE_codex-pace"))
        .arg("unknown-command")
        .output()
        .expect("CLI starts");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage: codex-pace"));
}

#[test]
fn missing_executable_does_not_pollute_json_stdout() {
    let output = Command::new(env!("CARGO_BIN_EXE_codex-pace"))
        .args(["status", "--json"])
        .env("CODEX_PACE_CODEX", "Z:\\missing\\codex.exe")
        .output()
        .expect("CLI starts");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Codex executable was not found"));
}
