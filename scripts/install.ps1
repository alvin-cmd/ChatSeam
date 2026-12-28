# Install through Codex. Opening the dashboard does not enable synchronization.
[CmdletBinding()]
param([switch]$Local, [switch]$NoOpen)
$ErrorActionPreference = 'Stop'
$dashboard = 'codex://plugins/chatseam@chatseam/app/chatseam_dashboard?path=%2F'
$source = 'alvin-cmd/ChatSeam'
if ($Local) {
    $source = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
    if (!(Test-Path -LiteralPath (Join-Path $source '.agents\plugins\marketplace.json'))) {
        throw 'Use -Local from an extracted ChatSeam marketplace or checkout.'
    }
}

$catalog = codex plugin marketplace list --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Codex could not list marketplaces.' }
$existing = @($catalog.marketplaces | Where-Object { $_.name -eq 'chatseam' })
if (!$existing.Count) {
    $added = codex plugin marketplace add $source --json | ConvertFrom-Json
    if ($LASTEXITCODE -or $added.marketplaceName -ne 'chatseam') { throw 'Could not add the ChatSeam marketplace.' }
} elseif ($existing.Count -ne 1) {
    throw 'Multiple ChatSeam marketplaces found. Check the sources in Codex.'
} elseif ($Local) {
    if ($existing[0].marketplaceSource -or $existing[0].root -ne $source) {
        throw 'A different ChatSeam marketplace is already registered. Keep using its original location or remove it in Codex first.'
    }
} else {
    $remote = $existing[0].marketplaceSource
    if ($remote.sourceType -ne 'git' -or $remote.source -notmatch '^(https://github\.com/|git@github\.com:)alvin-cmd/ChatSeam(\.git)?$') {
        throw 'The existing ChatSeam marketplace points elsewhere. Check the source in Codex.'
    }
    codex plugin marketplace upgrade chatseam --json | Out-Null
    if ($LASTEXITCODE) { throw 'Could not update the ChatSeam marketplace.' }
}

$plugin = codex plugin add chatseam@chatseam --json | ConvertFrom-Json
if ($LASTEXITCODE -or $plugin.pluginId -ne 'chatseam@chatseam') { throw 'Codex could not install ChatSeam.' }
Write-Output "Installed ChatSeam $($plugin.version)."
if ($NoOpen) { Write-Output $dashboard; return }
try {
    Start-Process -FilePath $dashboard
} catch {
    throw "ChatSeam is installed. Open Codex and choose ChatSeam from the sidebar. Windows could not open $dashboard"
}
