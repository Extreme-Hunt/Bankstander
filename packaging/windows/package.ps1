<#
.SYNOPSIS
  Build and package Bankstander for Windows (x64).

.DESCRIPTION
  After ReasonCraft's packaging/windows/package.ps1, cut down (no signing, one architecture).
  Writes, in $env:DIST (default: dist\release):
    bankstander-<version>-windows-x64.msi            installer, per user (no admin rights), into
                                                     %LOCALAPPDATA%\Programs\Bankstander, with a
                                                     Start menu shortcut; a newer one (or a
                                                     rebuild) replaces it
    bankstander-<version>-windows-x64-portable.zip   bankstander.exe, README, notices

  The exe is built with the GNU toolchain (README, "Desktop > Windows"): it links the MinGW-w64
  runtime statically, so it needs nothing installed. -SkipBuild packages the exe already in
  target\release.

  Needs: the build's own setup (README), and WiX 5:
    dotnet tool install --global wix --version 5.0.2

.EXAMPLE
  pwsh packaging/windows/package.ps1
#>
param([switch] $SkipBuild)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path

function Invoke-Native([string] $What, [scriptblock] $Block) {
  Write-Output "==> $What"
  & $Block
  if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE" }
}

# The version lives in one place: [workspace.package] version in the root Cargo.toml.
$Version = $null
$inPkg = $false
foreach ($line in Get-Content (Join-Path $Root 'Cargo.toml')) {
  if ($line -match '^\s*\[') { $inPkg = ($line.Trim() -eq '[workspace.package]'); continue }
  if ($inPkg -and $line -match '^\s*version\s*=\s*"([^"]+)"') { $Version = $Matches[1]; break }
}
if (-not $Version) { throw 'could not read [workspace.package] version from Cargo.toml' }
# An MSI version is numeric, at most 255.255.65535.
$MsiVersion = ($Version -split '-')[0]
if ($MsiVersion -notmatch '^(\d+)\.(\d+)\.(\d+)$' -or [long]$Matches[1] -gt 255 -or [long]$Matches[2] -gt 255 -or [long]$Matches[3] -gt 65535) {
  throw "Version '$Version' does not fit an MSI version."
}

$Dist = if ($env:DIST) { $env:DIST } else { Join-Path $Root 'dist\release' }
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
$Dist = (Resolve-Path $Dist).Path
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }

Write-Output "Bankstander $Version for Windows x64"
Push-Location $Root
try {
  if (-not $SkipBuild) {
    Invoke-Native 'cargo build --release' { cargo build --release --locked -p bankstander }
  }
  $Exe = Join-Path $TargetDir 'release\bankstander.exe'
  if (-not (Test-Path -LiteralPath $Exe)) { throw "No $Exe; build first (without -SkipBuild)." }
  $host_ = (rustc -vV | Select-String '^host: ').ToString()
  if ($host_ -notmatch 'x86_64-pc-windows-gnu') { Write-Warning "rustc's $host_; the release exe is built with the GNU host." }

  # ---- MSI --------------------------------------------------------------------------------------
  $Msi = Join-Path $Dist "bankstander-$Version-windows-x64.msi"
  Invoke-Native 'wix build' {
    wix build (Join-Path $PSScriptRoot 'bankstander.wxs') -arch x64 `
      -d "Version=$MsiVersion" -d "ExePath=$Exe" `
      -d "IconPath=$(Join-Path $Root 'crates\bankstander\assets\icon\bankstander.ico')" `
      -d "NoticesPath=$(Join-Path $Root 'THIRD-PARTY-NOTICES.txt')" `
      -d "LicensePath=$(Join-Path $Root 'LICENSE')" `
      -o $Msi
  }
  # wix writes its debug symbols (.wixpdb) beside the MSI; they are not part of a release.
  Remove-Item -Force -ErrorAction SilentlyContinue ([IO.Path]::ChangeExtension($Msi, '.wixpdb'))

  # ---- portable zip -----------------------------------------------------------------------------
  $Name = "bankstander-$Version-windows-x64-portable"
  $Portable = Join-Path $TargetDir "windows-package\$Name"
  Remove-Item -Recurse -Force $Portable -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force -Path $Portable | Out-Null
  Copy-Item $Exe, (Join-Path $Root 'README.md'), (Join-Path $Root 'THIRD-PARTY-NOTICES.txt') $Portable
  Copy-Item (Join-Path $Root 'LICENSE') (Join-Path $Portable 'LICENSE.txt')
  $Zip = Join-Path $Dist "$Name.zip"
  Remove-Item -Force $Zip -ErrorAction SilentlyContinue
  Compress-Archive -Path $Portable -DestinationPath $Zip
  Get-Item $Msi, $Zip | Format-Table Name, Length
} finally {
  Pop-Location
}
