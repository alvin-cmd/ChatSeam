# Install through Codex. Opening the dashboard does not enable synchronization.
[CmdletBinding()]
param([switch]$Local, [switch]$NoOpen)
$ErrorActionPreference = 'Stop'
$dashboard = 'codex://plugins/chatseam@chatseam/app/chatseam_dashboard?path=%2F'
$source = 'alvin-cmd/ChatSeam'
$cacheInUse = $false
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
    $refresh = codex plugin marketplace upgrade chatseam --json 2>&1
    if ($LASTEXITCODE) {
        # Codex may update the marketplace successfully and then try to
        # replace an unchanged plugin for a documentation-only revision.
        if (($refresh -join " ") -notmatch 'failed to detach plugin cache entry') {
            throw "Could not update the ChatSeam marketplace. $refresh"
        }
        $cacheInUse = $true
    }
}

# A marketplace refresh can already update an installed plugin. Reinstalling
# the same version asks Windows to replace a directory Codex may have open.
$inventory = codex plugin list --marketplace chatseam --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Codex could not check the installed version of ChatSeam.' }
$plugin = $inventory.installed | Where-Object { $_.pluginId -eq 'chatseam@chatseam' }
$current = $false
if ($plugin.enabled -and $plugin.source.path -and $plugin.version -match '^\d+\.\d+\.\d+[-.a-zA-Z0-9]*$') {
    $manifest = Get-Content -LiteralPath (Join-Path $plugin.source.path 'plugin.json') -Raw | ConvertFrom-Json
    $profileRoot = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $HOME '.codex' }
    $installed = Join-Path $profileRoot "plugins\cache\chatseam\chatseam\$($plugin.version)"
    $current = $manifest.version -eq $plugin.version
    foreach ($asset in @('plugin.json','mcp.json','NOTICE.txt','bin\chatseam.exe','ui\dashboard.html','skills\chatseam\SKILL.md',
                          'assets\overview.png','assets\devices.png',
                          'assets\chatseam.svg','assets\sidebar.svg','assets\sidebar-light.png','assets\sidebar-dark.png')) {
        if (!$current) { break }
        $file = Join-Path $installed $asset
        $current = (Test-Path -LiteralPath $file -PathType Leaf) -and
            ((Get-FileHash -LiteralPath $file).Hash -eq (Get-FileHash -LiteralPath (Join-Path $plugin.source.path $asset)).Hash)
    }
}
if ($current) {
    if ($cacheInUse) {
        Write-Warning 'Codex is using an earlier session. Verified the installed files against the refreshed marketplace. Reopen Codex after active tasks finish to reload the sidebar.'
    }
    Write-Output "ChatSeam $($plugin.version) is up to date."
} elseif ($cacheInUse) {
    throw 'Codex is holding the previous plugin open. Once active tasks finish, close Codex and retry the update.'
} else {
    $plugin = codex plugin add chatseam@chatseam --json | ConvertFrom-Json
    if ($LASTEXITCODE -or $plugin.pluginId -ne 'chatseam@chatseam') { throw 'Codex could not install ChatSeam.' }
    Write-Output "Installed ChatSeam $($plugin.version)."
}
if ($NoOpen) { Write-Output $dashboard; return }
try {
    Start-Process -FilePath $dashboard
} catch {
    throw "ChatSeam is installed. Open Codex and choose ChatSeam from the sidebar. Windows could not open $dashboard"
}
