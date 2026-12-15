<#
.SYNOPSIS
Starts VoiceDictation for the real-machine acceptance run.

.DESCRIPTION
Prepares a throw-away data directory and the service credentials, then starts the
application. The credentials are read at run time from the user's livekit-demo
project (agent\agent.py) and are passed to the child process through environment
variables only. Nothing is written into this repository.

The application installs a global keyboard hook, uses the microphone and can send
paste keystrokes to other programs. Run it only when someone is at the computer.

.PARAMETER LivekitAgentDir
Directory that contains agent.py of the livekit-demo project.

.PARAMETER DataDir
Data directory for this run. Defaults to a folder under
%LOCALAPPDATA%\Temp\opencode\.drafts, so the real user data is not touched.
Delete the folder to start from a clean state (first-run onboarding).

.PARAMETER ExePath
Executable to start. Default: the debug build in src-tauri\target\debug.

.PARAMETER SkipDevServer
Do not start the web development server on http://127.0.0.1:1420. Debug builds load
the interface from that address, so only use this switch with a build that bundles
the interface (installer or release build).

.PARAMETER DryRun
Print what would be used (secrets masked) and exit without starting anything.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File scripts\run-real-machine.ps1 -DryRun

.EXAMPLE
powershell -ExecutionPolicy Bypass -File scripts\run-real-machine.ps1
#>
[CmdletBinding()]
param(
    [string]$LivekitAgentDir = (Join-Path $env:USERPROFILE 'Desktop\livekit-demo\agent'),
    [string]$DataDir = (Join-Path $env:LOCALAPPDATA 'Temp\opencode\.drafts\voice-dictation-acceptance\data'),
    [string]$ExePath = '',
    [switch]$SkipDevServer,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$DevServerUrl = 'http://127.0.0.1:1420'

function Mask-Secret {
    param([string]$Value)
    if ([string]::IsNullOrEmpty($Value)) { return '<empty>' }
    if ($Value.Length -le 8) { return '<set, ' + $Value.Length + ' chars>' }
    return $Value.Substring(0, 4) + '...' + $Value.Substring($Value.Length - 2) + ' (' + $Value.Length + ' chars)'
}

# --- 1. Read the defaults from agent.py -------------------------------------
$AgentFile = Join-Path $LivekitAgentDir 'agent.py'
if (-not (Test-Path -LiteralPath $AgentFile)) {
    throw "agent.py not found: $AgentFile. Pass -LivekitAgentDir."
}
$AgentSource = Get-Content -LiteralPath $AgentFile -Raw -Encoding UTF8

function Get-PythonDefault {
    param([string]$Name)
    $pattern = 'os\.environ\.get\(\s*["'']' + [regex]::Escape($Name) + '["'']\s*,\s*["'']([^"'']*)["'']'
    $match = [regex]::Match($script:AgentSource, $pattern)
    if (-not $match.Success) { return '' }
    return $match.Groups[1].Value
}

$LlmBaseUrl = Get-PythonDefault 'LLM_BASE_URL'
$LlmModel = Get-PythonDefault 'LLM_MODEL'
$LlmApiKey = Get-PythonDefault 'LLM_API_KEY'
if ($env:LLM_BASE_URL) { $LlmBaseUrl = $env:LLM_BASE_URL }
if ($env:LLM_API_KEY) { $LlmApiKey = $env:LLM_API_KEY }
if ($env:VOICEDICTATION_LLM_MODEL) {
    $LlmModel = $env:VOICEDICTATION_LLM_MODEL
} elseif ($env:LLM_MODEL) {
    $LlmModel = $env:LLM_MODEL
} elseif ($LlmBaseUrl -and $LlmApiKey) {
    # The name in agent.py may not be the id the server actually serves, so ask the server.
    try {
        $modelHeaders = @{ Authorization = 'Bearer ' + $LlmApiKey }
        $modelResponse = Invoke-RestMethod -Uri ($LlmBaseUrl.TrimEnd('/') + '/models') -Headers $modelHeaders -TimeoutSec 15 -Method Get
        $modelIds = @($modelResponse.data | ForEach-Object { $_.id } | Where-Object { $_ })
        if ($modelIds.Count -gt 0) {
            $LlmModel = $modelIds[0]
            Write-Host ('[info] model id taken from the server: ' + $LlmModel)
        }
    } catch {
        Write-Host '[warn] could not read the model list from the server; using the default name from agent.py.'
    }
}

$AsrUrl = ''
$asrMatch = [regex]::Match($AgentSource, '(?m)^\s*WSASR_URL\s*=\s*(?:os\.environ\.get\(\s*["'']WSASR_URL["'']\s*,\s*)?["'']([^"'']+)["'']')
if ($asrMatch.Success) { $AsrUrl = $asrMatch.Groups[1].Value }
if ($env:WSASR_URL) { $AsrUrl = $env:WSASR_URL }

$AsrUser = ''
$AsrToken = ''
if ($AsrUrl) {
    $asrUri = [System.Uri]$AsrUrl
    $query = $asrUri.Query.TrimStart('?')
    $kept = @()
    foreach ($pair in ($query -split '&')) {
        if (-not $pair) { continue }
        $parts = $pair -split '=', 2
        $key = [System.Uri]::UnescapeDataString($parts[0])
        $value = if ($parts.Count -gt 1) { [System.Uri]::UnescapeDataString($parts[1]) } else { '' }
        if ($key -ieq 'userid') { $AsrUser = $value }
        elseif ($key -ieq 'token') { $AsrToken = $value }
        else { $kept += $pair }
    }
    $builder = [System.UriBuilder]$asrUri
    $builder.Query = ($kept -join '&')
    $AsrUrl = $builder.Uri.GetLeftPart([System.UriPartial]::Path)
    if ($builder.Query) { $AsrUrl = $AsrUrl + '?' + $builder.Query.TrimStart('?') }
}
if ($env:WSASR_USER_ID) { $AsrUser = $env:WSASR_USER_ID }
if ($env:WSASR_TOKEN) { $AsrToken = $env:WSASR_TOKEN }

# agent.py keeps the ASR address in WSASR_URL and puts the test credentials into the
# session address elsewhere ("{WSASR_URL}?userid=...&token=..."). Fall back to that line.
if ((-not $AsrUser -or -not $AsrToken) -and $AsrUrl) {
    $credentialMatch = [regex]::Match($AgentSource, '\{WSASR_URL\}\?([^"'']*)')
    if ($credentialMatch.Success) {
        foreach ($pair in ($credentialMatch.Groups[1].Value -split '&')) {
            $parts = $pair -split '=', 2
            if ($parts.Count -ne 2) { continue }
            if ($parts[0] -eq 'userid' -and -not $AsrUser) { $AsrUser = $parts[1] }
            if ($parts[0] -eq 'token' -and -not $AsrToken) { $AsrToken = $parts[1] }
        }
    }
}
if ($env:WSASR_USER_ID) { $AsrUser = $env:WSASR_USER_ID }
if ($env:WSASR_TOKEN) { $AsrToken = $env:WSASR_TOKEN }

# --- 2. Validate -------------------------------------------------------------
$problems = @()
if (-not $AsrUrl) { $problems += 'Streaming ASR address not found (WSASR_URL).' }
if (-not $AsrUser) { $problems += 'Streaming ASR user id not found (userid).' }
if (-not $AsrToken) { $problems += 'Streaming ASR token not found (token).' }
if (-not $LlmBaseUrl) { $problems += 'LLM base URL not found (LLM_BASE_URL).' }
if (-not $LlmApiKey) { $problems += 'LLM API key not found (LLM_API_KEY).' }
if ($problems.Count -gt 0) {
    $problems | ForEach-Object { Write-Host ("[error] " + $_) }
    exit 2
}

if (-not $ExePath) { $ExePath = Join-Path $ProjectRoot 'src-tauri\target\debug\voice-dictation.exe' }
if (-not $DryRun -and -not (Test-Path -LiteralPath $ExePath)) {
    throw "Executable not found: $ExePath. Build it first (cargo build in src-tauri) or pass -ExePath."
}

# --- 3. Environment for the child process -----------------------------------
$env:VOICEDICTATION_DATA_DIR = $DataDir
$env:VOICEDICTATION_ASR_URL = $AsrUrl
$env:VOICEDICTATION_ASR_USER_ID = $AsrUser
$env:VOICEDICTATION_ASR_TOKEN = $AsrToken
$env:VOICEDICTATION_LLM_BASE_URL = $LlmBaseUrl
$env:VOICEDICTATION_LLM_API_KEY = $LlmApiKey
if ($LlmModel) {
    $env:VOICEDICTATION_LLM_MODEL = $LlmModel
    $env:VOICEDICTATION_LLM_POLISH_MODEL = $LlmModel
    $env:VOICEDICTATION_LLM_TRANSLATE_MODEL = $LlmModel
}

Write-Host ("Data directory : " + $DataDir)
Write-Host ("ASR address    : " + $AsrUrl)
Write-Host ("ASR user id    : " + (Mask-Secret $AsrUser))
Write-Host ("ASR token      : " + (Mask-Secret $AsrToken))
Write-Host ("LLM base URL   : " + $LlmBaseUrl)
Write-Host ("LLM model      : " + $LlmModel)
Write-Host ("LLM API key    : " + (Mask-Secret $LlmApiKey))
Write-Host ("Executable     : " + $ExePath)

if ($DryRun) {
    Write-Host '[dry run] nothing was started.'
    exit 0
}

# --- 4. Web development server (debug builds load the interface from it) -----
if (-not $SkipDevServer) {
    $listening = $false
    try {
        $listening = $null -ne (Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction Stop | Select-Object -First 1)
    } catch {
        $listening = $false
    }
    if ($listening) {
        Write-Host ("[info] a server is already listening on " + $DevServerUrl)
    } else {
        Write-Host '[info] starting the web development server on 127.0.0.1:1420 ...'
        Start-Process -FilePath 'node' -ArgumentList 'scripts/run-e2e.mjs', '--hold' -WorkingDirectory $ProjectRoot -WindowStyle Hidden
        $deadline = (Get-Date).AddSeconds(40)
        while ((Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 500
            try {
                if ($null -ne (Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction Stop | Select-Object -First 1)) { $listening = $true; break }
            } catch { }
        }
        if (-not $listening) { throw 'The web development server did not start within 40 seconds.' }
    }
}

# --- 5. Start the application ------------------------------------------------
if (-not (Test-Path -LiteralPath $DataDir)) {
    New-Item -ItemType Directory -Path $DataDir -Force | Out-Null
}
Start-Process -FilePath $ExePath -WorkingDirectory (Split-Path -Parent $ExePath)
Write-Host '[info] application started. Close it from the tray menu ("Exit").'
