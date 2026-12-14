# Runs only the Poo test instance created here. No desktop capture or input fallback.
param([switch]$Portable,[ValidateSet(100,125,150,200)][int]$ScalePercent=100)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
if (-not ('PooTestWindow' -as [type])) {
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class PooTestWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int left,top,right,bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int x,y; }
    delegate bool Visitor(IntPtr hwnd, IntPtr data);
    [DllImport("user32")] static extern bool EnumWindows(Visitor visit, IntPtr data);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text,int length);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern int GetWindowLongW(IntPtr h,int index);
    [DllImport("user32")] static extern int SetWindowLongW(IntPtr h,int index,int value);
    [DllImport("user32")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after,int x,int y,int w,int h,uint flags);
    [DllImport("user32")] static extern bool ClientToScreen(IntPtr hwnd,ref Point p);
    [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32")] static extern bool GetClientRect(IntPtr hwnd,out Rect rect);
    [DllImport("user32")] static extern bool PrintWindow(IntPtr hwnd,IntPtr dc,uint flags);
    [DllImport("user32")] static extern bool PostMessageW(IntPtr h,uint msg,IntPtr wp,IntPtr lp);
    [DllImport("user32")] static extern uint MapVirtualKey(uint key,uint mode);
    [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpi);
    [DllImport("user32")] static extern IntPtr SendMessageTimeoutW(IntPtr hwnd,uint msg,IntPtr wp,IntPtr lp,uint flags,uint ms,out IntPtr result);
    static bool Owns(IntPtr h,uint pid){
        uint owner;
        if(h==IntPtr.Zero || GetWindowThreadProcessId(h,out owner)==0 || owner!=pid)return false;
        var title=new StringBuilder(128);
        GetWindowText(h,title,title.Capacity);
        return title.ToString()=="Poo UI Test";
    }
    public static IntPtr Find(uint pid){
        IntPtr found=IntPtr.Zero;
        EnumWindows((h,d)=>{if(!Owns(h,pid))return true;found=h;return false;},IntPtr.Zero);
        return found;
    }
    static void Check(IntPtr h,uint pid){
        if(!Owns(h,pid))throw new Exception("Test HWND lost or replaced.");
        if(GetForegroundWindow()==h)throw new Exception("Test window has focus. Aborting.");
    }
    public static void ShowBehind(IntPtr h,uint pid){
        Check(h,pid);
        // Apply WS_EX_NOACTIVATE and WS_EX_TOOLWINDOW while still hidden.
        const int style=0x08000080;
        SetWindowLongW(h,-20,(GetWindowLongW(h,-20) & ~0x40000) | style);
        if((GetWindowLongW(h,-20)&style)!=style)throw new Exception("Cannot protect focus");
        // HWND_BOTTOM; NOACTIVATE | NOMOVE | NOSIZE | SHOWWINDOW
        if(!SetWindowPos(h,new IntPtr(1),0,0,0,0,0x53))throw new Exception("Show failed");
        Check(h,pid);
    }
    public static Rect Bounds(IntPtr h,uint pid){
        Check(h,pid);Rect r;
        if(!GetClientRect(h,out r)||r.right<1||r.bottom<1)throw new Exception("Invalid client area");
        return r;
    }
    public static void Capture(IntPtr h,uint pid,IntPtr dc){
        Check(h,pid);
        if(!PrintWindow(h,dc,3))throw new Exception("Window capture failed");
    }
    static void Send(IntPtr h,uint pid,uint msg,int wp,int lp){
        Check(h,pid);IntPtr result;
        if(SendMessageTimeoutW(h,msg,new IntPtr(wp),new IntPtr(lp),0x22,1500,out result)==IntPtr.Zero)
            throw new Exception("Test window did not respond");
    }
    public static void Key(IntPtr h,uint pid,int vk){
        int lp=1|((int)MapVirtualKey((uint)vk,0)<<16);
        // GPUI translates accelerators in its message queue, before WndProc.
        Check(h,pid);
        if(!PostMessageW(h,0x100,new IntPtr(vk),new IntPtr(lp)))throw new Exception("Key down failed");
        Check(h,pid);
        if(!PostMessageW(h,0x101,new IntPtr(vk),new IntPtr(lp|unchecked((int)0xc0000000))))throw new Exception("Key up failed");
    }
    public static void Pointer(IntPtr h,uint pid,int x,int y,int notches,bool click){
        var r=Bounds(h,pid);
        if(x<0||x>=r.right||y<0||y>=r.bottom)throw new Exception("Point outside test client");
        int lp=(y<<16)|(x&65535);
        Send(h,pid,0x200,0,lp);
        if(click){Send(h,pid,0x201,1,lp);Send(h,pid,0x202,0,lp);}
        if(notches!=0){
            var p=new Point{x=x,y=y};
            if(!ClientToScreen(h,ref p))throw new Exception("Invalid wheel position");
            Send(h,pid,0x20a,(120*notches)<<16,(p.y<<16)|(p.x&65535));
        }
    }
}
"@
}
$root=Split-Path -Parent $PSScriptRoot
$run=Join-Path $root ("target\ui-tests\"+[guid]::NewGuid().ToString('N'))
$profileDir=Join-Path $run 'fixture'
$local=Join-Path $profileDir 'AppData\Local'
foreach($relative in 'AppData\Local\npm-cache\_logs\debug.log','AppData\Local\NuGet\v3-cache\sample.dat','Downloads\keep.txt','source\repos\sample\target\keep.png','AppData\Local\Temp\keep.txt','Apple\MobileSync\Backup\keep.txt'){
    $file=Join-Path $profileDir $relative
    New-Item -Path $file -ItemType File -Force | Out-Null
    [IO.File]::WriteAllText($file,'fixture')
    [IO.File]::SetLastWriteTime($file,(Get-Date).AddDays(-45))
}
function Save-PooCapture([string]$Name){
    Start-Sleep -Milliseconds 330
    $rect=[PooTestWindow]::Bounds($handle,$child.Id)
    $bitmap=[Drawing.Bitmap]::new($rect.right,$rect.bottom,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $graphics=[Drawing.Graphics]::FromImage($bitmap)
    try {
        $dc=$graphics.GetHdc()
        try {[PooTestWindow]::Capture($handle,$child.Id,$dc)} finally {$graphics.ReleaseHdc($dc)}
        $colors=[Collections.Generic.HashSet[int]]::new()
        for($x=0;$x -lt $rect.right;$x+=11){
            for($y=0;$y -lt $rect.bottom;$y+=11){[void]$colors.Add($bitmap.GetPixel($x,$y).ToArgb())}
        }
        if($colors.Count -lt 6){throw 'Blank window capture. No desktop fallback.'}
        $bitmap.Save((Join-Path $run "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    } finally {$graphics.Dispose();$bitmap.Dispose()}
}
$exe=Join-Path $root 'target\debug\poo-windows.exe'
if($Portable){
    $exe=Join-Path $run 'Poo.exe'
    Copy-Item -LiteralPath (Join-Path $root 'target\release\poo-windows.exe') -Destination $exe
}
$start=[Diagnostics.ProcessStartInfo]::new($exe)
if($Portable){
    $start.WorkingDirectory=$run
    $start.EnvironmentVariables['PATH']="$env:SystemRoot\System32;$env:SystemRoot"
    foreach($key in @($start.EnvironmentVariables.Keys)){
        if($key -match '^(CARGO|RUST|VCTools|VSINSTALL)'){$start.EnvironmentVariables.Remove($key)}
    }
}
$start.UseShellExecute=$false
$start.CreateNoWindow=$true
$start.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
$start.EnvironmentVariables['POO_WINDOW_TEST']='1'
# Other scales are emulated inside the test process, so the monitor and system settings stay as they are.
if($ScalePercent -ne 100){$start.EnvironmentVariables['POO_TEST_DPI']=[string](96*$ScalePercent/100)}
$start.EnvironmentVariables['USERPROFILE']=$profileDir
$start.EnvironmentVariables['LOCALAPPDATA']=$local
$child=$null
$oldDpi=[PooTestWindow]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
try{
    $child=[Diagnostics.Process]::Start($start)
    $deadline=(Get-Date).AddSeconds(25)
    do{
        Start-Sleep -Milliseconds 100
        if($child.HasExited -or (Get-Date) -gt $deadline){throw 'No isolated Poo window'}
        $handle=[PooTestWindow]::Find($child.Id)
    }while($handle -eq [IntPtr]::Zero)
    [PooTestWindow]::ShowBehind($handle,$child.Id)
    Start-Sleep -Milliseconds 900
    Write-Output $run
    Save-PooCapture 'overview'
    $r=[PooTestWindow]::Bounds($handle,$child.Id)
    $scale=[PooTestWindow]::GetDpiForWindow($handle)/96.0
    if($ScalePercent -ne 100){
        $scale=$ScalePercent/100
        if($r.right -lt 1200*$scale){throw "Emulated $ScalePercent% scale was not applied: $($r.right) px wide"}
    }
    function Send-PooPointer([int]$Right,[int]$Top,[int]$Wheel=0,[bool]$Click=$false){
        [PooTestWindow]::Pointer($handle,$child.Id,[int]($r.right-$Right*$scale),[int]($Top*$scale),$Wheel,$Click)
    }
    Send-PooPointer 61 58 0 $true
    Save-PooCapture 'ask'
    Send-PooPointer 61 58 0 $true
    Start-Sleep -Milliseconds 250
    Send-PooPointer 184 125 0 $true
    Save-PooCapture 'plans'
    Send-PooPointer 184 125 0 $true
    Start-Sleep -Milliseconds 250
    Send-PooPointer 87 125 0 $true
    Save-PooCapture 'preview'
    [PooTestWindow]::Key($handle,$child.Id,0x1b)
    Save-PooCapture 'cancel'
    Send-PooPointer 202 420 -4
    Save-PooCapture 'scroll'
    function Test-ChangedCapture($a,$b){
        if((Get-FileHash (Join-Path $run "$a.png")).Hash -eq (Get-FileHash (Join-Path $run "$b.png")).Hash){
            throw "No visual change between $a and $b"
        }
    }
    Test-ChangedCapture overview ask
    Test-ChangedCapture overview plans
    Test-ChangedCapture preview cancel
    Test-ChangedCapture cancel scroll
    $logs=Join-Path $local 'npm-cache\_logs\debug.log'
    $cache=Join-Path $local 'NuGet\v3-cache\sample.dat'
    if(!(Test-Path $logs) -or !(Test-Path $cache)){throw 'Cancel changed a fixture'}
    Send-PooPointer 202 420 12
    Start-Sleep -Milliseconds 450
    Send-PooPointer 87 125 0 $true
    Save-PooCapture 'confirm'
    if((Get-FileHash (Join-Path $run 'preview.png')).Hash -ne (Get-FileHash (Join-Path $run 'confirm.png')).Hash){
        throw 'Expected the identical isolated preview before confirmation'
    }
    [PooTestWindow]::Pointer($handle,$child.Id,[int](420*$scale),[int](179*$scale),0,$true)
    Start-Sleep -Milliseconds 900
    Save-PooCapture 'result'
    if((Test-Path $logs) -or (Test-Path $cache)){throw 'Fixture cleanup did not finish'}
    # The result card stays until it is dismissed. Enter closes it like Done.
    [PooTestWindow]::Key($handle,$child.Id,0x0d)
    Save-PooCapture 'after'
    Test-ChangedCapture result after
    if(@(Get-ChildItem $profileDir -Recurse -File -Filter 'keep.*').Count -ne 4){throw 'Protected fixture missing'}
    # Whole-folder removal: Review, Remove, Cancel, then Remove and confirm on the fixture Temp.
    $temp=Join-Path $local 'Temp\keep.txt'
    Send-PooPointer 43 310 0 $true
    Save-PooCapture 'details'
    Send-PooPointer 84 392 0 $true
    Save-PooCapture 'remove'
    Test-ChangedCapture details remove
    [PooTestWindow]::Key($handle,$child.Id,0x1b)
    Save-PooCapture 'remove-cancel'
    Test-ChangedCapture remove remove-cancel
    if(!(Test-Path $temp)){throw 'Cancel removed the fixture Temp file'}
    Send-PooPointer 43 310 0 $true
    Start-Sleep -Milliseconds 250
    Send-PooPointer 84 392 0 $true
    Start-Sleep -Milliseconds 250
    [PooTestWindow]::Pointer($handle,$child.Id,[int](445*$scale),[int](232*$scale),0,$true)
    Start-Sleep -Milliseconds 900
    Save-PooCapture 'removed'
    [PooTestWindow]::Key($handle,$child.Id,0x0d)
    if(Test-Path $temp){throw 'Fixture Temp removal did not finish'}
    if(!(Test-Path (Split-Path $temp))){throw 'The Temp folder itself must stay'}
    if(@(Get-ChildItem $profileDir -Recurse -File -Filter 'keep.*').Count -ne 3){throw 'Removal touched another folder'}
    $history=Get-Content -LiteralPath (Join-Path $local 'Poo\cleanup.tsv')
    if($history.Count -ne 2 -or $history[0] -notmatch '\tClean\t2\t0\t' -or $history[1] -notmatch '\tRemove\t1\t0\t'){
        throw 'Unexpected cleanup history in fixture'
    }
    Send-PooPointer 177 58 0 $true
    Save-PooCapture 'history'
    Test-ChangedCapture removed history
    Send-PooPointer 177 58 0 $true
    # Browse: keyboard selection, details panel, Escape, filter chips and collapsing a group.
    function Send-PooLeft([int]$Left,[int]$Top,[int]$Wheel=0,[bool]$Click=$false){
        [PooTestWindow]::Pointer($handle,$child.Id,[int]($Left*$scale),[int]($Top*$scale),$Wheel,$Click)
    }
    Send-PooLeft 68 133 0 $true
    Save-PooCapture 'browse'
    [PooTestWindow]::Key($handle,$child.Id,0x28)
    Save-PooCapture 'browse-select'
    Test-ChangedCapture browse browse-select
    [PooTestWindow]::Key($handle,$child.Id,0x23)
    Save-PooCapture 'browse-end'
    Test-ChangedCapture browse-select browse-end
    [PooTestWindow]::Key($handle,$child.Id,0x1b)
    Save-PooCapture 'browse-escape'
    Test-ChangedCapture browse-end browse-escape
    Send-PooLeft 636 109 0 $true
    Save-PooCapture 'browse-filter'
    Test-ChangedCapture browse-escape browse-filter
    Send-PooLeft 326 109 0 $true
    Start-Sleep -Milliseconds 250
    Send-PooLeft 360 153 0 $true
    Save-PooCapture 'browse-collapse'
    Test-ChangedCapture browse-escape browse-collapse
    Send-PooLeft 360 153 0 $true
    Save-PooCapture 'browse-expand'
    if((Get-FileHash (Join-Path $run 'browse-escape.png')).Hash -ne (Get-FileHash (Join-Path $run 'browse-expand.png')).Hash){
        throw 'Expanding the group did not restore the list'
    }
    if(@(Get-ChildItem $profileDir -Recurse -File -Filter 'keep.*').Count -ne 3){throw 'Browse changed a fixture'}
} finally {
    if($child -and !$child.HasExited){$child.Kill();$child.WaitForExit()}
    if($oldDpi -ne [IntPtr]::Zero){[void][PooTestWindow]::SetThreadDpiAwarenessContext($oldDpi)}
}
