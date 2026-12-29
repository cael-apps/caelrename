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

    # Rounded squircle (~22% corner radius) matching sibling CaelApps icons
    $pad = 24.0
    $sqSize = [float]($size - 2.0 * $pad) # 976
    $sqRadius = 215.0

    $outerPath = New-RoundedRectPath -X $pad -Y $pad -Width $sqSize -Height $sqSize -Radius $sqRadius
    try {
        $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
            [System.Drawing.PointF]::new($pad, $pad),
            [System.Drawing.PointF]::new($pad + $sqSize, $pad + $sqSize),
            [System.Drawing.Color]::FromArgb(255, 0x14, 0x17, 0x1C),
            [System.Drawing.Color]::FromArgb(255, 0x1C, 0x21, 0x28)
        )
        try {
            $g.FillPath($bgBrush, $outerPath)
        } finally {
            $bgBrush.Dispose()
        }

        # Neutral metallic inner rim (#4B5563 -> #2B313A)
        $rimInset = 10.0
        $rimPath = New-RoundedRectPath `
            -X ($pad + $rimInset) `
            -Y ($pad + $rimInset) `
            -Width ($sqSize - 2.0 * $rimInset) `
            -Height ($sqSize - 2.0 * $rimInset) `
            -Radius ($sqRadius - $rimInset)
        try {
            $rimBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
                [System.Drawing.PointF]::new($pad, $pad),
                [System.Drawing.PointF]::new($pad + $sqSize, $pad + $sqSize),
                [System.Drawing.Color]::FromArgb(255, 0x4B, 0x55, 0x63),
                [System.Drawing.Color]::FromArgb(255, 0x2B, 0x31, 0x3A)
            )
            try {
                $rimPen = New-Object System.Drawing.Pen($rimBrush, 14.0)
                try {
                    $g.DrawPath($rimPen, $rimPath)
                } finally {
                    $rimPen.Dispose()
                }
            } finally {
                $rimBrush.Dispose()
            }
        } finally {
            $rimPath.Dispose()
        }

        # Subtle dark outer crisp hairline
        $edgePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(180, 0x0B, 0x0D, 0x10), 4.0)
        try {
            $g.DrawPath($edgePen, $outerPath)
        } finally {
            $edgePen.Dispose()
        }
    } finally {
        $outerPath.Dispose()
    }

    # F2 Rename Field in Tangerine Orange (#FB923C -> #EA580C)
    $orangeBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new(174.0, 220.0),
        [System.Drawing.PointF]::new(852.0, 804.0),
        [System.Drawing.Color]::FromArgb(255, 0xFB, 0x92, 0x3C),
        [System.Drawing.Color]::FromArgb(255, 0xEA, 0x58, 0x0C)
    )
    try {
        $framePen = New-Object System.Drawing.Pen($orangeBrush, 68.0)
        try {
            $framePen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
            $framePen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
            $framePen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round

            # Left U-frame (open path)
            $leftFrame = New-Object System.Drawing.Drawing2D.GraphicsPath
            try {
                $leftFrame.AddLine(544.0, 388.0, 258.0, 388.0)
                $leftFrame.AddArc(208.0, 388.0, 100.0, 100.0, 270.0, -90.0)
                $leftFrame.AddLine(208.0, 438.0, 208.0, 586.0)
                $leftFrame.AddArc(208.0, 536.0, 100.0, 100.0, 180.0, -90.0)
                $leftFrame.AddLine(258.0, 636.0, 544.0, 636.0)
                $g.DrawPath($framePen, $leftFrame)
            } finally {
                $leftFrame.Dispose()
            }

            # Right U-cap (open path, quadratic curves converted to exact cubic Beziers)
            $rightCap = New-Object System.Drawing.Drawing2D.GraphicsPath
            try {
                $rightCap.AddBezier(
                    [System.Drawing.PointF]::new(786.0, 388.0),
                    [System.Drawing.PointF]::new(807.33, 388.0),
                    [System.Drawing.PointF]::new(818.0, 404.67),
                    [System.Drawing.PointF]::new(818.0, 438.0)
                )
                $rightCap.AddLine(818.0, 438.0, 818.0, 586.0)
                $rightCap.AddBezier(
                    [System.Drawing.PointF]::new(818.0, 586.0),
                    [System.Drawing.PointF]::new(818.0, 619.33),
                    [System.Drawing.PointF]::new(807.33, 636.0),
                    [System.Drawing.PointF]::new(786.0, 636.0)
                )
                $g.DrawPath($framePen, $rightCap)
            } finally {
                $rightCap.Dispose()
            }
        } finally {
            $framePen.Dispose()
        }

        # Highlighted filename pill inside left frame
        $selBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
            [System.Drawing.PointF]::new(288.0, 460.0),
            [System.Drawing.PointF]::new(522.0, 564.0),
            [System.Drawing.Color]::FromArgb(108, 0xFB, 0x92, 0x3C),
            [System.Drawing.Color]::FromArgb(108, 0xEA, 0x58, 0x0C)
        )
        try {
            $selPill = New-RoundedRectPath -X 288.0 -Y 460.0 -Width 234.0 -Height 104.0 -Radius 26.0
            try {
                $g.FillPath($selBrush, $selPill)
            } finally {
                $selPill.Dispose()
            }
        } finally {
            $selBrush.Dispose()
        }

        # Bold I-beam text cursor centered at x=665
        $stem = New-RoundedRectPath -X 631.0 -Y 256.0 -Width 68.0 -Height 512.0 -Radius 18.0
        try {
            $g.FillPath($orangeBrush, $stem)
        } finally {
            $stem.Dispose()
        }

        $topSerif = New-RoundedRectPath -X 577.0 -Y 220.0 -Width 176.0 -Height 66.0 -Radius 26.0
        try {
            $g.FillPath($orangeBrush, $topSerif)
        } finally {
            $topSerif.Dispose()
        }

        $botSerif = New-RoundedRectPath -X 577.0 -Y 738.0 -Width 176.0 -Height 66.0 -Radius 26.0
        try {
            $g.FillPath($orangeBrush, $botSerif)
        } finally {
            $botSerif.Dispose()
        }
    } finally {
        $orangeBrush.Dispose()
    }

    $resolvedOut = [System.IO.Path]::GetFullPath($OutPng)
    $bmp.Save($resolvedOut, [System.Drawing.Imaging.ImageFormat]::Png)
    Write-Output "Generated $resolvedOut (${size}x${size})"
} finally {
    $g.Dispose()
    $bmp.Dispose()
}
