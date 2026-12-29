# Compile the Liquid integration against the pinned MIT source. Use a dedicated checkout.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Source,
    [Parameter(Mandatory)][string]$Destination,
    [ValidateRange(1,64)][int]$Jobs = 3,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$revision = '2b7940947639e814be8354182bf47145d4df56d2'
$src = (Get-Item -LiteralPath $Source).FullName
$out = [IO.Path]::GetFullPath($Destination)
$patch = Join-Path $PSScriptRoot 'style.patch'
$module = Join-Path $PSScriptRoot 'liquid_style.rs'
$hook = Join-Path $src 'crates\rf-app\src\liquid_style.rs'
$target = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $src 'target' }
Push-Location -LiteralPath $src
try {
    $id = & git rev-parse HEAD
    if ($LASTEXITCODE -or $id -ne $revision) { throw 'Expected RustyFiles v1.3.4. Use a separate source directory.' }
    $status = @(& git status --porcelain --untracked-files=all)
    if ($LASTEXITCODE) { throw 'Failed to inspect source directory' }
    if (!$status.Count) {
        & git apply --check -- $patch
        if ($LASTEXITCODE) { throw 'RustyFiles source does not match the Liquid patch.' }
        & git apply -- $patch
        if ($LASTEXITCODE) { throw 'Cannot prepare RustyFiles source' }
        Copy-Item -LiteralPath $module -Destination $hook
    } else {
        $other = @($status | Where-Object { $_ -notin @(' M crates/rf-app/src/fluent_menu.rs',' M crates/rf-app/src/glass_watch.rs',' M crates/rf-app/src/hover_tip.rs',' M crates/rf-app/src/lib.rs',' M crates/rf-app/src/look/app.rs',' M crates/rf-app/src/properties_view.rs',' M crates/rf-app/src/theme.rs',' M crates/rf-app/src/workspace.rs',' M crates/rf-glass/src/engine.rs',' M crates/rf-glass/src/glass.hlsl',' M crates/rf-glass/src/gpu.rs',' M crates/rf-glass/src/lib.rs',' M crates/rf-glass/src/look_tests.rs',' M crates/rf-glass/src/tests.rs','?? crates/rf-app/src/liquid_style.rs') })
        if ($other.Count -or !(Test-Path -LiteralPath $hook)) { throw 'Use a clean, dedicated RustyFiles checkout.' }
        $diff = & git -c diff.suppressBlankEmpty=true diff --no-color --no-ext-diff -- crates/rf-app/src/fluent_menu.rs crates/rf-app/src/glass_watch.rs crates/rf-app/src/hover_tip.rs crates/rf-app/src/lib.rs crates/rf-app/src/look/app.rs crates/rf-app/src/properties_view.rs crates/rf-app/src/theme.rs crates/rf-app/src/workspace.rs crates/rf-glass/src/engine.rs crates/rf-glass/src/glass.hlsl crates/rf-glass/src/gpu.rs crates/rf-glass/src/lib.rs crates/rf-glass/src/look_tests.rs crates/rf-glass/src/tests.rs
        if ($LASTEXITCODE -or ($diff -join [char]10) -cne ((Get-Content -LiteralPath $patch -Encoding UTF8) -join [char]10) -or
            (Get-FileHash -LiteralPath $hook).Hash -ne (Get-FileHash -LiteralPath $module).Hash) {
            throw 'Unexpected changes in RustyFiles sources. Use a clean checkout.'
        }
    }
    $flags = @('build','--locked','-p','rf-app','--bin','rustyfiles','--release','--jobs',$Jobs,'--target-dir',$target)
    # Match the size-optimized module shipped since 0.5.10. Older versions
    # will reject an installer over 64 MiB before checking its contents.
    $flags += @("--config=profile.release.opt-level='s'","--config=profile.release.lto='off'",'--config=profile.release.codegen-units=8')
    if ($Offline) { $flags += '--offline' }
    & cargo @flags
    if ($LASTEXITCODE) { throw 'RustyFiles build failed' }
    $binary = Get-Item -LiteralPath (Join-Path $target 'release\rustyfiles.exe')
    if ($binary.Length -gt 160MB -or $binary.Length -lt 10MB) { throw 'Unexpected rustyfiles.exe size' }
    $digest = (Get-FileHash -LiteralPath $binary.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.Directory]::CreateDirectory($out) | Out-Null
    $raw = $binary.OpenRead()
    try {
        $stream = [IO.File]::Create((Join-Path $out 'rustyfiles.deflate'))
        try {
            $encoder = [IO.Compression.DeflateStream]::new($stream, [IO.Compression.CompressionLevel]::Optimal, $true)
            try { $raw.CopyTo($encoder) } finally { $encoder.Dispose() }
        } finally { $stream.Dispose() }
    } finally { $raw.Dispose() }
    [IO.File]::WriteAllText((Join-Path $out 'manager.txt'), "$revision $digest $($binary.Length)", [Text.Encoding]::ASCII)
    Write-Output "RustyFiles $digest in $out"
} finally {
    Pop-Location
}
