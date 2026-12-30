# Run from PowerShell. Soloist prompts for the private key directly.
[CmdletBinding()]
param([string]$SoloistPath)
$ErrorActionPreference = 'Stop'
if (-not $SoloistPath) {
    $SoloistPath = Join-Path $env:LOCALAPPDATA 'Hover\Soloist\soloist.exe'
    if (-not (Test-Path -LiteralPath $SoloistPath -PathType Leaf)) {
        $SoloistPath = "$PSScriptRoot\target\soloist-check\soloist.exe"
    }
}
$source = (Resolve-Path -LiteralPath $SoloistPath).Path
function Assert-SpotifySignature([string]$FilePath) {
    $signature = Get-AuthenticodeSignature -LiteralPath $FilePath
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Spotify AB,') {
        throw 'Expected a valid Spotify AB signature. Download the official Windows build.'
    }
}
Assert-SpotifySignature $source
$folder = Join-Path $env:LOCALAPPDATA 'Hover\Soloist'
New-Item -ItemType Directory -Force -Path $folder | Out-Null
$destination = Join-Path $folder 'soloist.exe'
if ($source -ne $destination) { Copy-Item -LiteralPath $source -Destination $destination -Force }
Assert-SpotifySignature $destination
& $destination setup-api-key
if ($LASTEXITCODE -ne 0) { throw 'Soloist setup failed.' }
[Environment]::SetEnvironmentVariable('HOVER_SOLOIST', $destination, 'User')
$env:HOVER_SOLOIST = $destination
Write-Host 'Restart the Soloist-enabled Hover build and choose Hover in Spotify Connect.'
