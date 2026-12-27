# Draws assets/vantixdelay.ico (a purple bolt) so the icon has no binary-only source.
Add-Type -AssemblyName System.Drawing
$out = Join-Path $PSScriptRoot '..\assets\vantixdelay.ico'
$pts = @(13.6,1.5, 3.5,13.8, 9.8,13.8, 8.6,22.5, 20.5,9.3, 13.3,9.3)
$pngs = foreach ($s in 16,24,32,48,64,256) {
    $b = New-Object Drawing.Bitmap $s,$s
    $g = [Drawing.Graphics]::FromImage($b); $g.SmoothingMode = 'AntiAlias'; $g.PixelOffsetMode = 'HighQuality'
    $k = $s / 24.0
    $poly = for ($i = 0; $i -lt $pts.Count; $i += 2) { New-Object Drawing.PointF ($pts[$i]*$k), ($pts[$i+1]*$k) }
    $brush = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(94,62,211))
    $g.FillPolygon($brush, [Drawing.PointF[]]$poly); $g.Dispose()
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
