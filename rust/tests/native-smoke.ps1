$ErrorActionPreference='Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$qa = Join-Path $repo ("rust\target\qa\smoke-"+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $qa | Out-Null
$env:INKDOWN_RUST_HOME=$qa
$env:TEMP=$qa; $env:TMP=$qa
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public class NativeQA {
public static bool Own(IntPtr h,int id) {int p; GetWindowThreadProcessId(h,out p); return p==id;}
public static IntPtr FindOwned(int id) {
    return FindOther(id,IntPtr.Zero);
}
public static IntPtr FindOther(int id,IntPtr excluded) {
    IntPtr h=IntPtr.Zero;
    while((h=FindWindowEx(IntPtr.Zero,h,"InkdownRustWindow",IntPtr.Zero))!=IntPtr.Zero)
       if(h!=excluded && Own(h,id)) return h;
    return IntPtr.Zero;
}
[DllImport("user32.dll")]static extern IntPtr GetMenu(IntPtr h);
[DllImport("user32.dll")]static extern IntPtr GetSubMenu(IntPtr h,int pos);
[DllImport("user32.dll")]static extern int GetMenuItemCount(IntPtr h);
[DllImport("user32.dll")]static extern int GetMenuItemID(IntPtr h,int pos);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern int GetMenuStringW(IntPtr h,uint key,StringBuilder text,int max,uint flag);
[DllImport("user32.dll")]static extern int GetWindowLongW(IntPtr h,int i);
public static bool ReadOnly(IntPtr h){return (GetWindowLongW(h,-16)&0x800)!=0;}
public static bool Shown(IntPtr h){return (GetWindowLongW(h,-16)&0x10000000)!=0;}
public static bool ViewCommand(IntPtr h,string keys) {
 var m=GetSubMenu(GetMenu(h),4);
 for(int i=0;i<GetMenuItemCount(m);i++){
   var s=new StringBuilder(512);
   GetMenuStringW(m,(uint)i,s,512,0x400);
   if(s.ToString().EndsWith("\t"+keys,StringComparison.OrdinalIgnoreCase)){
     return PostMessageW(h,273,(IntPtr)GetMenuItemID(m,i),IntPtr.Zero);
   }
 }
 return false;
}

public static bool ChooseNextTheme(IntPtr h){
 var m=GetSubMenu(GetMenu(h),4);
 for(int i=0;i<GetMenuItemCount(m);i++){
   var s=new StringBuilder(512);
   GetMenuStringW(m,(uint)i,s,512,0x400);
   if(s.ToString().Contains("\u9009\u62e9\u4e3b\u9898") || s.ToString().Contains("Choose theme")){
     return PostMessageW(h,273,(IntPtr)GetMenuItemID(m,i),IntPtr.Zero)
         && PostMessageW(h,256,(IntPtr)40,IntPtr.Zero)
         && PostMessageW(h,256,(IntPtr)13,IntPtr.Zero);
   }
 }
 return false;
}
public static bool RecentHas(IntPtr h,string name){
 var m=GetSubMenu(GetMenu(h),0);
 for(int i=0;i<GetMenuItemCount(m);i++){
    var sub=GetSubMenu(m,i);
    if(sub==IntPtr.Zero)continue;
    for(int j=0;j<GetMenuItemCount(sub);j++){
        var s=new StringBuilder(2048);
        GetMenuStringW(sub,(uint)j,s,2048,0x400);
        if(s.ToString().Contains(name))return true;
    }
 }
 return false;
}
public static bool MoveCurrent(IntPtr h) {
 var m=GetSubMenu(GetMenu(h),0);
 for(int i=0;i<GetMenuItemCount(m);i++){
   var s=new StringBuilder(512);
   GetMenuStringW(m,(uint)i,s,512,0x400);
   if(s.ToString().Contains("\u5728\u65b0\u7a97\u53e3\u6253\u5f00") || s.ToString().Contains("Open in new window")){
     return PostMessageW(h,273,(IntPtr)GetMenuItemID(m,i),IntPtr.Zero);
   }
 }
 return false;
}
[DllImport("user32.dll")]public static extern bool IsWindow(IntPtr h);
[DllImport("user32.dll")]public static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
[DllImport("user32.dll")]public static extern IntPtr GetWindow(IntPtr h,int cmd);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetClassName(IntPtr h,StringBuilder name,int len);
public static string Inspect(IntPtr h){
 int p;GetWindowThreadProcessId(h,out p);
 var b=new StringBuilder(128);GetClassName(h,b,128);
 return p+" "+b+" "+h+" visible "+IsWindowVisible(h)+" len "+send(h,14,0,0);
}

[DllImport("user32.dll")]public static extern IntPtr FindWindowEx(IntPtr h, IntPtr after, string c, IntPtr s);
[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]public static extern IntPtr SendMessageW(IntPtr h, uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr SendMessageW(IntPtr h, uint m,IntPtr w,StringBuilder l);
[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h, uint m,IntPtr w,IntPtr l);
public static string Text(IntPtr h) {var s=new StringBuilder(600000);SendMessageW(h,13,(IntPtr)s.Capacity,s);return s.ToString();}
public static int send(IntPtr h,int m,int w,int l){return (int)SendMessageW(h,(uint)m,(IntPtr)w,(IntPtr)l);}
}
'@
$exe=(Resolve-Path -LiteralPath (Join-Path $repo '.\rust\dist\Inkdown-Rust.exe')).Path
$sample=(Resolve-Path -LiteralPath (Join-Path $repo 'examples\comprehensive-test.md')).Path
$demo=(Resolve-Path -LiteralPath (Join-Path $repo 'examples\demo.md')).Path

$expected=(Get-FileHash -LiteralPath (Join-Path $repo 'rust\target\release\inkdown.exe')).Hash
if((Get-FileHash -LiteralPath $exe).Hash -ne $expected){throw 'Expected the locally compiled binary'}
$before=(Get-FileHash -LiteralPath $sample).Hash
$owned = [System.Collections.Generic.List[System.Diagnostics.Process]]::new()
function Start-TestReader([string[]]$Parameters){
    $launch=@{}
    if($Parameters.Count){$launch.ArgumentList=@($Parameters|ForEach-Object {'"'+$_+'"'})}
    $proc=Start-Process -FilePath $exe @launch -WindowStyle Hidden -PassThru -RedirectStandardError (Join-Path $qa ("native-"+$owned.Count+".log"))
    $owned.Add($proc)
    return $proc
}
function Wait-TestReader($proc,[string]$title){
    $limit=[Diagnostics.Stopwatch]::StartNew()
    while($limit.ElapsedMilliseconds -lt 15000){
        if($proc.HasExited){throw "Unexpected exit $($proc.ExitCode)"}
        $handle=[NativeQA]::FindOwned($proc.Id)
        if($handle -ne [IntPtr]::Zero){
            if([NativeQA]::IsWindowVisible($handle)){throw 'Expected a hidden QA process'}
            if([NativeQA]::Text($handle).Contains($title)){return $handle}
        }
        Start-Sleep -Milliseconds 50
    }
    throw "Window timeout $title"
}
function Test-SavedChoices($handle,$ownerId,$theme,$zoom,$wheel) {
    if(![NativeQA]::Own($handle,$ownerId) -or ![NativeQA]::ChooseNextTheme($handle)) {throw 'Theme menu missing'}
    if(![NativeQA]::PostMessageW($handle,522,[IntPtr](($wheel -shl 16) -bor 8),[IntPtr]::Zero)){throw 'Wheel command failed'}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        Start-Sleep -Milliseconds 85
        $profile=Join-Path $qa 'InkdownRust\preferences.json'
        if(Test-Path -LiteralPath $profile){
            $data=[IO.File]::ReadAllText($profile)|ConvertFrom-Json
            if($data.options.theme -eq $theme -and $data.zoom -eq $zoom -and $data.recent.Count -eq 2){return}
        }
    }while($watch.ElapsedMilliseconds -lt 6000)
    throw "Theme, zoom or history missing. Expected theme $theme zoom $zoom. Got $($data.options.theme) $($data.zoom) $($data.recent.Count)"
}
function Get-Editors([IntPtr]$root){
    $child=[NativeQA]::GetWindow($root,5)
    while($child -ne [IntPtr]::Zero){
        if([NativeQA]::Inspect($child).Contains("RICHEDIT50W")){ $child }
        $child=[NativeQA]::GetWindow($child,2)
    }
}
try{
    $t=[Diagnostics.Stopwatch]::StartNew()
    $primary=Start-TestReader @($demo)
    $h=Wait-TestReader $primary "demo.md"
    "Demo main window with title at $($t.ElapsedMilliseconds) ms (hidden)"
    if(@(Get-Editors $h).Count -ne 2){throw 'Missing first tab'}
    $other=Start-TestReader @($sample)
    if(!$other.WaitForExit(12000) -or $other.ExitCode -ne 0){throw "Forwarded process did not exit normally"}
    $h=Wait-TestReader $primary "comprehensive-test.md"
    Start-Sleep -Milliseconds 1400
    $children=@(Get-Editors $h)
    if($children.Count -ne 4){throw "Expected two tabs with four RichEdit controls"}
    $containsTitle=@($children|Where-Object {[NativeQA]::Text($_).Contains('PlantUML')})
    if($containsTitle.Count -ne 1){throw "Expected one lazy rendered sample, found $($containsTitle.Count)"}
    $view=$containsTitle[0]
    if(![NativeQA]::ReadOnly($view) -or ![NativeQA]::Shown($view)){throw 'Initial reading view is not protected'}
    if(![NativeQA]::Own($h,$primary.Id) -or ![NativeQA]::ViewCommand($h,'Ctrl+Alt+P')){throw 'Source preview command missing'}
    $reported=$false
    $expectedText=[IO.File]::ReadAllText($sample).Replace([string][char]13,'')
    $limit=[Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 45
        $source=@($children|Where-Object {[NativeQA]::Text($_).Replace([string][char]13,'') -ceq $expectedText})
        # WM_SETREDRAW briefly hides the preview while streaming the resized
        # document. Check protection throughout, wait for both panes to appear.
        $shown=[NativeQA]::Shown($view)
        if(![NativeQA]::ReadOnly($view)){throw "Split preview became editable at $($limit.ElapsedMilliseconds) ms"}
        $ready=$source.Count -eq 1 -and [NativeQA]::Shown($source[0]) -and $shown
        if(!$ready -and !$reported){$reported=$true; "Split at $($limit.ElapsedMilliseconds) ms, exact sources=$($source.Count), preview visible=$shown, read-only=True"}
    }while(!$ready -and $limit.ElapsedMilliseconds -lt 7000)
    if($source.Count -ne 1 -or ![NativeQA]::Shown($source[0]) -or [NativeQA]::ReadOnly($source[0])){throw 'Visible editable source differs from the file'}
    if(![NativeQA]::Shown($view) -or ![NativeQA]::ReadOnly($view)){throw 'Split preview must stay read-only'}
    $previous='split'
    foreach($mode in @('source','read','edit','read')){
        $key=if($mode -eq 'source' -or $previous -eq 'source'){'Ctrl+/'}else{'Ctrl+R'}
        if(![NativeQA]::Own($h,$primary.Id) -or ![NativeQA]::ViewCommand($h,$key)){throw "View command missing $key"}
        $limit=[Diagnostics.Stopwatch]::StartNew()
        do{
            Start-Sleep -Milliseconds 45
            $ok=[NativeQA]::Shown($source[0]) -eq ($mode -eq 'source') -and [NativeQA]::Shown($view) -eq ($mode -ne 'source') -and [NativeQA]::ReadOnly($view) -eq ($mode -ne 'edit')
        }while(!$ok -and $limit.ElapsedMilliseconds -lt 6500)
        if(!$ok){throw "Native controls failed to enter $mode"}
        $previous=$mode
    }
    'OK: lazy startup, exact UTF-8 source, split view, source-only, editing and read-only lock'
    # Synchronous wheel messages bypass the normal GetMessageW loop.
    foreach($item in @(@($view,120,110),@($h,-120,100))){
        if(![NativeQA]::Own($item[0],$primary.Id)){throw 'Lost ownership of wheel target'}
        [void][NativeQA]::send($item[0],522,(($item[1] -shl 16) -bor 8),0)
        $limit=[Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 80
            $saved=[IO.File]::ReadAllText((Join-Path $qa 'InkdownRust\preferences.json'))|ConvertFrom-Json
        }while($saved.zoom -ne $item[2] -and $limit.ElapsedMilliseconds -lt 6000)
        if($saved.zoom -ne $item[2]){throw "Direct Ctrl+wheel failed, expected $($item[2]), got $($saved.zoom)"}
    }
    'OK: direct Ctrl+wheel through the reader and the frame'
    Test-SavedChoices $h $primary.Id 1 110 120
    $third=Start-TestReader @('--new-window',$sample)
    $h2=Wait-TestReader $third "comprehensive-test.md"
    if($h2 -eq $h -or @(Get-Editors $h2).Count -ne 2){throw 'Expected a detached document'}
    $repeat=Start-TestReader @($demo)
    if(!$repeat.WaitForExit(9000) -or $repeat.ExitCode -ne 0){throw "Repeated document failed to forward"}
    $h=Wait-TestReader $primary "demo.md"
    if(@(Get-Editors $h).Count -ne 4){throw 'Existing file was duplicated'}
    'OK: native document view, second launch, independent window and duplicate-file routing'
    if(![NativeQA]::MoveCurrent($h)){throw 'New-window menu missing'}
    $limit=[Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 65
        $detached=[NativeQA]::FindOther($primary.Id,$h)
        if($detached -ne [IntPtr]::Zero -and [NativeQA]::IsWindowVisible($detached)){throw 'New QA window should be hidden'}
        $moved=($detached -ne [IntPtr]::Zero -and [NativeQA]::Text($detached).Contains("demo.md") -and [NativeQA]::Text($h).Contains("comprehensive-test.md"))
    }while(!$moved -and $limit.ElapsedMilliseconds -lt 12000)
    if(!$moved -or @(Get-Editors $h).Count -ne 2 -or @(Get-Editors $detached).Count -ne 2){throw 'Tab move was not completed'}
    if(![NativeQA]::Own($h,$primary.Id)){throw 'Lost primary window'}
    [void][NativeQA]::PostMessageW($h,16,0,0)
    while([NativeQA]::IsWindow($h) -and $limit.ElapsedMilliseconds -lt 16000){Start-Sleep -Milliseconds 50}
    if([NativeQA]::IsWindow($h) -or $primary.HasExited -or ![NativeQA]::Own($detached,$primary.Id) -or ![NativeQA]::Text($detached).Contains("demo.md")){throw 'Detached tab lost after primary closed'}
    'OK: menu move, isolated controls, detached window remains open after primary closes'
    if(![NativeQA]::Own($detached,$primary.Id)){throw 'Lost ownership of detached test window'}
    [void][NativeQA]::PostMessageW($detached,16,0,0)
    if(!$primary.WaitForExit(8000)){throw 'Primary process failed to stop'}
    $restarted=Start-TestReader @($demo)
    $r=Wait-TestReader $restarted 'demo.md'
    if(![NativeQA]::RecentHas($r,'comprehensive-test.md')){throw 'Missing file from recent submenu after restart'}
    Test-SavedChoices $r $restarted.Id 2 100 -120
    'OK: after restart recent menu, theme selection and Ctrl+wheel persisted'
    if(@(Get-Editors $r).Count -ne 2){throw 'Opening a file must defer the previous session'}
    if(![NativeQA]::Own($r,$restarted.Id)){throw 'Lost ownership of the restarted window'}
    [void][NativeQA]::PostMessageW($r,16,0,0)
    if(!$restarted.WaitForExit(8000)){throw 'Restarted test reader failed to stop'}
    $saved=[IO.File]::ReadAllText((Join-Path $qa 'InkdownRust\preferences.json'))|ConvertFrom-Json
    if($saved.session.Count -ne 2){throw "Expected both documents retained after file launch, got $($saved.session.Count)"}
    $cold=Start-TestReader @()
    $coldWindow=Wait-TestReader $cold 'demo.md'
    $limit=[Diagnostics.Stopwatch]::StartNew()
    while(@(Get-Editors $coldWindow).Count -ne 4 -and $limit.ElapsedMilliseconds -lt 6000){Start-Sleep -Milliseconds 60}
    if(@(Get-Editors $coldWindow).Count -ne 4 -or ![NativeQA]::Text($coldWindow).Contains('demo.md')){throw 'Missing restored tabs or wrong active document'}
    if(![NativeQA]::RecentHas($coldWindow,'demo.md') -or ![NativeQA]::RecentHas($coldWindow,'comprehensive-test.md')){throw 'Recent menu failed on no-argument restart'}
    'OK: no-argument launch restored both tabs, active document and recent menu after opening a file directly'
}finally{
    foreach($proc in $owned){
        if($proc.HasExited){continue}
        $handle=[NativeQA]::FindOwned($proc.Id)
        if($handle -ne [IntPtr]::Zero -and [NativeQA]::Own($handle,$proc.Id)){
            [void][NativeQA]::PostMessageW($handle,16,0,0)
        }
        if(!$proc.WaitForExit(5000)){
            if(!$proc.HasExited){$proc.Kill()}
            Write-Warning "QA process $($proc.Id) did not close"
        }
    }
}
foreach($proc in $owned){if($proc.ExitCode -ne 0){throw "Exit code $($proc.ExitCode)"}}
if(!(Test-Path -LiteralPath "$qa\InkdownRust\preferences.json")){throw "Snapshot missing"}
if($before -ne (Get-FileHash -LiteralPath $sample).Hash){throw 'Sample unexpectedly changed'}
'OK: isolated profile, normal exit, sample unchanged'
