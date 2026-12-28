# Build on an already provisioned native Windows runner. Never install MSVC/SDK
# workloads or use cargo-xwin here: the runner's installed toolchain is required.
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('x64', 'arm64')]
    [string] $Architecture
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
Set-Location $root
$target = if ($Architecture -eq 'x64') { 'x86_64-pc-windows-msvc' } else { 'aarch64-pc-windows-msvc' }
$vcArch = if ($Architecture -eq 'x64') { 'amd64' } else { 'arm64' }
$component = if ($Architecture -eq 'x64') {
    'Microsoft.VisualStudio.Component.VC.Tools.x86.x64'
} else {
    'Microsoft.VisualStudio.Component.VC.Tools.ARM64'
}
$toolchain = "1.101.0-$target"
if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() -ine $Architecture) {
    throw "Expected a native $Architecture Windows runner; found $([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture)"
}
function Check-Exit([string] $Operation) {
    if ($LASTEXITCODE -ne 0) { throw "$Operation failed with exit $LASTEXITCODE" }
}

# Public Rust toolchain components only; no new Visual Studio or SDK installation.
& rustup toolchain install $toolchain --profile minimal
Check-Exit 'rustup install'
& rustup target add --toolchain $toolchain $target
Check-Exit 'rustup target'
$rustInfo = & rustc "+$toolchain" -vV
Check-Exit 'rustc version'
$rustInfo
if ($rustInfo -notcontains "host: $target") { throw "Rust host is not native $target" }

# Locate the preinstalled compiler and SDK. Avoid assumptions about VS version or edition.
$programFilesX86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
if (-not $programFilesX86) { throw 'ProgramFiles(x86) is unavailable' }
$vswhere = Join-Path $programFilesX86 'Microsoft Visual Studio/Installer/vswhere.exe'
if (!(Test-Path -LiteralPath $vswhere)) { throw 'Preinstalled vswhere.exe is missing' }
$vs = & $vswhere -latest -products '*' -requires $component -property installationPath
Check-Exit 'vswhere'
if (-not $vs) { throw "Runner is missing preinstalled MSVC component $component" }
$vcvars = Join-Path $vs 'VC/Auxiliary/Build/vcvarsall.bat'
if (!(Test-Path -LiteralPath $vcvars)) { throw 'Preinstalled vcvarsall.bat is missing' }

# Cargo must use the same local CRT and static-link flag as build-all.sh.
# Encoded flags preserve paths with spaces. Build only in this checkout's ignored target folder.
$env:CARGO_TARGET_DIR = Join-Path $root "target/windows-release-$Architecture"
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-C', 'target-feature=+crt-static',
    "--remap-path-prefix=$root=/rattlekit",
    "--remap-path-prefix=$cargoHome=/cargo",
    "--remap-path-prefix=$HOME=/home"
) -join [char]31

# vcvarsall modifies the environment of cmd.exe. Keep tool discovery, validation,
# and Cargo in that same process. Explicitly set the MSVC linker, not Git's link.exe.
$linkerVariable = 'CARGO_TARGET_' + $target.Replace('-', '_').ToUpperInvariant() + '_LINKER'
$batch = @"
@echo off
call "$vcvars" $vcArch
if errorlevel 1 exit /b 1
if /I not "%VSCMD_ARG_TGT_ARCH%"=="$Architecture" (
  echo Unexpected MSVC target architecture: %VSCMD_ARG_TGT_ARCH%
  exit /b 1
)
if not defined VCToolsInstallDir exit /b 1
if not defined WindowsSdkDir exit /b 1
if not defined WindowsSDKVersion exit /b 1
if not defined UniversalCRTSdkDir exit /b 1
if not defined UCRTVersion exit /b 1
if not exist "%VCToolsInstallDir%lib\$Architecture\libcmt.lib" (
  echo Missing preinstalled native MSVC static CRT.
  exit /b 1
)
if not exist "%WindowsSdkDir%Lib\%WindowsSDKVersion%um\$Architecture\kernel32.lib" (
  echo Missing preinstalled native Windows SDK import libraries.
  exit /b 1
)
if not exist "%UniversalCRTSdkDir%Lib\%UCRTVersion%\ucrt\$Architecture\libucrt.lib" (
  echo Missing preinstalled native static UCRT libraries.
  exit /b 1
)
set "$linkerVariable=%VCToolsInstallDir%bin\Host$Architecture\$Architecture\link.exe"
if not exist "%$linkerVariable%" (
  echo Missing preinstalled native MSVC linker.
  exit /b 1
)
where cl.exe
if errorlevel 1 exit /b 1
where link.exe
if errorlevel 1 exit /b 1
rustup run $toolchain cargo test --locked --workspace --target $target
if errorlevel 1 exit /b 1
rustup run $toolchain cargo build --locked --release --target $target -p rattle-lint -p rattle-ls
if errorlevel 1 exit /b 1
"@
$batchPath = Join-Path ([System.IO.Path]::GetTempPath()) ("rattlekit-native-" + [Guid]::NewGuid().ToString('N') + '.cmd')
try {
    Set-Content -LiteralPath $batchPath -Value $batch -Encoding ascii
    & cmd.exe /d /c "call `"$batchPath`""
    Check-Exit 'Native MSVC build and tests'
} finally {
    Remove-Item -LiteralPath $batchPath -Force -ErrorAction SilentlyContinue
}
$bin = Join-Path $env:CARGO_TARGET_DIR "$target/release"
foreach ($program in 'rattle-lint.exe', 'rattle-ls.exe') {
    if (!(Test-Path -LiteralPath (Join-Path $bin $program))) { throw "Missing built $program" }
}
Write-Host "Native $target release binaries built: $bin"
