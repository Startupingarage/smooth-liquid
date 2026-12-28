# Windows x64. Only the pinned portable file manager is embedded. The
# upstream installer, updater and shell integrations are never installed.
[CmdletBinding()]
param([switch]$Offline, [string]$Archive)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$base = Join-Path (Split-Path -Parent $PSScriptRoot) 'bundled\rustyfiles'
$package = 'df9e23ec6139bce9f3d00a5c3ec3bb52beb0b404459f56f264f1d1ea6ea5076e'
$digest = 'd9245089d7bd792e18105644f33e765b4066933cc46bef78004b845292a06cd4'
$asset = 'https://github.com/gelenmedya/rustyfiles/releases/download/v1.3.4/rustyfiles-win-Portable.zip'
$target = Join-Path $base 'rustyfiles.deflate'
$license = Join-Path $base 'LICENSE.txt'
if (!$Archive) {
    $Archive = Join-Path $base 'rustyfiles-win-Portable.zip'
    if (!(Test-Path -LiteralPath $Archive -PathType Leaf)) {
        if ($Offline) { throw 'Missing RustyFiles archive. Run tools\Prepare-Modules.ps1 once online.' }
        $tmp = Join-Path $base ([IO.Path]::GetRandomFileName())
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $asset -OutFile $tmp -TimeoutSec 240
            if ((Get-FileHash -LiteralPath $tmp).Hash -ne $package) { throw 'RustyFiles archive checksum mismatch' }
            [IO.File]::Move($tmp, $Archive)
        } finally {
            if (Test-Path -LiteralPath $tmp -PathType Leaf) { Remove-Item -LiteralPath $tmp -Force }
        }
    }
}
if ((Get-FileHash -LiteralPath $Archive).Hash -ne $package) { throw 'Expected rustyfiles-win-Portable.zip from v1.3.4' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Archive).Path)
$ready = Join-Path $base ([IO.Path]::GetRandomFileName())
try {
    foreach ($entry in @('current/rustyfiles.exe', 'current/LICENSE')) {
        $app = $zip.GetEntry($entry)
        $binary = $entry -like '*.exe'
        $expected = if ($binary) { $digest } else { (Get-FileHash -LiteralPath $license).Hash }
        if (!$app -or ($binary -and $app.Length -ne 98704384)) { throw "Unexpected RustyFiles entry $entry" }
        $stream = $app.Open()
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            if (([BitConverter]::ToString($sha.ComputeHash($stream)) -replace '-','') -ne $expected) { throw "Unexpected $entry" }
        } finally { $stream.Dispose(); $sha.Dispose() }
    }
    $stream = $zip.GetEntry('current/rustyfiles.exe').Open()
    try {
        $packed = [IO.File]::Create($ready)
        try {
            $encoder = [IO.Compression.DeflateStream]::new($packed, [IO.Compression.CompressionLevel]::Optimal, $true)
            try { $stream.CopyTo($encoder) } finally { $encoder.Dispose() }
        } finally { $packed.Dispose() }
    } finally { $stream.Dispose() }
    if ((Get-Item -LiteralPath $ready).Length -gt 48MB) { throw 'Compressed payload exceeds the updater budget' }
    if (!(Test-Path -LiteralPath $target)) {
        [IO.File]::Move($ready, $target)
    } elseif ((Get-FileHash -LiteralPath $ready).Hash -ne (Get-FileHash -LiteralPath $target).Hash) {
        [IO.File]::Replace($ready, $target, [NullString]::Value)
    }
} finally {
    $zip.Dispose()
    if (Test-Path -LiteralPath $ready -PathType Leaf) { Remove-Item -LiteralPath $ready -Force }
}
