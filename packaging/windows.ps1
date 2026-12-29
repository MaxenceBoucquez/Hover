$ErrorActionPreference='Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $png=[IO.File]::ReadAllBytes("$PWD/docs/logo.png")
    $out=[IO.BinaryWriter]::new([IO.File]::Create("$PWD/target/Hover.ico"))
    try {
        $out.Write([byte[]](0,0,1,0,1,0,128,128,0,0,1,0,32,0))
        $out.Write([int]$png.Length)
        $out.Write([int]22)
        $out.Write($png)
    } finally { $out.Dispose() }
    $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    if (!(Test-Path $iscc)) { $iscc = (Get-Command ISCC.exe).Source }
    & $iscc packaging/windows.iss
    if ($LASTEXITCODE) {throw 'ISCC failed'}
} finally {Pop-Location}
