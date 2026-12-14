$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    Write-Host "=== [1/4] TypeScript typecheck ===" -ForegroundColor Cyan
    pnpm typecheck
    if ($LASTEXITCODE -ne 0) { throw "pnpm typecheck failed" }

    Write-Host "=== [2/4] Frontend Vitest unit tests ===" -ForegroundColor Cyan
    pnpm test
    if ($LASTEXITCODE -ne 0) { throw "pnpm test failed" }

    Write-Host "=== [3/4] Frontend production build ===" -ForegroundColor Cyan
    pnpm build
    if ($LASTEXITCODE -ne 0) { throw "pnpm build failed" }

    Write-Host "=== [4/4] Rust unit & integration tests ===" -ForegroundColor Cyan
    cargo test --manifest-path "$root\src-tauri\Cargo.toml"
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }

    Write-Host "=== ALL VERIFICATIONS PASSED ===" -ForegroundColor Green
} finally {
    Pop-Location
}
