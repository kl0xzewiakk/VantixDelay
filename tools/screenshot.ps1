# Captures only the VantixDelay window (never the rest of the desktop).
param([int]$ProcessId, [string]$Out, [int]$X = -1, [int]$Y = -1)  # X, Y: optional click before the capture
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win { public struct R { public int L, T, Ri, B; }
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
 [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l); }
'@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr]-4)
$h = (Get-Process -Id $ProcessId).MainWindowHandle
if ($X -ge 0) { [void][Win]::SendMessage($h, 0x201, [IntPtr]1, [IntPtr]($Y * 65536 + $X)); Start-Sleep -Milliseconds 250 }
$r = New-Object Win+R; [void][Win]::GetClientRect($h, [ref]$r)
$b = New-Object Drawing.Bitmap $r.Ri, $r.B; $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
[void][Win]::PrintWindow($h, $dc, 3); $g.ReleaseHdc($dc); $b.Save($Out, 'Png')
