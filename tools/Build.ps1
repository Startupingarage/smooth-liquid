# Windows x64. No installation, signing, publication or elevation.
[CmdletBinding()]
param(
    [switch]$Offline,
    [switch]$StandaloneGnu,
    [string]$RustyFilesBundle,
    [ValidateRange(1,64)][int]$Jobs = 3,
    [string]$Destination = (Join-Path $PSScriptRoot '..\dist')
)
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$destination = [IO.Path]::GetFullPath($Destination)
$previous = @{}
foreach ($key in 'WINDRES','SMOOTH_WINDRES_REAL','CARGO_ENCODED_RUSTFLAGS','SMOOTH_RF_PAYLOAD') {
    $previous[$key] = [Environment]::GetEnvironmentVariable($key,'Process')
}

if ($RustyFilesBundle) {
    $RustyFilesBundle = (Get-Item -LiteralPath $RustyFilesBundle).FullName
    foreach ($name in 'manager.txt','rustyfiles.deflate') {
        if (!(Test-Path -LiteralPath (Join-Path $RustyFilesBundle $name) -PathType Leaf)) { throw 'Prepare the Liquid manager bundle first.' }
    }
}
& (Join-Path $PSScriptRoot 'Prepare-Modules.ps1') -Offline:$Offline -CustomRustyFiles:([bool]$RustyFilesBundle)
Push-Location -LiteralPath $root
try {
    $env:SMOOTH_RF_PAYLOAD = if ($RustyFilesBundle) { $RustyFilesBundle } else { $null }
    $target = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $root 'target' }
    $toolchain = & rustc -Vv
    if ($LASTEXITCODE -ne 0 -or !($toolchain -match '^host: x86_64-pc-windows-(gnu|msvc)$')) {
        throw 'Use an x64 Windows Rust toolchain.'
    }
    # Avoid recording local user folders in panic locations and wall time in the PE header.
    # Respect callers who supply their own Rust compiler options.
    if (!$env:RUSTFLAGS -and !$env:CARGO_ENCODED_RUSTFLAGS) {
        $cargoHome = if ($env:CARGO_HOME) { [IO.Path]::GetFullPath($env:CARGO_HOME) } else { Join-Path $HOME '.cargo' }
        $link = if ($toolchain -match '^host: x86_64-pc-windows-gnu$') { '-Wl,--no-insert-timestamp' } else { '/Brepro' }
        $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargoHome=/cargo","--remap-path-prefix=$root=/smooth-liquid","-Clink-arg=$link") -join [char]31
    }
    if ($StandaloneGnu) {
        # The standalone GNU toolchain can have windres but no C preprocessor.
        if (!($toolchain -match '^host: x86_64-pc-windows-gnu$')) { throw 'StandaloneGnu requires the GNU target.' }
        $env:SMOOTH_WINDRES_REAL = (Get-Command windres.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
        [IO.Directory]::CreateDirectory($target) | Out-Null
        $env:WINDRES = Join-Path $target 'smooth-windres.exe'
        & rustc --edition 2021 -O -C strip=symbols (Join-Path $PSScriptRoot 'smooth-windres.rs') -o $env:WINDRES
        if ($LASTEXITCODE -ne 0) { throw 'Resource helper failed.' }
    }
    # Build the fallback rexplorer from source with the Liquid compositor.
    $managerTarget = Join-Path $target 'manager'
    $managerManifest = Join-Path $root 'modules\rexplorer\Cargo.toml'
    $managerFlags = @('--manifest-path',$managerManifest,'--locked','--release','-p','rexplorer','--bin','rexplorer','-j',$Jobs,'--target-dir',$managerTarget)
    if ($Offline) { $managerFlags += '--offline' }
    & cargo build @managerFlags
    if ($LASTEXITCODE -ne 0) { throw 'rexplorer build failed.' }
    $manager = Get-Item -LiteralPath (Join-Path $managerTarget 'release\rexplorer.exe')
    if ($manager.VersionInfo.FileDescription -ne 'rexplorer for Smooth Liquid') { throw 'Missing Liquid module resources.' }
    $included = Join-Path $root 'bundled\rexplorer\rexplorer.exe'
    if (!(Test-Path -LiteralPath $included -PathType Leaf) -or
        (Get-FileHash -LiteralPath $included).Hash -ne (Get-FileHash -LiteralPath $manager.FullName).Hash) {
        Copy-Item -LiteralPath $manager.FullName -Destination $included -Force
    }
    $flags = @('--locked','--release','-p','smooth-shell','--bin','smooth','-j',$Jobs,'--target-dir',$target)
    if ($Offline) { $flags += '--offline' }
    & cargo build @flags
    if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
    $program = Get-Item -LiteralPath (Join-Path $target 'release\smooth.exe')
    if ($program.VersionInfo.ProductName -ne 'Smooth Liquid') { throw 'Windows resources missing.' }
    if ($program.Length -gt 64MB) { throw 'Setup exceeds the download limit of installed Liquid versions.' }
    $version = & $program.FullName --version | Out-String
    if ($LASTEXITCODE -ne 0 -or $version.Trim() -ne "Smooth Liquid $($program.VersionInfo.ProductVersion)") {
        throw 'Startup or version check failed.'
    }
    [IO.Directory]::CreateDirectory($destination) | Out-Null
    $setup = Join-Path $destination 'Smooth-Liquid-Setup.exe'
    Copy-Item -LiteralPath $program.FullName -Destination $setup -ErrorAction Stop
    $digest = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText((Join-Path $destination 'SHA256SUMS.txt'), "$digest  Smooth-Liquid-Setup.exe" + [char]10, [Text.Encoding]::ASCII)
    Write-Output "$($version.Trim()) $setup $digest"
} finally {
    foreach ($key in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($key,$previous[$key],'Process')
    }
    Pop-Location
}
