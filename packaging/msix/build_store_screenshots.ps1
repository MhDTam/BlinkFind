Add-Type -AssemblyName System.Drawing
$root = 'm:\Antigravity\BlinkFind'
$srcDir = Join-Path $root 'docs\screenshots'
$outDir = Join-Path $root 'dist\store-screenshots'
Remove-Item "$outDir\*.png" -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$shots = @(
    @{ Src='full-search.png';            Out='01-full-search-light.png' }
    @{ Src='full-search-dark.png';       Out='02-full-search-dark.png' }
    @{ Src='cleaner-largest.png';        Out='03-cleaner-largest.png' }
    @{ Src='cleaner-folders-drives.png'; Out='04-cleaner-drives.png' }
    @{ Src='cleaner-folders.png';        Out='05-cleaner-folders.png' }
    @{ Src='cleaner-duplicates.png';     Out='06-cleaner-duplicates.png' }
    @{ Src='clipboard.png';              Out='07-clipboard.png' }
    @{ Src='settings-dark.png';          Out='08-settings-en-dark.png' }
    @{ Src='settings-ar-dark.png';       Out='09-settings-ar-dark.png' }
)

foreach ($s in $shots) {
    $srcPath = Join-Path $srcDir $s.Src
    $dstPath = Join-Path $outDir $s.Out
    $src = New-Object System.Drawing.Bitmap $srcPath

    $w = $src.Width; $h = $src.Height
    $midY = [int]($h / 2); $midX = [int]($w / 2)
    $left = 0;       while ($left -lt $midX -and $src.GetPixel($left, $midY).A -lt 254) { $left++ }
    $right = $w - 1; while ($right -gt $midX -and $src.GetPixel($right, $midY).A -lt 254) { $right-- }
    $top = 0;        while ($top -lt $midY -and $src.GetPixel($midX, $top).A -lt 254) { $top++ }
    $bot = $h - 1;   while ($bot -gt $midY -and $src.GetPixel($midX, $bot).A -lt 254) { $bot-- }

    # Exact outer window bounds — ZERO shaving of logo, buttons, or footer!
    $cx = $left; $cy = $top; $cw = $right - $left + 1; $ch = $bot - $top + 1
    $targetW = 1920
    $targetH = [int][Math]::Round($ch * ($targetW / [double]$cw))
    if ($targetH -lt 768) { $targetH = 768 }

    # Sample exact top & bottom window interior colors so the tiny curved corner wedges blend invisibly
    $topCol = $src.GetPixel($left + 32, $top + 6)
    $botCol = $src.GetPixel($left + 32, $bot - 6)

    $out = New-Object System.Drawing.Bitmap $targetW, $targetH, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($out)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality

    $fullRect = New-Object System.Drawing.Rectangle 0, 0, $targetW, $targetH
    $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $fullRect, $topCol, $botCol, 90.0
    $g.FillRectangle($bgBrush, $fullRect)
    $bgBrush.Dispose()

    $srcRect = New-Object System.Drawing.Rectangle $cx, $cy, $cw, $ch
    $g.DrawImage($src, $fullRect, $srcRect, [System.Drawing.GraphicsUnit]::Pixel)
    $g.Dispose()
    $src.Dispose()

    $out.Save($dstPath, [System.Drawing.Imaging.ImageFormat]::Png)
    $out.Dispose()
    Write-Host "SEAMLESS EDGE-TO-EDGE: $($s.Out) (${targetW}x${targetH} RGB, full window ${cw}x${ch})"
}
