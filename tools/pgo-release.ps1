# Profile-Guided Optimization (PGO) release build pipeline for Windows (`ferrite-server.exe`).
#
# Usage:
#   pwsh -File tools/pgo-release.ps1 [-OutDir target/pgo-release] [-TrainBots 300] [-WalkSecs 30]
#
# Prerequisites:
#   rustup component add llvm-tools-preview
param(
    [string]$OutDir = "",
    [int]$TrainBots = 300,
    [int]$WalkSecs = 30
)

$ErrorActionPreference = "Stop"

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $out = Join-Path $root "target\pgo-release"
} elseif ([System.IO.Path]::IsPathRooted($OutDir)) {
    $out = $OutDir
} else {
    $out = Join-Path $root $OutDir
}

$dataDir = Join-Path $out "data"
if (Test-Path $dataDir) {
    Remove-Item -Recurse -Force $dataDir
}
New-Item -ItemType Directory -Force -Path $dataDir | Out-Null

$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME ".rustup" }
$profdata = Get-ChildItem -Path (Join-Path $rustupHome "toolchains") -Filter "llvm-profdata.exe" -Recurse -File -ErrorAction SilentlyContinue |
    Select-Object -First 1 -ExpandProperty FullName
if (-not $profdata) {
    throw "llvm-profdata.exe not found: run 'rustup component add llvm-tools-preview'"
}

Push-Location $root
try {
    $genDir = Join-Path $out "gen"
    $useDir = Join-Path $out "use"
    $merged = Join-Path $dataDir "merged.profdata"

    Write-Host "[1/4] Building instrumented training binary (examples/bots)..."
    $env:RUSTFLAGS = "-Cprofile-generate=$dataDir"
    $env:CARGO_TARGET_DIR = $genDir
    cargo build --release -p ferrite-server --example bots --example worldgen_1t
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[2/4] Collecting PGO profile with $TrainBots walking bots (${WalkSecs}s)..."
    $env:BOTS_STAGGER_MS = "5"
    $env:BOTS_VIEW = "6"
    $env:BOTS_FORCELOAD = "10"
    $env:BOTS_WALK_SECS = "$WalkSecs"
    $botsExe = Join-Path $genDir "release\examples\bots.exe"
    $trainLog = Join-Path $out "train.log"
    # Windows PowerShell turns a redirected stderr line into a terminating error under "Stop".
    $ErrorActionPreference = "Continue"
    & $botsExe $TrainBots *> $trainLog
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE -ne 0) {
        Get-Content $trainLog -Tail 40
        exit $LASTEXITCODE
    }
    # The bots run on superflat, which never generates terrain: without this pass the
    # world generator has all-zero counters and is optimized as cold code.
    $worldgenExe = Join-Path $genDir "release\examples\worldgen_1t.exe"
    & $worldgenExe 256 2 4
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[3/4] Merging LLVM profile data..."
    & $profdata merge -o $merged $dataDir
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[4/4] Building PGO-optimized production ferrite-server.exe..."
    $env:RUSTFLAGS = "-Cprofile-use=$merged -Cllvm-args=-pgo-warn-missing-function"
    $env:CARGO_TARGET_DIR = $useDir
    cargo build --release -p ferrite-server --bin ferrite-server
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $dst = Join-Path $out "ferrite-server-pgo.exe"
    Copy-Item -Force (Join-Path $useDir "release\ferrite-server.exe") $dst
    Write-Host "Built PGO-optimized server: $dst"
} finally {
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    Pop-Location
}
