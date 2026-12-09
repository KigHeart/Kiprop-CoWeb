$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
    throw "Docker CLI not found. Install/start Docker Desktop, then rerun this script."
}
docker info *> $null
if ($LASTEXITCODE -ne 0) {
    throw "Docker engine is not running. Start Docker Desktop and rerun."
}

if (-not (Test-Path ".env.local")) {
    Copy-Item ".env.local.example" ".env.local"
    Write-Host "Created .env.local from the safe local template."
}

docker compose --env-file .env.local -f quditalk-dev.compose.yml up -d --build
if ($LASTEXITCODE -ne 0) {
    throw "Docker Compose failed. Inspect with: docker compose --env-file .env.local -f quditalk-dev.compose.yml logs"
}

Write-Host "Waiting briefly for the API health endpoint..."
$Healthy = $false
for ($Attempt = 0; $Attempt -lt 20; $Attempt++) {
    try {
        $Health = Invoke-RestMethod -Uri "http://localhost:8080/health" -TimeoutSec 2
        if ($Health -eq "ok") { $Healthy = $true; break }
    } catch { }
    Start-Sleep -Seconds 2
}
if (-not $Healthy) {
    Write-Warning "API did not become healthy within 40 seconds. Inspect: docker compose --env-file .env.local -f quditalk-dev.compose.yml logs api livekit"
}

Write-Host ""
Write-Host "QudiTalk services requested."
Write-Host "API health:  http://localhost:8080/health"
Write-Host "LiveKit:     ws://localhost:7880"
Write-Host "MinIO:       http://localhost:9001"
Write-Host ""
Write-Host "In a second PowerShell window, from the repository root run:"
Write-Host "  py -m http.server 4173"
Write-Host "Then open:"
Write-Host "  http://localhost:4173/quditalk/studio/"
Write-Host ""
Write-Host "Local studio key is in .env.local. This stack uses development-only credentials."
