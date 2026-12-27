[CmdletBinding()]
param([switch]$EraseData)
$ErrorActionPreference = 'Stop'
$homePath = if ($env:CODEX_HOME) { [IO.Path]::GetFullPath($env:CODEX_HOME) } else { Join-Path $HOME '.codex' }
$plugin = Join-Path $PSScriptRoot '..\plugin\bin\chatseam.exe'
if (!(Test-Path -LiteralPath $plugin -PathType Leaf)) { throw 'Run this script from a ChatSeam marketplace checkout or archive.' }
if ($env:CHATSEAM_DATA -and $EraseData) { throw 'A custom data folder is configured. Automatic erasure only supports the default location.' }
$sha = [Security.Cryptography.SHA256]::Create()
try {
    $id = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($homePath.ToLowerInvariant()))).Replace('-','').ToLowerInvariant().Substring(0,16)
} finally { $sha.Dispose() }
$base = [IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'ChatSeam'))
$data = [IO.Path]::GetFullPath((Join-Path $base $id))
& $plugin disable
if ($LASTEXITCODE) {throw 'Could not stop the helper. No data removed.'}
# Codex and Windows may briefly retain the package while the helper exits.
# Only remove via Codex. Never force-delete a cache entry or kill the desktop.
for ($attempt = 0; $attempt -lt 5; $attempt++) {
    $installed = codex plugin list --json | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'Could not inspect the installed plugins'}
    if ($installed.installed.pluginId -notcontains 'chatseam@chatseam') {break}
    $result = codex plugin remove chatseam@chatseam 2>&1
    if (!$LASTEXITCODE) {Write-Output $result; break}
    if ($attempt -eq 4) {throw "Codex could not remove ChatSeam. Close active ChatSeam panels and try again. $result"}
    Start-Sleep -Milliseconds (300 * ($attempt + 1))
}
$marketplaces = codex plugin marketplace list --json | ConvertFrom-Json
if ($LASTEXITCODE) {throw 'Could not inspect marketplace sources'}
if (($marketplaces | ConvertTo-Json -Depth 8) -match '"chatseam"') {
    codex plugin marketplace remove chatseam
    if ($LASTEXITCODE) {throw 'Marketplace removal failed'}
}
if ($EraseData -and (Test-Path -LiteralPath $data -PathType Container)) {
    if ([IO.Path]::GetDirectoryName($data) -ne $base -or (Split-Path -Leaf $data) -notmatch '^[a-f0-9]{16}$') { throw 'Unexpected data path' }
    foreach ($path in @($base,$data)) {
        if ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'Refusing a linked directory'}
    }
    if (!(Test-Path -LiteralPath (Join-Path $data 'settings.json') -PathType Leaf)) {throw 'Missing ChatSeam settings. Refusing deletion.'}
    $cfg = Get-Content -LiteralPath (Join-Path $data 'settings.json') -Raw | ConvertFrom-Json
    if ($cfg.schema -ne 1 -or $cfg.enabled -ne $false) { throw 'Disable this profile before erasing it.' }
    Start-Sleep -Seconds 2
    if (Get-ChildItem -LiteralPath $data -Recurse -Force -Attributes ReparsePoint) { throw 'Refusing to erase linked content' }
    Remove-Item -LiteralPath $data -Recurse -Force
    Write-Output 'ChatSeam device identity, local copies and recovery history erased.'
} else { Write-Output 'ChatSeam removed. Local recovery history was kept.' }
