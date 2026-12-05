# Regenerates assets/icon.png and assets/icon.ico for Q-Converter.
# Usage:  powershell -ExecutionPolicy Bypass -File tools/make-icon.ps1
# Requires Windows PowerShell 5.1 (System.Drawing is part of .NET Framework).

Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root 'assets'
New-Item -ItemType Directory -Force -Path $assets | Out-Null

$master = 512
$bmp = New-Object System.Drawing.Bitmap($master, $master, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.Clear([System.Drawing.Color]::Transparent)

# Rounded square mask
$radius = 118
$d = $radius * 2
$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$path.AddArc(0, 0, $d, $d, 180, 90)
$path.AddArc($master - $d, 0, $d, $d, 270, 90)
$path.AddArc($master - $d, $master - $d, $d, $d, 0, 90)
$path.AddArc(0, $master - $d, $d, $d, 90, 90)
$path.CloseFigure()

$g.SetClip($path)
$rect = New-Object System.Drawing.RectangleF(0, 0, $master, $master)
$gradient = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    $rect,
    [System.Drawing.Color]::FromArgb(255, 79, 140, 255),
    [System.Drawing.Color]::FromArgb(255, 124, 58, 237),
    45.0)
$g.FillRectangle($gradient, $rect)

# Soft highlight in the top-left corner
$glowBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($path)
$glowBrush.CenterColor = [System.Drawing.Color]::FromArgb(70, 255, 255, 255)
$glowBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 255, 255, 255))
$glowRect = New-Object System.Drawing.RectangleF(-40, -120, 380, 380)
$glow = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    $glowRect,
    [System.Drawing.Color]::FromArgb(60, 255, 255, 255),
    [System.Drawing.Color]::FromArgb(0, 255, 255, 255),
    90.0)
$g.FillEllipse($glow, -60, -160, 420, 420)
$g.ResetClip()

# White "Q" glyph with a soft shadow for depth
$font = New-Object System.Drawing.Font('Segoe UI', 306, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$format = New-Object System.Drawing.StringFormat
$format.Alignment = [System.Drawing.StringAlignment]::Center
$format.LineAlignment = [System.Drawing.StringAlignment]::Center
$white = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 255, 255, 255))
$textRect = New-Object System.Drawing.RectangleF(0, 6, $master, $master)
$shadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(48, 0, 0, 0))
$shadowRect = New-Object System.Drawing.RectangleF(6, 14, $master, $master)
$g.DrawString('Q', $font, $shadowBrush, $shadowRect, $format)
$g.DrawString('Q', $font, $white, $textRect, $format)

$g.Dispose()

$pngPath = Join-Path $assets 'icon.png'
$bmp.Save($pngPath, [System.Drawing.Imaging.ImageFormat]::Png)
Write-Host "wrote $pngPath"

# Multi-resolution ICO (PNG compressed entries, supported since Windows Vista)
$sizes = @(16, 20, 24, 32, 40, 48, 64, 96, 128, 256)
$pngs = @()
foreach ($size in $sizes) {
    $small = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $gs = [System.Drawing.Graphics]::FromImage($small)
    $gs.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $gs.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $gs.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $gs.DrawImage($bmp, 0, 0, $size, $size)
    $gs.Dispose()
    $stream = New-Object System.IO.MemoryStream
    $small.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngs += , $stream.ToArray()
    $stream.Dispose()
    $small.Dispose()
}

$icoPath = Join-Path $assets 'icon.ico'
$fs = [System.IO.File]::Create($icoPath)
$writer = New-Object System.IO.BinaryWriter($fs)
$writer.Write([UInt16]0)                 # reserved
$writer.Write([UInt16]1)                 # type = icon
$writer.Write([UInt16]$sizes.Count)      # image count
$offset = 6 + (16 * $sizes.Count)
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $size = $sizes[$i]
    $dim = if ($size -ge 256) { 0 } else { $size }
    $writer.Write([Byte]$dim)
    $writer.Write([Byte]$dim)
    $writer.Write([Byte]0)
    $writer.Write([Byte]0)
    $writer.Write([UInt16]1)
    $writer.Write([UInt16]32)
    $writer.Write([UInt32]$pngs[$i].Length)
    $writer.Write([UInt32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($png in $pngs) { $writer.Write($png) }
$writer.Flush()
$writer.Dispose()
$fs.Dispose()
$bmp.Dispose()

$icon = New-Object System.Drawing.Icon($icoPath)
Write-Host "wrote $icoPath ($($icon.Width)x$($icon.Height) default frame, $($sizes.Count) images)"
$icon.Dispose()
