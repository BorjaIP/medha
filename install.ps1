# Installs the medha binary from a GitHub release, no Rust needed.
#   powershell -File install.ps1 [--dry-run]
# MEDHA_RELEASE_BASE overrides the release URL (a directory holding SHA256SUMS and the
# archive; file:// works). MEDHA_INSTALL_DIR overrides the destination.
$ErrorActionPreference = 'Stop'

$base = if ($env:MEDHA_RELEASE_BASE) { $env:MEDHA_RELEASE_BASE } else { 'https://github.com/BorjaIP/medha/releases/latest/download' }
$dest = if ($env:MEDHA_INSTALL_DIR) { $env:MEDHA_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'medha\bin' }
$dry = $false
if ($args.Count -gt 1) { throw 'usage: install.ps1 [--dry-run]' }
if ($args.Count -eq 1) {
    if ($args[0] -ne '--dry-run') { throw 'usage: install.ps1 [--dry-run]' }
    $dry = $true
}
$asset = 'medha-x86_64-pc-windows-msvc.zip'

if ($dry) {
    Write-Output "dry run: would download $base/$asset"
    Write-Output "dry run: would verify it against $base/SHA256SUMS"
    Write-Output "dry run: would install medha to $(Join-Path $dest 'medha.exe')"
    exit 0
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    # WebClient reads file:// as well as https://, which Invoke-WebRequest does not.
    $web = New-Object Net.WebClient
    $web.DownloadFile("$base/SHA256SUMS", (Join-Path $tmp 'SHA256SUMS'))
    $web.DownloadFile("$base/$asset", (Join-Path $tmp $asset))

    $line = Get-Content (Join-Path $tmp 'SHA256SUMS') |
        Where-Object { $_ -match "^\S+\s+\*?$([regex]::Escape($asset))$" } | Select-Object -First 1
    if (-not $line) { throw "SHA256SUMS has no entry for $asset" }
    $want = ($line -split '\s+')[0]
    $got = (Get-FileHash -Algorithm SHA256 (Join-Path $tmp $asset)).Hash
    if ($got -ne $want) { throw "checksum mismatch for ${asset}: expected $want, got $got" }

    Expand-Archive -Path (Join-Path $tmp $asset) -DestinationPath $tmp -Force
    New-Item -ItemType Directory -Path $dest -Force | Out-Null
    Copy-Item (Join-Path $tmp 'medha.exe') (Join-Path $dest 'medha.exe') -Force
    Write-Output "installed $(Join-Path $dest 'medha.exe')"
    if (($env:PATH -split ';') -notcontains $dest) { Write-Output "add $dest to your PATH" }
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
