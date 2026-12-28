# Opens the demo build in several states and saves a picture of each window.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out R r, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, int m, IntPtr w, IntPtr l, int f, int ms, out IntPtr r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, int m, IntPtr w, IntPtr l);
}
"@
$pink = "all:0,FFA0C8"
$split = "0;80;5;all:0,FFA0C8;fan1:0,FF0000;fan2:1,FF8C28;fan3:2,FFFFFF;board:0,0000FF;gpu:0,FFA0C8"
$cases = @(
  @("ko", "ko", "1;100;5;$pink"), @("en", "en", "1;100;5;$pink"), @("zh", "zh", "1;100;5;$pink"),
  @("ko-split", "ko", $split), @("en-split", "en", $split),
  @("ko-breathe", "ko", "1;60;7;all:1,0000FF"), @("ko-rainbow", "ko", "1;100;5;all:3,FFFFFF"), @("ko-off", "ko", "1;100;5;all:4,FFFFFF"),
  @("ko-empty", "ko", "")
)
New-Item -ItemType Directory -Force shots | Out-Null
function Save($window, $name) {
  $r = New-Object W+R
  [W]::DwmGetWindowAttribute($window, 9, [ref]$r, 16) | Out-Null
  $extra = if ($name -eq "ko-menu") { 160 } else { 0 }
  $b = New-Object Drawing.Bitmap ($r.Rt - $r.L + $extra), ($r.B - $r.T + $extra)
  [Drawing.Graphics]::FromImage($b).CopyFromScreen($r.L, $r.T, 0, 0, $b.Size)
  $b.Save((Join-Path $PWD "shots/$name.png"))
}
foreach ($c in $cases) {
  $ini = Join-Path $PWD "shots/$($c[0]).ini"
  Set-Content $ini "current=$($c[2])`r`nlang=$($c[1])" -Encoding utf8
  $env:MYLIGHT_INI = $ini
  $env:MYLIGHT_EMPTY = if ($c[0] -eq "ko-empty") { "1" } else { $null }
  $p = Start-Process target/debug/MyLight.exe -PassThru
  Start-Sleep 2
  $p.Refresh()
  [W]::SetCursorPos(5, 5) | Out-Null
  [W]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
  Start-Sleep 1
  Save $p.MainWindowHandle $c[0]
  if ($c[0] -eq "ko") {
    # Breathing, separate colors, graphics card, red, color cycle, blue; then the settings menu.
    foreach ($id in 201, 100, 244, 223, 202, 227) {
      $x = [IntPtr]::Zero
      [W]::SendMessageTimeout([W]::GetDlgItem($p.MainWindowHandle, $id), 0xF5, 0, 0, 2, 3000, [ref]$x) | Out-Null
    }
    Start-Sleep 1
    if ($p.HasExited) { throw "crashed while clicking" }
    $got = Get-Content $ini -First 1
    if ($got -ne "current=0;100;5;all:1,FFA0C8;gpu:0,0000FF") { throw "clicks led to: $got" }
    [W]::PostMessage([W]::GetDlgItem($p.MainWindowHandle, 108), 0xF5, 0, 0) | Out-Null
    Start-Sleep 1
    Save $p.MainWindowHandle "ko-menu"
  }
  Stop-Process $p
  Wait-Process -Id $p.Id -ErrorAction SilentlyContinue
  Remove-Item $ini
}
