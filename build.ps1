# Rebuild DiskClean and copy the release binaries into this folder.
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
cargo build --release --bins -j 2
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'target\release\diskclean.exe') -Destination $PSScriptRoot -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'target\release\diskclean-cli.exe') -Destination $PSScriptRoot -Force
Write-Host "Built: diskclean.exe, diskclean-cli.exe"
