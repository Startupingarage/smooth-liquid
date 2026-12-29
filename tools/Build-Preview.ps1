# Smooth Liquid. Modified by Startupingarage on 2026-12-30. See CHANGES.md.
# Encode both README alternatives from the same 16-second offline tour.
[CmdletBinding()]
param(
    [string] $Directory = (Join-Path $PSScriptRoot '..\dist\tour')
)
$ErrorActionPreference = 'Stop'
$movie = (Get-Item -LiteralPath (Join-Path $Directory 'smooth-liquid.mp4')).FullName
$poster = (Get-Item -LiteralPath (Join-Path $Directory 'frame-start.png')).FullName
$motion = Join-Path $Directory 'smooth-liquid.webp'
$still = Join-Path $Directory 'smooth-liquid-still.webp'
foreach ($file in $motion, $still) {
    if (Test-Path -LiteralPath $file) { throw "Output already exists: $file" }
}

$opts = @('-hide_banner', '-loglevel', 'error', '-nostdin', '-n', '-filter_threads', '1')
& ffmpeg.exe @opts -i $movie -an -vf 'fps=15,scale=1024:576:flags=lanczos:in_color_matrix=bt709:out_color_matrix=bt601,format=yuv420p' -c:v libwebp_anim -quality 76 -compression_level 5 -loop 0 $motion
if ($LASTEXITCODE) { throw "Animation encoding failed ($LASTEXITCODE)" }
& ffmpeg.exe @opts -i $poster -frames:v 1 -vf 'scale=1440:810:flags=lanczos' -c:v libwebp -quality 90 -compression_level 6 $still
if ($LASTEXITCODE) { throw "Still encoding failed ($LASTEXITCODE)" }
Get-Item -LiteralPath $motion, $still
