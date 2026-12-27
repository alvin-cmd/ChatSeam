[CmdletBinding()]
param([switch]$Verify)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Resolve-Path "$PSScriptRoot\..")
$hostTriple = ((rustc -vV | Select-String '^host:').Line -split ' ')[1]
if ($hostTriple -notin @('x86_64-pc-windows-gnu','x86_64-pc-windows-msvc')) { throw 'Use an x64 Windows Rust toolchain' }
$flag = if ($hostTriple.EndsWith('gnu')) { '-Wl,--no-insert-timestamp' } else { '/Brepro' }
$old = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $cargoDir = if ($env:CARGO_HOME) {$env:CARGO_HOME} else {Join-Path $HOME '.cargo'}
    $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargoDir=/cargo","--remap-path-prefix=$HOME=/user","--remap-path-prefix=$($PWD.Path)=/chatseam") -join [char]31
    cargo rustc --release --locked --bin chatseam -- -C "link-arg=$flag"
    if ($LASTEXITCODE) {throw 'Build failed'}
} finally { $env:CARGO_ENCODED_RUSTFLAGS = $old }
$built = 'target\release\chatseam.exe'
$installed = 'plugin\bin\chatseam.exe'
if ($Verify) {
    if ((Get-FileHash $built).Hash -ne (Get-FileHash $installed).Hash) {throw 'Rebuilt executable differs from the bundled build'}
} else {
    New-Item -ItemType Directory -Force plugin\bin | Out-Null
    Copy-Item -LiteralPath $built -Destination $installed -Force
}
Get-FileHash $installed -Algorithm SHA256 | Format-List

