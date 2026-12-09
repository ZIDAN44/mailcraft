<#
.SYNOPSIS
  Build, sign and package MailCraft for Windows.

.DESCRIPTION
  Produces, in $env:DIST (default: dist/release):
    mailcraft-<version>-windows-<arch>.msi            per-machine installer (WiX v5)
    mailcraft-<version>-windows-<arch>-portable.zip   mailcraft.exe + mailcraft-cli.exe + portable.txt

  The binaries link the C runtime statically (+crt-static), so neither the MSI nor the portable
  zip needs the Visual C++ redistributable. Signing is delegated to sign.ps1 (skipped with a
  warning when no signing secrets are set).

  Needs: Rust (MSVC toolchain + the target), the Windows SDK (rc.exe, signtool.exe),
  and WiX v5: dotnet tool install --global wix --version 5.0.2

.EXAMPLE
  pwsh packaging/windows/package.ps1 -Arch x64
  pwsh packaging/windows/package.ps1 -Arch x86 -SkipBuild
  pwsh packaging/windows/package.ps1 -Arch arm64     # cross-compiled; needs the MSVC ARM64 build tools
#>
param(
  [ValidateSet('x64', 'x86', 'arm64')] [string] $Arch = 'x64',
  [switch] $SkipBuild
)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path

function Invoke-Native([string] $What, [scriptblock] $Block) {
  Write-Output "==> $What"
  & $Block
  if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE" }
}

# The version lives in one place: [workspace.package] version in the root Cargo.toml.
$Version = $env:MAILCRAFT_VERSION
if (-not $Version) {
  $inPkg = $false
  foreach ($line in Get-Content -LiteralPath (Join-Path $Root 'Cargo.toml')) {
    if ($line -match '^\s*\[') { $inPkg = ($line.Trim() -eq '[workspace.package]'); continue }
    if ($inPkg -and $line -match '^\s*version\s*=\s*"([^"]+)"') { $Version = $Matches[1]; break }
  }
}
if (-not $Version) { throw 'could not read [workspace.package] version from Cargo.toml' }
# MSI ProductVersion is numeric (major.minor.build); pre-release tags are dropped there.
$MsiVersion = ($Version -split '-')[0]

$Target = switch ($Arch) { 'x64' { 'x86_64-pc-windows-msvc' } 'x86' { 'i686-pc-windows-msvc' } 'arm64' { 'aarch64-pc-windows-msvc' } }
# The DLL other programs load to send files with MailCraft (crates/mapi, the MSI's alone), for 32-
# and 64-bit ones. On ARM64 too the 64-bit one is x64: Office there is ARM64EC, which loads x64
# DLLs and no ARM64 ones.
$Mapi = [ordered]@{ mapi32 = 'i686-pc-windows-msvc' }
if ($Arch -ne 'x86') { $Mapi['mapi64'] = 'x86_64-pc-windows-msvc' }
$Dist = if ($env:DIST) { $env:DIST } else { Join-Path $Root 'dist\release' }
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
New-Item -ItemType Directory -Force -Path $Dist | Out-Null

# Shown by `mailcraft --version`. The shared release workflow sets BUILD_SHA and BUILD_DATE.
if (-not $env:MAILCRAFT_BUILD_SHA) { $env:MAILCRAFT_BUILD_SHA = if ($env:BUILD_SHA) { $env:BUILD_SHA } else { (git -C $Root rev-parse HEAD 2>$null) } }
if (-not $env:MAILCRAFT_BUILD_DATE) { $env:MAILCRAFT_BUILD_DATE = if ($env:BUILD_DATE) { $env:BUILD_DATE } else { (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd') } }

Write-Output "MailCraft $Version for Windows $Arch ($Target)"

if (-not $SkipBuild) {
  # Static CRT: no VC++ redistributable needed. Scoped to the target so host build scripts and
  # proc-macros are unaffected.
  foreach ($t in @($Target) + @($Mapi.Values)) {
    $flagVar = 'CARGO_TARGET_' + ($t.ToUpper() -replace '-', '_') + '_RUSTFLAGS'
    [Environment]::SetEnvironmentVariable($flagVar, '-C target-feature=+crt-static')
  }
  # Fail the build (rather than warn) if the icon/VERSIONINFO can't be embedded.
  $env:MAILCRAFT_REQUIRE_WINRES = '1'
  Invoke-Native "cargo build ($Target)" { cargo build --release --locked -p mailcraft -p mailcraft-cli --target $Target }
  foreach ($t in $Mapi.Values) {
    if (Get-Command rustup -ErrorAction SilentlyContinue) { Invoke-Native "rustup target add $t" { rustup target add $t } }
    Invoke-Native "cargo build mailcraft-mapi ($t)" { cargo build --release --locked -p mailcraft-mapi --target $t }
  }
}

$Bin = Join-Path $TargetDir "$Target\release"

# Check both binaries' PE headers before packaging. Machine (COFF header) must match -Arch, so an
# x64 build can never ship labelled arm64. Subsystem (optional header): 2 = Windows GUI, 3 = console.
# The app must be GUI (no console window opens with it); the CLI must stay console so its output
# reaches the terminal.
function Get-PeHeader([string] $Path) {
  $bytes = [System.IO.File]::ReadAllBytes($Path)
  $pe = [BitConverter]::ToInt32($bytes, 0x3C)
  return @{ Machine = [BitConverter]::ToUInt16($bytes, $pe + 4); Subsystem = [BitConverter]::ToUInt16($bytes, $pe + 0x5C) }
}
$Machine = switch ($Arch) { 'x64' { 0x8664 } 'x86' { 0x14C } 'arm64' { 0xAA64 } }
foreach ($check in @(@('mailcraft.exe', 2), @('mailcraft-cli.exe', 3))) {
  $h = Get-PeHeader (Join-Path $Bin $check[0])
  if ($h.Machine -ne $Machine) { throw "$($check[0]) is for machine 0x$('{0:X}' -f $h.Machine), expected 0x$('{0:X}' -f $Machine) ($Arch)" }
  if ($h.Subsystem -ne $check[1]) { throw "$($check[0]) has PE subsystem $($h.Subsystem), expected $($check[1])" }
  Write-Output "ok $($check[0]): $Arch, PE subsystem $($h.Subsystem)"
}

# The Start menu shortcut names no MSI icon, so it shows the one embedded in mailcraft.exe.
# -SkipBuild takes whatever binary is already there, which may come from a build without
# MAILCRAFT_REQUIRE_WINRES=1 whose resource compilation failed: refuse an exe with no icon rather
# than ship a shortcut with a generic one. ExtractIconEx with index -1 counts them.
Add-Type -Namespace MailCraft -Name Shell -MemberDefinition '[DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern uint ExtractIconEx(string file, int index, IntPtr[] large, IntPtr[] small, uint icons);'
$Icons = [MailCraft.Shell]::ExtractIconEx((Join-Path $Bin 'mailcraft.exe'), -1, $null, $null, 0)
if ($Icons -eq 0) { throw 'mailcraft.exe has no embedded icon: rebuild it with MAILCRAFT_REQUIRE_WINRES=1 (omit -SkipBuild)' }
Write-Output "ok mailcraft.exe: $Icons embedded icon group(s)"
$Stage = Join-Path $TargetDir "windows-package\$Arch"
Remove-Item -LiteralPath $Stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
Copy-Item (Join-Path $Bin 'mailcraft.exe'), (Join-Path $Bin 'mailcraft-cli.exe') $Stage

foreach ($kind in $Mapi.Keys) {
  $dll = Join-Path $TargetDir "$($Mapi[$kind])\release\mailcraft_mapi.dll"
  $h = Get-PeHeader $dll
  $want = if ($kind -eq 'mapi32') { 0x14C } else { 0x8664 }
  if ($h.Machine -ne $want) { throw "$dll is for machine 0x$('{0:X}' -f $h.Machine), expected 0x$('{0:X}' -f $want)" }
  New-Item -ItemType Directory -Force -Path (Join-Path $Stage $kind) | Out-Null
  Copy-Item $dll (Join-Path $Stage $kind)
}
$Dlls = @($Mapi.Keys | ForEach-Object { Join-Path $Stage "$_\mailcraft_mapi.dll" })

& (Join-Path $PSScriptRoot 'sign.ps1') (Join-Path $Stage 'mailcraft.exe') (Join-Path $Stage 'mailcraft-cli.exe') @Dlls

# ---- MSI ---------------------------------------------------------------------------------------
$Msi = Join-Path $Dist "mailcraft-$Version-windows-$Arch.msi"
Invoke-Native 'wix build' {
  wix build (Join-Path $PSScriptRoot 'mailcraft.wxs') (Join-Path $PSScriptRoot 'setup-ui.wxs') -arch $Arch `
    -d "Version=$MsiVersion" -d "DisplayVersion=$Version" -d "BinDir=$Stage" -d "IconPath=$(Join-Path $Root 'assets\app-icon\mailcraft.ico')" `
    -o $Msi
}
# wix writes its debug symbols (.wixpdb) next to the MSI; keep them out of the release assets.
Remove-Item -LiteralPath ([IO.Path]::ChangeExtension($Msi, '.wixpdb')) -Force -ErrorAction SilentlyContinue
& (Join-Path $PSScriptRoot 'sign.ps1') $Msi

# ---- portable zip ------------------------------------------------------------------------------
$Portable = Join-Path $TargetDir "windows-package\mailcraft-$Version-windows-$Arch-portable"
Remove-Item -LiteralPath $Portable -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $Portable | Out-Null
Copy-Item (Join-Path $Stage '*.exe') $Portable
foreach ($f in 'README.md', 'LICENSE', 'LICENSE-MIT', 'LICENSE-APACHE', 'ATTRIBUTION.md') {
  $p = Join-Path $Root $f
  if (Test-Path $p) { Copy-Item $p $Portable }
}
# portable.txt beside mailcraft.exe switches on portable mode: everything goes to MailCraftData\ next
# to the exe, passwords stay in memory (issue #4; see apps/mailcraft/src/startup/portable.rs).
Copy-Item (Join-Path $PSScriptRoot 'portable.txt') $Portable
$Zip = Join-Path $Dist "mailcraft-$Version-windows-$Arch-portable.zip"
Remove-Item -LiteralPath $Zip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path $Portable -DestinationPath $Zip

# Smoke-test the CLI when this machine can run it. An ARM64 build made on an x64 runner can't run
# here.
$HostArch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
if ($Arch -ne 'arm64' -or $HostArch -eq 'arm64') {
  Invoke-Native 'mailcraft-cli --version' { & (Join-Path $Stage 'mailcraft-cli.exe') --version }
} else {
  Write-Output "skipping mailcraft-cli --version: an $Arch build doesn't run on this $HostArch machine"
}
Get-Item $Msi, $Zip | Format-Table Name, Length
