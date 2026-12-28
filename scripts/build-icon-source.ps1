[CmdletBinding()]
param(
    [string]$OutPng = ""
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

if ([string]::IsNullOrWhiteSpace($OutPng)) {
    $OutPng = Join-Path $PSScriptRoot "..\assets\icon-source.png"
}

$outDir = Split-Path -Parent $OutPng
if (-not [string]::IsNullOrWhiteSpace($outDir) -and -not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
}

function New-RoundedRectPath {
    param(
        [float]$X,
        [float]$Y,
        [float]$Width,
        [float]$Height,
        [float]$Radius
    )
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $Radius * 2.0
    $path.AddArc($X, $Y, $d, $d, 180, 90)
    $path.AddArc($X + $Width - $d, $Y, $d, $d, 270, 90)
    $path.AddArc($X + $Width - $d, $Y + $Height - $d, $d, $d, 0, 90)
    $path.AddArc($X, $Y + $Height - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

$size = 1024
$bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)

try {
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    # Rounded squircle (~22% corner radius)
    $pad = 24.0
    $sqSize = [float]($size - 2 * $pad)
    $sqRadius = [float][Math]::Round($sqSize * 0.22)

    $outerPath = New-RoundedRectPath -X $pad -Y $pad -Width $sqSize -Height $sqSize -Radius $sqRadius
    $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new($pad, $pad),
        [System.Drawing.PointF]::new($pad + $sqSize, $pad + $sqSize),
        [System.Drawing.Color]::FromArgb(255, 0x14, 0x17, 0x1C),
        [System.Drawing.Color]::FromArgb(255, 0x1C, 0x21, 0x28)
    )
    $g.FillPath($bgBrush, $outerPath)
    $bgBrush.Dispose()

    # Neutral metallic inner rim
    $rimInset = 10.0
    $rimPath = New-RoundedRectPath `
        -X ($pad + $rimInset) `
        -Y ($pad + $rimInset) `
        -Width ($sqSize - 2 * $rimInset) `
        -Height ($sqSize - 2 * $rimInset) `
        -Radius ($sqRadius - $rimInset)
    $rimBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new($pad, $pad),
        [System.Drawing.PointF]::new($pad + $sqSize, $pad + $sqSize),
        [System.Drawing.Color]::FromArgb(255, 0x4B, 0x55, 0x63),
        [System.Drawing.Color]::FromArgb(255, 0x2B, 0x31, 0x3A)
    )
    $rimPen = New-Object System.Drawing.Pen($rimBrush, 12.0)
    $g.DrawPath($rimPen, $rimPath)
    $rimPen.Dispose()
    $rimBrush.Dispose()
    $rimPath.Dispose()
    $outerPath.Dispose()

    # Signature Cyan-Teal (#22D3EE -> #0891B2) two stacked rename bars + swap arrow
    $mutedBarBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(235, 0x94, 0xA3, 0xB8))
    $topBar = New-RoundedRectPath -X 214.0 -Y 258.0 -Width 412.0 -Height 116.0 -Radius 34.0
    $g.FillPath($mutedBarBrush, $topBar)
    $topBar.Dispose()
    $mutedBarBrush.Dispose()

    # Bottom bold transformed bar in Cyan-Teal
    $cyanBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new(214.0, 560.0),
        [System.Drawing.PointF]::new(812.0, 770.0),
        [System.Drawing.Color]::FromArgb(255, 0x22, 0xD3, 0xEE),
        [System.Drawing.Color]::FromArgb(255, 0x08, 0x91, 0xB2)
    )
    $botBar = New-RoundedRectPath -X 364.0 -Y 618.0 -Width 446.0 -Height 124.0 -Radius 36.0
    $g.FillPath($cyanBrush, $botBar)
    $botBar.Dispose()

    # Crisp arrow connecting old -> new (curving right-down)
    $arrowPen = New-Object System.Drawing.Pen($cyanBrush, 52.0)
    $arrowPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $arrowPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $arrowPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round

    $arrowPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $arrowPath.AddLine(294.0, 424.0, 294.0, 536.0)
    $arrowPath.AddArc(294.0, 456.0, 128.0, 128.0, 180, -90)
    # Use clean right-angle elbow down from left bar into bottom bar
    $arrowPath.Dispose()

    $g.DrawLine($arrowPen, 286.0, 434.0, 286.0, 626.0)
    $g.DrawLine($arrowPen, 286.0, 626.0, 420.0, 626.0)
    $arrowPen.Dispose()

    # Distinct top-right chevron / rename arrow accent
    $topArrowPen = New-Object System.Drawing.Pen($cyanBrush, 46.0)
    $topArrowPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $topArrowPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $topArrowPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $g.DrawLine($topArrowPen, 684.0, 316.0, 774.0, 316.0)
    $g.DrawLine($topArrowPen, 728.0, 260.0, 788.0, 316.0)
    $g.DrawLine($topArrowPen, 728.0, 372.0, 788.0, 316.0)
    $topArrowPen.Dispose()

    # Rename cursor bar (I-beam accent in crisp white on bottom bar)
    $cursorBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(245, 0xF0, 0xF9, 0xFF))
    $cursorBar = New-RoundedRectPath -X 718.0 -Y 644.0 -Width 26.0 -Height 72.0 -Radius 13.0
    $g.FillPath($cursorBrush, $cursorBar)
    $cursorBar.Dispose()
    $cursorBrush.Dispose()

    $cyanBrush.Dispose()

    $resolvedOut = [System.IO.Path]::GetFullPath($OutPng)
    $bmp.Save($resolvedOut, [System.Drawing.Imaging.ImageFormat]::Png)
    Write-Output "Generated $resolvedOut (${size}x${size})"
} finally {
    $g.Dispose()
    $bmp.Dispose()
}
