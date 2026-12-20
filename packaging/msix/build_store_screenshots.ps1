Add-Type -AssemblyName System.Drawing
$root = 'm:\Antigravity\BlinkFind'
$srcDir = Join-Path $root 'docs\screenshots'
$outDir = Join-Path $root 'dist\store-screenshots'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$shots = @(
    @{ Src='full-search.png';          Out='01-full-search-light.png';    Dark=$false; Scale=1.22 }
    @{ Src='full-search-dark.png';     Out='02-full-search-dark.png';     Dark=$true;  Scale=1.22 }
    @{ Src='mini-search.png';          Out='03-mini-search-light.png';    Dark=$false; Scale=1.65 }
    @{ Src='cleaner-largest.png';      Out='04-cleaner-largest.png';      Dark=$false; Scale=1.22 }
    @{ Src='cleaner-folders.png';      Out='05-cleaner-folders.png';      Dark=$false; Scale=1.22 }
    @{ Src='cleaner-duplicates.png';   Out='06-cleaner-duplicates.png';   Dark=$false; Scale=1.22 }
    @{ Src='settings-dark.png';        Out='07-settings-en-dark.png';     Dark=$true;  Scale=1.22 }
    @{ Src='settings-ar-dark.png';     Out='08-settings-ar-dark.png';     Dark=$true;  Scale=1.22 }
)

foreach ($s in $shots) {
    $srcPath = Join-Path $srcDir $s.Src
    $dstPath = Join-Path $outDir $s.Out
    $canvas = New-Object System.Drawing.Bitmap 1920, 1080, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($canvas)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality

    $c1 = if ($s.Dark) { [System.Drawing.Color]::FromArgb(20, 25, 34) } else { [System.Drawing.Color]::FromArgb(242, 246, 251) }
    $c2 = if ($s.Dark) { [System.Drawing.Color]::FromArgb(11, 14, 20) } else { [System.Drawing.Color]::FromArgb(224, 232, 242) }
    $rect = New-Object System.Drawing.Rectangle 0, 0, 1920, 1080
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, $c1, $c2, 135.0
    $g.FillRectangle($brush, $rect)
    $brush.Dispose()

    $img = [System.Drawing.Image]::FromFile($srcPath)
    $tw = [int][Math]::Round($img.Width * $s.Scale)
    $th = [int][Math]::Round($img.Height * $s.Scale)
    if ($tw -gt 1740) { $r = 1740.0 / $tw; $tw = 1740; $th = [int][Math]::Round($th * $r) }
    if ($th -gt 950)  { $r = 950.0 / $th;  $th = 950;  $tw = [int][Math]::Round($tw * $r) }
    $x = [int]((1920 - $tw) / 2)
    $y = [int]((1080 - $th) / 2)
    $g.DrawImage($img, $x, $y, $tw, $th)
    $img.Dispose()

    $canvas.Save($dstPath, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $canvas.Dispose()
    Write-Host "STORE PNG: $($s.Out) (1920x1080 RGB)"
}
