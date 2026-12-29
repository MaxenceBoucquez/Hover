param([switch]$DebugBuild)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" | Sort-Object FullName -Descending | Select-Object -First 1
    if (!$sdk) { throw 'Windows SDK x64 requis (MakeAppx).' }
    $profile = if ($DebugBuild) { 'debug' } else { 'release' }
    $flags = @('build','--locked')
    if (!$DebugBuild) { $flags += '--release' }
    & cargo @flags
    if ($LASTEXITCODE) { throw 'Cargo build failed' }
    $stage = New-Item -ItemType Directory -Path (Join-Path 'target' ([guid]::NewGuid().ToString()))
    New-Item -ItemType Directory -Force -Path 'dist' | Out-Null
    Copy-Item -LiteralPath 'packaging/AppxManifest.xml' -Destination $stage.FullName
    Copy-Item -LiteralPath 'packaging/Assets' -Destination $stage.FullName -Recurse
    Copy-Item -LiteralPath "target/$profile/spotiplayer.exe" -Destination (Join-Path $stage.FullName 'SpotiPlayer.exe')
    $out = "dist/SpotiPlayer-$profile-unsigned.msix"
    & $sdk.FullName pack /o /d $stage.FullName /p $out
    if ($LASTEXITCODE) { throw 'MSIX packaging failed' }
    Get-FileHash -Algorithm SHA256 $out
} finally {
    Pop-Location
}
