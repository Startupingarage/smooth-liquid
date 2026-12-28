# Windows x64 dependencies for building Smooth Liquid. They are embedded in
# the release EXE. The installed application does not contact these endpoints.
[CmdletBinding()]
param([switch]$Offline, [switch]$CustomRustyFiles)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$base = Join-Path (Split-Path -Parent $PSScriptRoot) 'bundled'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$packages = @(
    @{
        Name = 'fd'
        Asset = 'https://github.com/sharkdp/fd/releases/download/v10.5.2/fd-v10.5.2-x86_64-pc-windows-msvc.zip'
        Package = '7edac75ef96b7e9a01ebb251a21ee86ea365a09adcfb865f1ec3346a906153b6'
        Sha = '2fe8ed92c57e0d1b3a84b66cf69ec8fac15330d0012147a64b4be521bbddfa83'
    }
    @{
        Name = 'dust'
        Asset = 'https://github.com/bootandy/dust/releases/download/v1.2.8/dust-v1.2.8-x86_64-pc-windows-gnu.zip'
        Package = 'd45f24d6a79cfdad4e6acfd73482932c3660c468b70d72fc23fc4447498e250d'
        Sha = 'e2e5f2be765d11245e0422a9ff9b6d7c7fb0ddf16ad28426142f1ac3f054e923'
    }
)

function Assert-ModuleDigest([string]$Path, [string]$Expected) {
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Expected) {
        throw "SHA-256 mismatch for $Path"
    }
}

foreach ($p in $packages) {
    $dir = Join-Path $base $p.Name
    $exe = Join-Path $dir ($p.Name + '.exe')
    if ((Test-Path -LiteralPath $exe -PathType Leaf) -and (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -eq $p.Sha) {
        continue
    }
    if ($Offline) { throw "Missing or incompatible $exe. Run tools\Prepare-Modules.ps1 once with access to GitHub." }
    [IO.Directory]::CreateDirectory($dir) | Out-Null
    $scratch = Join-Path $dir ([IO.Path]::GetRandomFileName())
    $ready = $scratch + '.verified'
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $p.Asset -OutFile $scratch -TimeoutSec 120
        Assert-ModuleDigest $scratch $p.Package
        $archive = [IO.Compression.ZipFile]::OpenRead($scratch)
        try {
            $entries = @($archive.Entries | Where-Object { $_.Name -ceq ($p.Name + '.exe') })
            if ($entries.Count -ne 1 -or $entries[0].Length -gt 32MB) { throw "Unexpected archive for $($p.Name)" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0], $ready, $false)
        } finally { $archive.Dispose() }
        Assert-ModuleDigest $ready $p.Sha
        if (Test-Path -LiteralPath $exe) {
            [IO.File]::Replace($ready, $exe, [NullString]::Value)
        } else {
            [IO.File]::Move($ready, $exe)
        }
    } finally {
        foreach ($temporary in $scratch,$ready) {
            if (Test-Path -LiteralPath $temporary -PathType Leaf) { Remove-Item -LiteralPath $temporary -Force }
        }
    }
    Assert-ModuleDigest $exe $p.Sha
}

# Older Liquid versions accept updates up to 64 MiB. Compress verified
# helpers for distribution. Installed copies are still verified as raw EXEs.
foreach ($p in $packages) {
    $dir = Join-Path $base $p.Name
    $exe = Join-Path $dir ($p.Name + '.exe')
    Assert-ModuleDigest $exe $p.Sha
    $dest = Join-Path $dir ($p.Name + '.deflate')
    $raw = [IO.File]::OpenRead($exe)
    $packed = [IO.MemoryStream]::new()
    try {
        $encoder = [IO.Compression.DeflateStream]::new($packed, [IO.Compression.CompressionLevel]::Optimal, $true)
        try { $raw.CopyTo($encoder) } finally { $encoder.Dispose() }
        $packed.Position = 0
        if (!(Test-Path -LiteralPath $dest) -or (Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -InputStream $packed).Hash) {
            [IO.File]::WriteAllBytes($dest, $packed.ToArray())
        }
    } finally { $raw.Dispose(); $packed.Dispose() }
}

if (!$CustomRustyFiles) {
    & (Join-Path $PSScriptRoot 'Prepare-RustyFiles.ps1') -Offline:$Offline
}
