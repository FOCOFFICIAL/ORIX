$ErrorActionPreference = "Stop"
if (-not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
    $vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (!$vs -and $env:ORIX_VS_BUILD_TOOLS -and (Test-Path (Join-Path $env:ORIX_VS_BUILD_TOOLS 'VC'))) { $vs = $env:ORIX_VS_BUILD_TOOLS }
    if ($vs) {
        $vc = Get-ChildItem "$vs\VC\Tools\MSVC" -Directory | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty FullName
        $sdk = "${env:ProgramFiles(x86)}\Windows Kits\10"
        $ver = Get-ChildItem "$sdk\Lib" -Directory | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty Name
        $env:PATH = "$vc\bin\Hostx64\x64;$sdk\bin\$ver\x64;$env:PATH"
        $env:LIB = "$vc\lib\x64;$sdk\Lib\$ver\um\x64;$sdk\Lib\$ver\ucrt\x64"
        $env:INCLUDE = "$vc\include;$sdk\Include\$ver\um;$sdk\Include\$ver\ucrt;$sdk\Include\$ver\shared"
    }
}
if ($args -contains '-TestHistory') {
    cargo test --release --locked -j 12 --offline -- --nocapture
} else {
    cargo build --release -j 12 @args
}
exit $LASTEXITCODE
