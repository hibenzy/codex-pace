$ErrorActionPreference = 'SilentlyContinue'

function Get-CodexProjectName([string]$workingDirectory) {
    if ([string]::IsNullOrWhiteSpace($workingDirectory)) { return '' }
    $fallback = [System.IO.Path]::GetFileName($workingDirectory.TrimEnd([char[]]@('\', '/')))
    try {
        $current = Get-Item -LiteralPath $workingDirectory -ErrorAction Stop
        while ($current) {
            if (Test-Path -LiteralPath (Join-Path $current.FullName '.git')) { return $current.Name }
            $current = $current.Parent
        }
    } catch {}
    return $fallback
}

function Protect-DisplayText([string]$text, [int]$maximumLength) {
    if ([string]::IsNullOrWhiteSpace($text)) { return '' }
    $text = $text -replace '\s+', ' '
    $text = $text -replace '(?i)Bearer\s+[A-Za-z0-9._~+/-]+=*', '[redacted]'
    $text = $text -replace '(?i)\b(sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9]{12,}|github_pat_[A-Za-z0-9_]{12,})\b', '[redacted]'
    $text = $text -replace '\bAKIA[0-9A-Z]{16}\b', '[redacted]'
    $text = $text -replace '\bxox[baprs]-[A-Za-z0-9-]{10,}\b', '[redacted]'
    $text = $text -replace '\beyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\b', '[redacted]'
    $text = $text -replace '(?i)\b(api[_-]?key|access[_-]?token|secret|password)\s*[:=]\s*\S+', '$1=[redacted]'
    if ($text.Length -gt $maximumLength) { $text = $text.Substring(0, $maximumLength - 3) + '...' }
    return $text
}

try {
    [Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
    $raw = [Console]::In.ReadToEnd()
    if ([string]::IsNullOrWhiteSpace($raw)) { exit 0 }
    $event = $raw | ConvertFrom-Json
    $name = [string]$event.hook_event_name
    if (-not $name) { $name = [string]$event.event }
    $root = Join-Path $env:LOCALAPPDATA 'CodexPace'
    [System.IO.Directory]::CreateDirectory($root) | Out-Null
    $statePath = Join-Path $root 'codex-task-state.json'
    $lock = $null
    for ($attempt = 0; $attempt -lt 40 -and -not $lock; $attempt++) {
        try { $lock = [System.IO.File]::Open("$statePath.lock", [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None) }
        catch { Start-Sleep -Milliseconds 50 }
    }
    if (-not $lock) { exit 0 }

    $previous = @()
    if (Test-Path -LiteralPath $statePath) {
        try {
            $previousJson = [System.IO.File]::ReadAllText($statePath, [System.Text.UTF8Encoding]::new($false))
            $stored = $previousJson | ConvertFrom-Json
            if ($stored.schemaVersion -eq 2 -and $stored.tasks) { $previous = @($stored.tasks) }
            elseif ($stored.schemaVersion -eq 1) {
                # Do not reuse legacy task titles; old PowerShell builds could corrupt UTF-8.
                $previous = @()
            }
        } catch {}
    }

    $sessionId = [string]$event.session_id
    if (-not $sessionId) { $sessionId = 'default' }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try { $taskKey = [BitConverter]::ToString($sha.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($sessionId))).Replace('-', '').ToLowerInvariant() }
    finally { $sha.Dispose() }

    $existing = @($previous | Where-Object { $_.taskKey -eq $taskKey } | Select-Object -First 1)
    $title = if ($existing.Count -gt 0) { [string]$existing[0].title } else { '' }
    $latestPrompt = if ($existing.Count -gt 0) { [string]$existing[0].latestPrompt } else { '' }
    $latestResponse = if ($existing.Count -gt 0) { [string]$existing[0].latestResponse } else { '' }
    $projectName = if ($existing.Count -gt 0) { [string]$existing[0].projectName } else { '' }
    if (-not [string]::IsNullOrWhiteSpace([string]$event.cwd)) {
        $projectName = Get-CodexProjectName ([string]$event.cwd)
    }
    $status = 'ready'
    switch ($name) {
        'UserPromptSubmit' {
            $prompt = [string]$event.prompt
            if (-not $prompt) { $prompt = [string]$event.user_prompt }
            if (-not [string]::IsNullOrWhiteSpace($prompt)) {
                $title = Protect-DisplayText (($prompt -split "`r?`n", 2)[0].Trim()) 96
                $latestPrompt = Protect-DisplayText $prompt 800
            }
            $status = 'running'
        }
        'PreToolUse' { $status = 'running' }
        'PermissionRequest' { $status = 'needsInput' }
        'Stop' {
            $lastMessage = [string]$event.last_assistant_message
            if (-not [string]::IsNullOrWhiteSpace($lastMessage)) {
                $latestResponse = Protect-DisplayText $lastMessage 400
            }
            $status = 'ready'
        }
        'Interrupt' { $status = 'interrupted' }
        'SessionStart' { $status = 'ready' }
        'SessionEnd' {
            $previous = @($previous | Where-Object { $_.taskKey -ne $taskKey })
            $record = [ordered]@{ schemaVersion = 2; tasks = @($previous | Select-Object -Last 16) }
            $json = $record | ConvertTo-Json -Compress -Depth 4
            [System.IO.File]::WriteAllText("$statePath.$PID.tmp", $json, [System.Text.UTF8Encoding]::new($false))
            Move-Item -LiteralPath "$statePath.$PID.tmp" -Destination $statePath -Force
            return
        }
        default { exit 0 }
    }
    $updatedAt = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $previous = @($previous | Where-Object { $_.taskKey -ne $taskKey })
    $previous += [ordered]@{ taskKey = $taskKey; status = $status; title = $title; latestPrompt = $latestPrompt; latestResponse = $latestResponse; projectName = $projectName; updatedAt = $updatedAt }
    $record = [ordered]@{ schemaVersion = 2; tasks = @($previous | Select-Object -Last 16) }
    $json = $record | ConvertTo-Json -Compress -Depth 4
    $tempPath = "$statePath.$PID.tmp"
    [System.IO.File]::WriteAllText($tempPath, $json, [System.Text.UTF8Encoding]::new($false))
    Move-Item -LiteralPath $tempPath -Destination $statePath -Force
} catch {} finally { if ($lock) { $lock.Dispose() } }
exit 0
