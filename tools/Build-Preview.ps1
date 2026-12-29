# Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
# Recut the rendered tour at 15 fps. No screen recording or external assets.
[CmdletBinding()]
param(
    [string] $Directory = (Join-Path $PSScriptRoot '..\dist\tour')
)
$ErrorActionPreference = 'Stop'
$movie = (Get-Item -LiteralPath (Join-Path $Directory 'Smooth-Liquid.mp4')).FullName
$poster = (Get-Item -LiteralPath (Join-Path $Directory 'cover.png')).FullName
$output = Join-Path $Directory 'tour.webp'
if (Test-Path -LiteralPath $output) { throw "Output already exists: $output" }
$frames = 15
$blend = 3
function Format-Seconds([double] $seconds) {
    $seconds.ToString('0.000000', [Globalization.CultureInfo]::InvariantCulture)
}

# In points, duration in output frames. Both ends hold on the same cover.
$shots = @(
    @{ Count = 21 }
    @{ In = 2.25; Count = 33 }
    @{ In = 6.32; Count = 36 }
    @{ In = 10.02; Count = 33 }
    @{ In = 13.26; Count = 63 }
    @{ In = 19.83; Count = 35 }
    @{ In = 27.64; Count = 31 }
    @{ Count = 11 }
)
$opts = @('-hide_banner', '-loglevel', 'error', '-nostdin', '-n', '-filter_complex_threads', '1')
$filters = @()
$cursor = 0
for ($j = 0; $j -lt $shots.Count; $j++) {
    $take = $shots[$j]
    $span = Format-Seconds (($take.Count + 1) / $frames)
    $opts += @('-threads', '1')
    $matrix = ''
    if ($take.ContainsKey('In')) {
        $opts += @('-ss', (Format-Seconds $take.In), '-t', $span, '-i', $movie)
        $matrix = ':in_color_matrix=bt709'
    } else {
        $opts += @('-framerate', "$frames", '-loop', '1', '-t', $span, '-i', $poster)
    }
    $filters += "[${j}:v]fps=$frames,trim=end_frame=$($take.Count),scale=960:540:flags=lanczos${matrix}:out_color_matrix=bt601,format=yuv444p,setsar=1,settb=AVTB,setpts=PTS-STARTPTS[v$j]"
    if ($j -eq 0) {
        $last = 'v0'
    } else {
        $cursor -= $blend
        $start = Format-Seconds ($cursor / $frames)
        $duration = Format-Seconds ($blend / $frames)
        $filters += "[$last][v$j]xfade=transition=fade:duration=${duration}:offset=$start[part$j]"
        $last = "part$j"
    }
    $cursor += $take.Count
}
$filters += "[$last]fps=$frames,format=yuv420p[out]"
$opts += @('-filter_complex', ($filters -join ';'), '-map', '[out]', '-an',
    '-c:v', 'libwebp_anim', '-quality', '78', '-compression_level', '4', '-loop', '0', $output)
& ffmpeg.exe @opts
if ($LASTEXITCODE) { throw "Preview encoding failed ($LASTEXITCODE)" }
Get-Item -LiteralPath $output
