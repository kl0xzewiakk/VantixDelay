# Draws assets/vantixdelay.ico, the VANTIX mark, from the same shapes as Painter.Logo in src/Draw.cs.
Add-Type -AssemblyName System.Drawing
$out = Join-Path $PSScriptRoot '..\assets\vantixdelay.ico'
function New-Points($a) { ,[Drawing.PointF[]]@(for ($i = 0; $i -lt $a.Count; $i += 2) { New-Object Drawing.PointF $a[$i], $a[$i + 1] }) }
function New-Mix($x1, $y1, $x2, $y2) {
    $b = New-Object Drawing.Drawing2D.LinearGradientBrush (New-Object Drawing.PointF $x1, $y1), (New-Object Drawing.PointF $x2, $y2), ([Drawing.Color]::White), ([Drawing.Color]::White)
    $m = New-Object Drawing.Drawing2D.ColorBlend 3
    $m.Colors = [Drawing.Color[]]@([Drawing.Color]::FromArgb(196, 181, 253), [Drawing.Color]::FromArgb(139, 92, 246), [Drawing.Color]::FromArgb(59, 130, 246))
    $m.Positions = [single[]]@(0, 0.5, 1); $b.InterpolationColors = $m; $b.WrapMode = 'TileFlipXY'; $b
}
$pngs = foreach ($s in 16,24,32,48,64,256) {
    $b = New-Object Drawing.Bitmap $s,$s
    $g = [Drawing.Graphics]::FromImage($b); $g.SmoothingMode = 'AntiAlias'; $g.PixelOffsetMode = 'HighQuality'
    # The mark fills x 3-61 and y 3-53 of its 64-unit grid: use the whole icon.
    $k = $s / 58.0; $g.ScaleTransform($k, $k); $g.TranslateTransform(-3, 1)
    # Thicker at the smallest sizes, or the ring disappears.
    $pen = New-Object Drawing.Pen (New-Mix 70.2 32 -6.2 32), $(if ($s -le 24) { 5.5 } else { 4 }); $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $g.DrawArc($pen, 5, 5, 54, 54, 135, 265.3)
    $g.FillEllipse((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(147, 197, 253))), 49.3, 46, 6.8, 6.8)
    $g.FillPolygon((New-Mix 17 19 47 48), (New-Points 17,19, 27,19, 32,33, 37,19, 47,19, 35,48, 29,48))
    $g.FillPolygon((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(36, 255, 255, 255))), (New-Points 32,33, 37,19, 47,19, 35,48)); $g.Dispose()
    $m = New-Object IO.MemoryStream; $b.Save($m, 'Png'); $b.Dispose()
    ,@($s, $m.ToArray())
}
$w = New-Object IO.BinaryWriter ([IO.File]::Create($out))
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$pngs.Count)
$off = 6 + 16 * $pngs.Count
foreach ($p in $pngs) {
    $d = [byte]($p[0] % 256); $w.Write($d); $w.Write($d); $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$p[1].Length); $w.Write([uint32]$off); $off += $p[1].Length
}
foreach ($p in $pngs) { $w.Write([byte[]]$p[1]) }
$w.Close()
