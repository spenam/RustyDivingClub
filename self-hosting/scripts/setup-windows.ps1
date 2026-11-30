$ErrorActionPreference = 'Stop'

Write-Host 'RustyDivingClub - first-time Windows setup' -ForegroundColor Cyan
if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
    throw 'Docker was not found. Install and start Docker Desktop first: https://www.docker.com/products/docker-desktop/'
}
docker info *> $null
if ($LASTEXITCODE -ne 0) { throw 'Docker Desktop is installed but its engine is not running. Start Docker Desktop and retry.' }

$user = Read-Host 'Choose the application username'
if ([string]::IsNullOrWhiteSpace($user) -or $user -match '[\s{}]') { throw 'Username must be non-empty and cannot contain spaces or braces.' }
$secure = Read-Host 'Choose a strong application password' -AsSecureString
$ptr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
try {
    $password = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($ptr)
    if ($password.Length -lt 4) { throw 'Use a password of at least 14 characters.' }
    $hash = docker run --rm caddy:2-alpine caddy hash-password --plaintext $password
    if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace(($hash -join ''))) { throw 'Could not generate the Caddy password hash.' }
} finally {
    if ($ptr -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr) }
    $password = $null
}

$bytes = New-Object byte[] 32
$rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
$rng.GetBytes($bytes)
$rng.Dispose()
$dbPassword = [Convert]::ToBase64String($bytes).TrimEnd('=').Replace('+','-').Replace('/','_')
$hashText = ($hash -join '').Trim()
$envText = @(
    "POSTGRES_PASSWORD=$dbPassword",
    "CADDY_AUTH_USER=$user",
    "CADDY_AUTH_HASH=$hashText",
    'CF_TUNNEL_TOKEN='
) -join "`n"
Set-Content -Path (Join-Path $PSScriptRoot '..\.env') -Value $envText -Encoding ascii
Write-Host 'Created self-hosting/.env. Keep it private; do not commit it to Git.' -ForegroundColor Green
Write-Host 'Next: from the self-hosting folder run: docker compose up --build -d'
