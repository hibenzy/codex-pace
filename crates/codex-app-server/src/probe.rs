use crate::rate_limits::{parse_rate_limits, ParseError, RateLimitSource, RateLimits};
use serde::Serialize;
use serde_json::{json, Value};
use std::ffi::OsString;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
const RPC_TIMEOUT: Duration = Duration::from_secs(30);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Sanitized result printed by `pace-probe`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub codex_version: String,
    pub app_server_command: Vec<String>,
    pub source: RateLimitSource,
    pub captured_at: i64,
    pub windows: Vec<pace_core::QuotaWindow>,
    pub ordinary_usage_allowed: Option<bool>,
    pub rate_limit_reset_credits: Option<crate::rate_limits::RateLimitResetCreditsSummary>,
}

/// A failure reported without echoing raw App Server output.
#[derive(Debug)]
pub enum ProbeError {
    CodexNotFound,
    CliCommandFailed(&'static str),
    UnsupportedStdio,
    AppServerStartFailed,
    AppServerDidNotStop,
    ProtocolFailure(&'static str),
    RequestTimedOut(&'static str),
    RpcRejected(&'static str),
    NotAuthenticated,
    NoRateLimitWindows,
}

impl std::fmt::Display for ProbeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CodexNotFound => formatter.write_str("Codex executable was not found on PATH"),
            Self::CliCommandFailed(command) => {
                write!(formatter, "Codex {command} command failed")
            }
            Self::UnsupportedStdio => {
                formatter.write_str("installed Codex App Server help does not advertise stdio")
            }
            Self::AppServerStartFailed => formatter.write_str("Codex App Server failed to start"),
            Self::AppServerDidNotStop => {
                formatter.write_str("Codex App Server did not stop after stdin closed")
            }
            Self::ProtocolFailure(step) => write!(formatter, "App Server {step} protocol failed"),
            Self::RequestTimedOut(step) => write!(formatter, "App Server {step} request timed out"),
            Self::RpcRejected(step) => write!(formatter, "App Server rejected {step}"),
            Self::NotAuthenticated => formatter
                .write_str("Codex App Server reports that the session is not authenticated"),
            Self::NoRateLimitWindows => {
                formatter.write_str("rate-limit response contained no valid quota windows")
            }
        }
    }
}

impl std::error::Error for ProbeError {}

/// Discover Codex, inspect its local App Server help, read quota windows, and shut it down.
pub async fn probe() -> Result<ProbeResult, ProbeError> {
    let mut client = CodexAppServerClient::connect(CodexLocator::default()).await?;
    let codex_version = client.version.clone();
    let app_server_command = client.command.clone();
    let rate_limits = client.read_rate_limits().await;
    let shutdown = client.shutdown().await;
    let rate_limits = rate_limits?;
    shutdown?;

    Ok(ProbeResult {
        codex_version,
        app_server_command,
        source: rate_limits.source,
        captured_at: rate_limits.snapshot.captured_at,
        windows: rate_limits.snapshot.windows,
        ordinary_usage_allowed: rate_limits.snapshot.ordinary_usage_allowed,
        rate_limit_reset_credits: rate_limits.rate_limit_reset_credits,
    })
}

#[derive(Clone, Debug, Default)]
pub struct CodexLocator {
    explicit_path: Option<PathBuf>,
}

impl CodexLocator {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            explicit_path: Some(path.into()),
        }
    }
    fn locate(&self) -> Option<CodexCommand> {
        if let Some(path) = self
            .explicit_path
            .clone()
            .or_else(|| std::env::var_os("CODEX_PACE_CODEX").map(PathBuf::from))
        {
            return supported_executable(&path).then_some(CodexCommand { path });
        }
        locate_codex()
    }
}

/// Reusable App Server client. Each command owns one process and shuts it down explicitly.
pub struct CodexAppServerClient {
    codex: CodexCommand,
    pub version: String,
    pub command: Vec<String>,
    arguments: Vec<String>,
    process: Option<AppServerProcess>,
    next_request_id: u64,
}

impl CodexAppServerClient {
    pub async fn connect(locator: CodexLocator) -> Result<Self, ProbeError> {
        let codex = locator.locate().ok_or(ProbeError::CodexNotFound)?;
        let version_output = run_cli(&codex, &["--version"], "--version").await?;
        let version = first_nonempty_line(&version_output)
            .ok_or(ProbeError::CliCommandFailed("--version"))?;
        let help = run_cli(&codex, &["app-server", "--help"], "app-server --help").await?;
        let arguments = stdio_arguments(&help).ok_or(ProbeError::UnsupportedStdio)?;
        let command = std::iter::once("codex".to_owned())
            .chain(arguments.iter().cloned())
            .collect();
        let mut process = AppServerProcess::start(&codex, &arguments)?;
        initialize(&mut process.transport.stdin, &mut process.transport.lines).await?;
        Ok(Self {
            codex,
            version,
            command,
            arguments,
            process: Some(process),
            next_request_id: 2,
        })
    }

    pub async fn read_rate_limits(&mut self) -> Result<RateLimits, ProbeError> {
        let process = self
            .process
            .as_mut()
            .ok_or(ProbeError::AppServerStartFailed)?;
        let id = self.next_request_id;
        self.next_request_id = self
            .next_request_id
            .checked_add(1)
            .ok_or(ProbeError::ProtocolFailure("request id"))?;
        let response = rpc_request(
            &mut process.transport.stdin,
            &mut process.transport.lines,
            id,
            "account/rateLimits/read",
            json!({}),
        )
        .await?;
        parse_rate_limits(&response, now_epoch()).map_err(parse_error)
    }

    pub async fn list_threads(&mut self) -> Result<Vec<CodexThreadSummary>, ProbeError> {
        let process = self
            .process
            .as_mut()
            .ok_or(ProbeError::AppServerStartFailed)?;
        let id = self.next_request_id;
        self.next_request_id = self
            .next_request_id
            .checked_add(1)
            .ok_or(ProbeError::ProtocolFailure("request id"))?;
        let response = rpc_request(
            &mut process.transport.stdin,
            &mut process.transport.lines,
            id,
            "thread/list",
            json!({
                "limit": 100,
                "sortKey": "recency_at",
                "sortDirection": "desc",
                "archived": false
            }),
        )
        .await?;
        parse_thread_summaries(&response)
    }

    pub async fn read_thread(&mut self, thread_id: &str) -> Result<Value, ProbeError> {
        let process = self
            .process
            .as_mut()
            .ok_or(ProbeError::AppServerStartFailed)?;
        let id = self.next_request_id;
        self.next_request_id = self
            .next_request_id
            .checked_add(1)
            .ok_or(ProbeError::ProtocolFailure("request id"))?;
        rpc_request(
            &mut process.transport.stdin,
            &mut process.transport.lines,
            id,
            "thread/read",
            json!({ "threadId": thread_id, "includeTurns": true }),
        )
        .await
    }

    pub async fn shutdown(mut self) -> Result<(), ProbeError> {
        if let Some(process) = self.process.take() {
            process.shutdown().await
        } else {
            Ok(())
        }
    }

    pub fn executable(&self) -> &Path {
        &self.codex.path
    }
    pub fn app_server_arguments(&self) -> &[String] {
        &self.arguments
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexThreadSummary {
    pub id: String,
    pub session_id: Option<String>,
    pub name: Option<String>,
    pub preview: String,
}

fn parse_thread_summaries(response: &Value) -> Result<Vec<CodexThreadSummary>, ProbeError> {
    let data = response
        .get("data")
        .and_then(Value::as_array)
        .ok_or(ProbeError::ProtocolFailure("thread/list"))?;
    Ok(data
        .iter()
        .filter_map(|thread| {
            Some(CodexThreadSummary {
                id: thread.get("id")?.as_str()?.to_owned(),
                session_id: thread
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                name: thread
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                preview: thread
                    .get("preview")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect())
}

pub struct AppServerProcess {
    transport: JsonRpcTransport,
    child: tokio::process::Child,
}

pub struct JsonRpcTransport {
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}

impl AppServerProcess {
    fn start(codex: &CodexCommand, args: &[String]) -> Result<Self, ProbeError> {
        let mut command = codex.command_owned(args);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|_| ProbeError::AppServerStartFailed)?;
        let stdin = child.stdin.take().ok_or(ProbeError::AppServerStartFailed)?;
        let stdout = child
            .stdout
            .take()
            .ok_or(ProbeError::AppServerStartFailed)?;
        if let Some(mut stderr) = child.stderr.take() {
            tokio::spawn(async move {
                let mut sink = tokio::io::sink();
                let _ = tokio::io::copy(&mut stderr, &mut sink).await;
            });
        }
        Ok(Self {
            transport: JsonRpcTransport {
                stdin,
                lines: BufReader::new(stdout).lines(),
            },
            child,
        })
    }

    async fn shutdown(mut self) -> Result<(), ProbeError> {
        drop(self.transport);
        match timeout(SHUTDOWN_TIMEOUT, self.child.wait()).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(_) => Err(ProbeError::AppServerDidNotStop),
            Err(_) => {
                let _ = self.child.kill().await;
                let _ = self.child.wait().await;
                Err(ProbeError::AppServerDidNotStop)
            }
        }
    }
}

async fn run_cli(
    codex: &CodexCommand,
    arguments: &[&str],
    label: &'static str,
) -> Result<String, ProbeError> {
    let mut command = codex.command(arguments);
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = timeout(COMMAND_TIMEOUT, command.output())
        .await
        .map_err(|_| ProbeError::CliCommandFailed(label))?
        .map_err(|_| ProbeError::CliCommandFailed(label))?;
    if !output.status.success() {
        return Err(ProbeError::CliCommandFailed(label));
    }

    let bytes = if output.stdout.is_empty() {
        output.stderr
    } else {
        output.stdout
    };
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn first_nonempty_line(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(120).collect())
}

fn stdio_arguments(help: &str) -> Option<Vec<String>> {
    if help.contains("--stdio") {
        Some(vec!["app-server".to_owned(), "--stdio".to_owned()])
    } else if help.contains("--listen") && help.contains("stdio://") {
        Some(vec![
            "app-server".to_owned(),
            "--listen".to_owned(),
            "stdio://".to_owned(),
        ])
    } else if help.contains("default: stdio://") {
        Some(vec!["app-server".to_owned()])
    } else {
        None
    }
}

async fn initialize(
    stdin: &mut ChildStdin,
    lines: &mut Lines<BufReader<ChildStdout>>,
) -> Result<(), ProbeError> {
    let initialize = json!({
        "clientInfo": {
            "name": "codex-pace-probe",
            "title": "Codex Pace Probe",
            "version": env!("CARGO_PKG_VERSION")
        },
        "capabilities": { "experimentalApi": true }
    });
    rpc_request(stdin, lines, 1, "initialize", initialize).await?;
    send_notification(stdin, "initialized", json!({})).await
}

fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

async fn rpc_request(
    stdin: &mut ChildStdin,
    lines: &mut Lines<BufReader<ChildStdout>>,
    id: u64,
    method: &'static str,
    params: Value,
) -> Result<Value, ProbeError> {
    let request = json!({ "id": id, "method": method, "params": params });
    write_message(stdin, request).await?;

    let response = timeout(RPC_TIMEOUT, async {
        loop {
            let line = lines
                .next_line()
                .await
                .map_err(|_| ProbeError::ProtocolFailure(method))?
                .ok_or(ProbeError::ProtocolFailure(method))?;
            if line.trim().is_empty() {
                continue;
            }

            let message = parse_protocol_line(&line, method)?;
            if matches_rpc_id(&message, id) {
                return Ok(message);
            }
        }
    })
    .await
    .map_err(|_| ProbeError::RequestTimedOut(method))??;

    extract_result(&response, method)
}

fn parse_protocol_line(line: &str, method: &'static str) -> Result<Value, ProbeError> {
    serde_json::from_str(line).map_err(|_| ProbeError::ProtocolFailure(method))
}

fn matches_rpc_id(message: &Value, id: u64) -> bool {
    message.get("id").and_then(Value::as_u64) == Some(id)
}

fn extract_result(response: &Value, method: &'static str) -> Result<Value, ProbeError> {
    if let Some(error) = response.get("error") {
        if method == "account/rateLimits/read" && error_looks_unauthenticated(error) {
            return Err(ProbeError::NotAuthenticated);
        }
        return Err(ProbeError::RpcRejected(method));
    }
    response
        .get("result")
        .cloned()
        .ok_or(ProbeError::ProtocolFailure(method))
}

fn error_looks_unauthenticated(error: &Value) -> bool {
    error
        .get("message")
        .and_then(Value::as_str)
        .is_some_and(|message| {
            let message = message.to_ascii_lowercase();
            message.contains("not authenticated")
                || message.contains("unauthenticated")
                || message.contains("not logged in")
        })
}

async fn send_notification(
    stdin: &mut ChildStdin,
    method: &str,
    params: Value,
) -> Result<(), ProbeError> {
    write_message(stdin, json!({ "method": method, "params": params })).await
}

async fn write_message(stdin: &mut ChildStdin, message: Value) -> Result<(), ProbeError> {
    let mut encoded =
        serde_json::to_vec(&message).map_err(|_| ProbeError::ProtocolFailure("write"))?;
    encoded.push(b'\n');
    stdin
        .write_all(&encoded)
        .await
        .map_err(|_| ProbeError::ProtocolFailure("write"))?;
    stdin
        .flush()
        .await
        .map_err(|_| ProbeError::ProtocolFailure("write"))
}

fn parse_error(_: ParseError) -> ProbeError {
    ProbeError::NoRateLimitWindows
}

#[derive(Debug)]
struct CodexCommand {
    path: PathBuf,
}

impl CodexCommand {
    fn command(&self, arguments: &[&str]) -> Command {
        let owned = arguments
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect::<Vec<_>>();
        self.command_owned(&owned)
    }

    fn command_owned(&self, arguments: &[String]) -> Command {
        #[cfg(windows)]
        if is_windows_script(&self.path) {
            let mut command = Command::new("cmd.exe");
            command.args(["/D", "/S", "/C"]);
            command
                .as_std_mut()
                .raw_arg(windows_script_command(&self.path, arguments));
            command.as_std_mut().creation_flags(CREATE_NO_WINDOW);
            return command;
        }

        let mut command = Command::new(&self.path);
        command.args(
            arguments
                .iter()
                .map(|argument| OsString::from(argument.as_str())),
        );
        #[cfg(windows)]
        command.as_std_mut().creation_flags(CREATE_NO_WINDOW);
        command
    }
}

fn locate_codex() -> Option<CodexCommand> {
    #[cfg(windows)]
    {
        let mut lookup = std::process::Command::new("where.exe");
        lookup.creation_flags(CREATE_NO_WINDOW);
        if let Ok(output) = lookup.arg("codex").output() {
            if output.status.success() {
                for candidate in String::from_utf8_lossy(&output.stdout).lines() {
                    let candidate = PathBuf::from(candidate.trim());
                    if supported_executable(&candidate) {
                        return Some(CodexCommand { path: candidate });
                    }
                }
            }
        }
        locate_codex_from_path()
    }

    #[cfg(not(windows))]
    {
        locate_codex_from_path()
    }
}

fn locate_codex_from_path() -> Option<CodexCommand> {
    let path_environment = std::env::var_os("PATH")?;
    let paths = std::env::split_paths(&path_environment);
    #[cfg(windows)]
    let candidates = ["codex.cmd", "codex.exe", "codex.bat"];
    #[cfg(not(windows))]
    let candidates = ["codex"];

    for directory in paths {
        for name in candidates {
            let path = directory.join(name);
            if path.is_file() {
                return Some(CodexCommand { path });
            }
        }
    }
    None
}

fn supported_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }

    #[cfg(windows)]
    {
        matches!(
            path.extension()
                .and_then(|extension| extension.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("exe" | "cmd" | "bat")
        )
    }

    #[cfg(not(windows))]
    {
        true
    }
}

#[cfg(windows)]
fn is_windows_script(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("cmd" | "bat")
    )
}

#[cfg(windows)]
fn windows_script_command(path: &Path, arguments: &[String]) -> String {
    let mut command = format!("call \"{}\"", path.display());
    for argument in arguments {
        command.push(' ');
        command.push_str(argument);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::{
        extract_result, first_nonempty_line, matches_rpc_id, parse_protocol_line,
        parse_thread_summaries, stdio_arguments, ProbeError,
    };
    use serde_json::json;

    #[test]
    fn thread_summaries_prefer_codex_title_and_keep_default_preview() {
        let threads = parse_thread_summaries(&json!({
            "data": [
                {"id":"thread-a","name":"Codex session title","preview":"First prompt"},
                {"id":"thread-b","name":null,"preview":"Default title from prompt"},
                {"name":"Missing identifier","preview":"Ignored malformed row"}
            ],
            "nextCursor":null
        }))
        .unwrap();
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].id, "thread-a");
        assert_eq!(threads[0].name.as_deref(), Some("Codex session title"));
        assert_eq!(threads[0].preview, "First prompt");
        assert_eq!(threads[1].name, None);
        assert_eq!(threads[1].preview, "Default title from prompt");
        assert!(matches!(
            parse_thread_summaries(&json!({"threads": []})),
            Err(ProbeError::ProtocolFailure("thread/list"))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn reports_current_console_window_for_spawn_test() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetConsoleWindow() -> *mut std::ffi::c_void;
        }

        let handle = unsafe { GetConsoleWindow() } as usize;
        println!("console-window={handle}");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_executable_and_script_children_have_no_console_window() {
        use super::CodexCommand;

        let executable = std::env::current_exe().unwrap();
        let codex = CodexCommand {
            path: executable.clone(),
        };
        let args = [
            "--exact",
            "probe::tests::reports_current_console_window_for_spawn_test",
            "--nocapture",
        ];
        let mut command = codex.command(&args);
        let output = command.output().await.unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("console-window=0"));

        let directory =
            std::env::temp_dir().join(format!("pace-no-console-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let child_executable = directory.join("probe-child.exe");
        let script = directory.join("probe-child.cmd");
        std::fs::copy(executable, &child_executable).unwrap();
        std::fs::write(
            &script,
            "@echo off\r\n\"%~dp0probe-child.exe\" --exact probe::tests::reports_current_console_window_for_spawn_test --nocapture\r\n",
        )
        .unwrap();
        let mut command = CodexCommand {
            path: script.clone(),
        }
        .command(&[]);
        let output = command.output().await.unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("console-window=0"));
        std::fs::remove_file(script).unwrap();
        std::fs::remove_file(child_executable).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_fake_app_server_covers_success_auth_threads_json_and_early_exit() {
        use super::{CodexAppServerClient, CodexLocator, RateLimitSource};

        let directory = std::env::temp_dir().join(format!(
            "pace-fake-app-server-{}-{}",
            std::process::id(),
            super::now_epoch()
        ));
        std::fs::create_dir_all(&directory).unwrap();

        for mode in ["ready", "auth", "malformed", "crash", "crash-after-init"] {
            let command = directory.join(format!("codex-{mode}.cmd"));
            let script = directory.join(format!("codex-{mode}.ps1"));
            let command_body = "@echo off\r\npwsh.exe -NoLogo -NoProfile -NonInteractive -File \"%~dp0codex-MODE.ps1\" %*\r\n"
                .replace("MODE", mode);
            std::fs::write(&command, command_body).unwrap();
            let script_body = r#"
param([Parameter(ValueFromRemainingArguments = $true)][string[]] $CodexArgs)
$mode = 'MODE'
if ($CodexArgs.Count -eq 1 -and $CodexArgs[0] -eq '--version') {
    [Console]::Out.WriteLine('codex-cli 0.0.0-test')
    exit 0
}
if ($CodexArgs.Count -gt 1 -and $CodexArgs[1] -eq '--help') {
    [Console]::Out.WriteLine('Usage: codex app-server [OPTIONS] --stdio')
    exit 0
}
function Send-JsonLine($message) {
    $encoded = $message | ConvertTo-Json -Compress -Depth 12
    [Console]::Out.WriteLine($encoded)
}
while ($null -ne ($line = [Console]::In.ReadLine())) {
    $request = $line | ConvertFrom-Json
    if ($request.method -eq 'initialize') {
        if ($mode -eq 'crash') { exit 0 }
        if ($mode -eq 'malformed') {
            [Console]::Out.WriteLine('{invalid-json')
            exit 0
        }
        Send-JsonLine @{ id = $request.id; result = @{} }
    } elseif ($request.method -eq 'initialized' -and $mode -eq 'crash-after-init') {
        exit 0
    } elseif ($request.method -eq 'account/rateLimits/read') {
        if ($mode -eq 'auth') {
            Send-JsonLine @{ id = $request.id; error = @{ code = -32001; message = 'Not authenticated' } }
        } else {
            $window = @{ usedPercent = 37.0; windowDurationMins = 60; resetsAt = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() + 3600 }
            $result = @{ rateLimitsByLimitId = @{ test = @{ primary = $window } } }
            Send-JsonLine @{ id = $request.id; result = $result }
        }
    } elseif ($request.method -eq 'thread/list') {
        $result = @{ data = @(@{ id = 'thread-a'; sessionId = 'session-a'; name = 'Synthetic Codex title'; preview = 'Synthetic first prompt' }); nextCursor = $null; backwardsCursor = $null }
        Send-JsonLine @{ id = $request.id; result = $result }
    } elseif ($request.method -eq 'thread/read') {
        $result = @{ thread = @{ id = $request.params.threadId; turns = @(@{ items = @(@{ type = 'userMessage'; content = @(@{ type = 'text'; text = 'Synthetic previous question' }) }, @{ type = 'agentMessage'; phase = 'final_answer'; text = 'Synthetic previous answer' }) }) } }
        Send-JsonLine @{ id = $request.id; result = $result }
    }
}
"#
            .replace("MODE", mode);
            std::fs::write(&script, script_body).unwrap();

            let connected = CodexAppServerClient::connect(CodexLocator::at(&command)).await;
            match mode {
                "ready" => {
                    let mut client = connected.expect("fake App Server initializes");
                    assert_eq!(client.version, "codex-cli 0.0.0-test");
                    assert_eq!(client.command, ["codex", "app-server", "--stdio"]);
                    let data = client.read_rate_limits().await.unwrap();
                    assert_eq!(data.source, RateLimitSource::ByLimitId);
                    assert_eq!(data.snapshot.windows.len(), 1);
                    assert_eq!(data.snapshot.windows[0].used_percent, 37.0);
                    let threads = client.list_threads().await.unwrap();
                    assert_eq!(threads.len(), 1);
                    assert_eq!(threads[0].id, "thread-a");
                    assert_eq!(threads[0].session_id.as_deref(), Some("session-a"));
                    assert_eq!(threads[0].name.as_deref(), Some("Synthetic Codex title"));
                    let detail = client.read_thread("thread-a").await.unwrap();
                    assert_eq!(detail["thread"]["id"], "thread-a");
                    assert_eq!(
                        detail["thread"]["turns"][0]["items"][0]["content"][0]["text"],
                        "Synthetic previous question"
                    );
                    client.shutdown().await.unwrap();
                }
                "auth" => {
                    let mut client = connected.expect("fake App Server initializes");
                    assert!(matches!(
                        client.read_rate_limits().await,
                        Err(ProbeError::NotAuthenticated)
                    ));
                    client.shutdown().await.unwrap();
                }
                "malformed" | "crash" => assert!(matches!(
                    connected,
                    Err(ProbeError::ProtocolFailure("initialize"))
                )),
                "crash-after-init" => {
                    let mut client = connected.expect("initialization response arrives");
                    assert!(matches!(
                        client.read_rate_limits().await,
                        Err(ProbeError::ProtocolFailure(_))
                    ));
                    client.shutdown().await.unwrap();
                }
                _ => unreachable!(),
            }
            std::fs::remove_file(command).unwrap();
            std::fs::remove_file(script).unwrap();
        }

        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn selects_explicit_stdio_switch_when_advertised() {
        let args = stdio_arguments("Usage: codex app-server [OPTIONS]\n  --stdio\n").unwrap();
        assert_eq!(args, ["app-server", "--stdio"]);
    }

    #[test]
    fn selects_explicit_stdio_url_when_switch_is_unavailable() {
        let args = stdio_arguments("--listen <URL> (stdio:// supported)").unwrap();
        assert_eq!(args, ["app-server", "--listen", "stdio://"]);
    }

    #[test]
    fn accepts_stdio_only_when_help_confirms_it_is_the_default() {
        assert_eq!(
            stdio_arguments("--listen <URL> [default: stdio://]").unwrap(),
            ["app-server", "--listen", "stdio://"]
        );
        assert_eq!(
            stdio_arguments("Usage: codex app-server [default: stdio://]").unwrap(),
            ["app-server"]
        );
        assert!(stdio_arguments("Usage: codex app-server").is_none());
    }

    #[test]
    fn version_line_is_bounded_and_trimmed() {
        assert_eq!(
            first_nonempty_line("\n  codex-cli 1.2.3 \n"),
            Some("codex-cli 1.2.3".to_owned())
        );
        assert_eq!(first_nonempty_line("\n  \n"), None);
    }

    #[test]
    fn rpc_response_requires_result_and_surfaces_rpc_and_auth_errors() {
        assert_eq!(
            extract_result(&json!({"id": 7, "result": {"ok": true}}), "test").unwrap(),
            json!({"ok": true})
        );
        assert!(matches!(
            extract_result(
                &json!({"id": 7, "error": {"code": -1, "message": "denied"}}),
                "test"
            ),
            Err(ProbeError::RpcRejected("test"))
        ));
        assert!(matches!(
            extract_result(
                &json!({"id": 7, "error": {"message": "Not authenticated"}}),
                "account/rateLimits/read"
            ),
            Err(ProbeError::NotAuthenticated)
        ));
        assert!(matches!(
            extract_result(&json!({"id": 7}), "test"),
            Err(ProbeError::ProtocolFailure("test"))
        ));
    }

    #[test]
    fn rpc_responses_are_matched_by_id_and_notifications_are_skipped() {
        assert!(matches_rpc_id(&json!({"id": 12, "result": {}}), 12));
        assert!(!matches_rpc_id(&json!({"id": 11, "result": {}}), 12));
        assert!(!matches_rpc_id(
            &json!({"method": "account/rateLimits/updated"}),
            12
        ));
        assert!(matches!(
            parse_protocol_line("{invalid", "test"),
            Err(ProbeError::ProtocolFailure("test"))
        ));
    }
}
