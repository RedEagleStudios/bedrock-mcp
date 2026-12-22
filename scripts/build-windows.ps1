$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
cargo build --release --manifest-path (Join-Path $root 'Cargo.toml') -p bedrock-mcp -p bedrock-agent -p bedrock-unstable
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Output "Built $(Join-Path $root 'target\release\bedrock-mcp.exe')"
