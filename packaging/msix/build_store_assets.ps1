Add-Type -AssemblyName System.Drawing
$root = 'm:\Antigravity\BlinkFind'
$logoPath = Join-Path $root 'assets\logo_app.png'
$assetsOut = Join-Path $root 'dist\store-assets'
$enShotsOut = Join-Path $root 'dist\store-screenshots'
New-Item -ItemType Directory -Force -Path $assetsOut | Out-Null
New-Item -ItemType Directory -Force -Path $enShotsOut | Out-Null

# Helper: Seamless edge-to-edge upscale of a pure transparent-corner screenshot
function Save-SeamlessEdge($srcPath, $dstPath, $minW, $minH) {
    $src = New-Object System.Drawing.Bitmap $srcPath
    $w = $src.Width; $h = $src.Height
    $midY = [int]($h / 2); $midX = [int]($w / 2)
    $left = 0;       while ($left -lt $midX -and $src.GetPixel($left, $midY).A -lt 254) { $left++ }
    $right = $w - 1; while ($right -gt $midX -and $src.GetPixel($right, $midY).A -lt 254) { $right-- }
    $top = 0;        while ($top -lt $midY -and $src.GetPixel($midX, $top).A -lt 254) { $top++ }
    $bot = $h - 1;   while ($bot -gt $midY -and $src.GetPixel($midX, $bot).A -lt 254) { $bot-- }

    $cx = $left; $cy = $top; $cw = $right - $left + 1; $ch = $bot - $top + 1
    $scale = [Math]::Max($minW / [double]$cw, $minH / [double]$ch)
    $tw = [int][Math]::Ceiling($cw * $scale)
    $th = [int][Math]::Ceiling($ch * $scale)

    $topCol = $src.GetPixel($left + 32, $top + 6)
    $botCol = $src.GetPixel($left + 32, $bot - 6)

    $out = New-Object System.Drawing.Bitmap $tw, $th, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($out)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $full = New-Object System.Drawing.Rectangle 0, 0, $tw, $th
    $br = New-Object System.Drawing.Drawing2D.LinearGradientBrush $full, $topCol, $botCol, 90.0
    $g.FillRectangle($br, $full); $br.Dispose()
    $g.DrawImage($src, $full, (New-Object System.Drawing.Rectangle $cx, $cy, $cw, $ch), [System.Drawing.GraphicsUnit]::Pixel)
    $g.Dispose(); $src.Dispose()
    $out.Save($dstPath, [System.Drawing.Imaging.ImageFormat]::Png)
    $out.Dispose()
    Write-Host "SAVED EDGE MINI: $([IO.Path]::GetFileName($dstPath)) (${tw}x${th})"
}

# 1. Missing English Mini Mode (passes >= 1366x768, 100% pure window edge-to-edge!)
Save-SeamlessEdge (Join-Path $root 'docs\screenshots\mini-search.png') (Join-Path $enShotsOut '00-mini-search-light.png') 1366 768

# 2. Load official BlinkFind high-res logo
$logo = [System.Drawing.Image]::FromFile($logoPath)
Write-Host "LOGO SIZE: $($logo.Width)x$($logo.Height)"

# Helper: Rounded rectangle GraphicsPath
function New-RoundRect($x, $y, $w, $h, $r) {
    $d = $r * 2
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function Paint-StudioBg($g, $w, $h, $dark) {
    $rect = New-Object System.Drawing.Rectangle 0, 0, $w, $h
    if ($dark) {
        $c1 = [System.Drawing.Color]::FromArgb(24, 30, 42)
        $c2 = [System.Drawing.Color]::FromArgb(12, 16, 23)
    } else {
        $c1 = [System.Drawing.Color]::FromArgb(248, 250, 253)
        $c2 = [System.Drawing.Color]::FromArgb(228, 235, 245)
    }
    $br = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, $c1, $c2, 135.0
    $g.FillRectangle($br, $rect); $br.Dispose()

    # Subtle architectural radial sheen (quiet drafting-glass tone, no loud neon!)
    $radPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $radPath.AddEllipse([int](-$w * 0.15), [int](-$h * 0.25), [int]($w * 1.1), [int]($h * 1.0))
    $pbr = New-Object System.Drawing.Drawing2D.PathGradientBrush $radPath
    $pbr.CenterColor = if ($dark) { [System.Drawing.Color]::FromArgb(32, 96, 165, 250) } else { [System.Drawing.Color]::FromArgb(60, 255, 255, 255) }
    $pbr.SurroundColors = @([System.Drawing.Color]::Transparent)
    $g.FillPath($pbr, $radPath)
    $pbr.Dispose(); $radPath.Dispose()
}

function Draw-LogoCard($g, $logo, $cx, $cy, $sz, $dark) {
    # Crisp soft neutral shadow + pure rounded square emblem
    $x = $cx - ($sz / 2); $y = $cy - ($sz / 2)
    $rad = [int]($sz * 0.22)
    for ($i = 3; $i -ge 1; $i--) {
        $sp = New-RoundRect ($x - $i * 2) ($y + $i * 5) ($sz + $i * 4) ($sz + $i * 4) ($rad + $i * 2)
        $sb = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb((18 - $i * 4), 15, 23, 42))
        $g.FillPath($sb, $sp); $sb.Dispose(); $sp.Dispose()
    }
    $clip = New-RoundRect $x $y $sz $sz $rad
    $old = $g.Clip
    $g.SetClip($clip)
    $g.FillRectangle([System.Drawing.Brushes]::White, $x, $y, $sz, $sz)
    $g.DrawImage($logo, [int]$x, [int]$y, [int]$sz, [int]$sz)
    $g.Clip = $old
    $clip.Dispose()
}

# --- 3. 1:1 App tile icon 300x300 ---
$b300 = New-Object System.Drawing.Bitmap 300, 300, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($b300)
$g.SmoothingMode = 'HighQuality'; $g.InterpolationMode = 'HighQualityBicubic'
$g.Clear([System.Drawing.Color]::FromArgb(245, 247, 251))
$g.DrawImage($logo, 0, 0, 300, 300)
$g.Dispose(); $b300.Save("$assetsOut\AppTile_300x300.png", 'Png'); $b300.Dispose()
Write-Host 'SAVED AppTile_300x300.png (300x300)'

# --- 4. 1:1 Small tile icon 150x150 ---
$b150 = New-Object System.Drawing.Bitmap 150, 150, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($b150)
$g.SmoothingMode = 'HighQuality'; $g.InterpolationMode = 'HighQualityBicubic'
$g.Clear([System.Drawing.Color]::FromArgb(245, 247, 251))
$g.DrawImage($logo, 0, 0, 150, 150)
$g.Dispose(); $b150.Save("$assetsOut\AppTile_150x150.png", 'Png'); $b150.Dispose()
Write-Host 'SAVED AppTile_150x150.png (150x150)'

# --- 5. 1:1 Box art 1080x1080 ---
$b1080 = New-Object System.Drawing.Bitmap 1080, 1080, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($b1080)
$g.SmoothingMode = 'HighQuality'; $g.InterpolationMode = 'HighQualityBicubic'; $g.TextRenderingHint = 'AntiAliasGridFit'
Paint-StudioBg $g 1080 1080 $false
Draw-LogoCard $g $logo 540 440 420 $false
$sf = New-Object System.Drawing.StringFormat; $sf.Alignment = 'Center'
$fTitle = New-Object System.Drawing.Font ('Segoe UI', 68, [System.Drawing.FontStyle]::Bold)
$fSub   = New-Object System.Drawing.Font ('Segoe UI', 24, [System.Drawing.FontStyle]::Regular)
$g.DrawString('BlinkFind', $fTitle, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(15, 23, 42))), 540, 700, $sf)
$g.DrawString('Fast Local Search & Storage Cleaner', $fSub, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(71, 85, 105))), 540, 815, $sf)
$fTitle.Dispose(); $fSub.Dispose(); $sf.Dispose()
$g.Dispose(); $b1080.Save("$assetsOut\BoxArt_1080x1080.png", 'Png'); $b1080.Dispose()
Write-Host 'SAVED BoxArt_1080x1080.png (1080x1080)'

# --- 6. 9:16 Poster art 1440x2160 ---
$bPost = New-Object System.Drawing.Bitmap 1440, 2160, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($bPost)
$g.SmoothingMode = 'HighQuality'; $g.InterpolationMode = 'HighQualityBicubic'; $g.TextRenderingHint = 'AntiAliasGridFit'
Paint-StudioBg $g 1440 2160 $true
Draw-LogoCard $g $logo 720 790 480 $true
$sf = New-Object System.Drawing.StringFormat; $sf.Alignment = 'Center'
$fTitle = New-Object System.Drawing.Font ('Segoe UI', 92, [System.Drawing.FontStyle]::Bold)
$fSub   = New-Object System.Drawing.Font ('Segoe UI', 30, [System.Drawing.FontStyle]::Regular)
$fTag   = New-Object System.Drawing.Font ('Segoe UI', 24, [System.Drawing.FontStyle]::Regular)
$g.DrawString('BlinkFind', $fTitle, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(241, 245, 249))), 720, 1130, $sf)
$g.DrawString('Instant local search for Windows', $fSub, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(176, 188, 204))), 720, 1295, $sf)
$g.DrawString('Files  •  Media  •  Storage Cleaner  •  Duplicates', $fTag, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(96, 165, 250))), 720, 1370, $sf)
# Subtle preview card at bottom of poster
$prevImg = [System.Drawing.Image]::FromFile((Join-Path $root 'docs\screenshots\full-search-dark.png'))
$pw = 1220; $ph = [int][Math]::Round($prevImg.Height * ($pw / [double]$prevImg.Width))
$g.DrawImage($prevImg, 110, 1520, $pw, $ph)
$prevImg.Dispose()
$fTitle.Dispose(); $fSub.Dispose(); $fTag.Dispose(); $sf.Dispose()
$g.Dispose(); $bPost.Save("$assetsOut\PosterArt_1440x2160.png", 'Png'); $bPost.Dispose()
Write-Host 'SAVED PosterArt_1440x2160.png (1440x2160)'

# --- 7. 16:9 Super hero art 1920x1080 ---
$bHero = New-Object System.Drawing.Bitmap 1920, 1080, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($bHero)
$g.SmoothingMode = 'HighQuality'; $g.InterpolationMode = 'HighQualityBicubic'; $g.TextRenderingHint = 'AntiAliasGridFit'
Paint-StudioBg $g 1920 1080 $true
# Left brand column
Draw-LogoCard $g $logo 230 330 160 $true
$fHTitle = New-Object System.Drawing.Font ('Segoe UI', 76, [System.Drawing.FontStyle]::Bold)
$fHSub   = New-Object System.Drawing.Font ('Segoe UI', 25, [System.Drawing.FontStyle]::Regular)
$fHMeta  = New-Object System.Drawing.Font ('Segoe UI', 19, [System.Drawing.FontStyle]::Regular)
$g.DrawString('BlinkFind', $fHTitle, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(241, 245, 249))), 142, 445)
$g.DrawString("Instant file search and`nstorage cleaner for Windows.", $fHSub, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(186, 198, 214))), 148, 585)
$g.DrawString('English & Arabic RTL  •  Offline & Private  •  Free', $fHMeta, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(96, 165, 250))), 148, 710)
# Right product preview rising cleanly
$prevImg2 = [System.Drawing.Image]::FromFile((Join-Path $root 'docs\screenshots\full-search-dark.png'))
$pw2 = 1140; $ph2 = [int][Math]::Round($prevImg2.Height * ($pw2 / [double]$prevImg2.Width))
$g.DrawImage($prevImg2, 740, 175, $pw2, $ph2)
$prevImg2.Dispose()
$fHTitle.Dispose(); $fHSub.Dispose(); $fHMeta.Dispose()
$g.Dispose(); $bHero.Save("$assetsOut\SuperHeroArt_1920x1080.png", 'Png'); $bHero.Dispose()
Write-Host 'SAVED SuperHeroArt_1920x1080.png (1920x1080)'

$logo.Dispose()
