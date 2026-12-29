param([switch]$Test,[string]$Player,[Alias('Output')][string]$OutputFile,
      [string]$Version,[switch]$PrepareSdk)
$ErrorActionPreference='Stop'
$kit=Split-Path $PSScriptRoot
$root=Split-Path (Split-Path $kit)
if(!$Player){$Player="$root/native/target/release/mochy-native.exe"}
if(!$PrepareSdk){
 $playerPath=(Resolve-Path $Player).Path
 if($OutputFile){$OutputFile=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputFile)}
 if(!$Version){
  if((Get-Content "$root/native/Cargo.toml" -Raw) -notmatch '(?m)^version\s*=\s*"([^"]+)"'){throw 'Missing Cargo version'}
  $Version=$Matches[1]
 }
 $Version=$Version.Trim() -replace '^v',''
 if($Version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?(?:[-+][0-9A-Za-z.+-]+)?$'){throw 'Invalid version'}
 $assemblyVersion=(1..4 | ForEach-Object {[int]$Matches[$_]}) -join '.'
 [byte[]]$header=Get-Content -LiteralPath $playerPath -AsByteStream -TotalCount 1024
 $arch=switch([BitConverter]::ToUInt16($header,[BitConverter]::ToInt32($header,60)+4)){
  332 {'x86'}
  34404 {'x64'}
  default {throw 'Expected a Windows x86 or x64 player'}
 }
}
$scratch=$null
Push-Location $PSScriptRoot
try{
$csc="$env:windir/Microsoft.NET/Framework64/v4.0.30319/csc.exe"
if(!(Test-Path sdk)){
 curl.exe -fsSL https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.2903.40/microsoft.web.webview2.1.0.2903.40.nupkg -o sdk.zip
 if((Get-FileHash sdk.zip).Hash -ne 'EF128016DD1E51C59178C827ED5B8AA3322C57AFA8675D930F8109505542AD74'){throw 'SDK'}
 Expand-Archive sdk.zip sdk
}
if($PrepareSdk){return}
$sdk=Join-Path $PSScriptRoot 'sdk'
# Keep generated resources separate from earlier builds and the source tree.
$scratch=(New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot ("build-"+[guid]::NewGuid().ToString('N')))).FullName
Copy-Item Bootstrap.cs,Engine.cs,Product.cs,Host.cs,Tests.cs,native.css,bridge.js $scratch
Set-Location -LiteralPath $scratch
$id=if($Test){"MochyQA-"+[guid]::NewGuid().ToString('N')}else{''}
$folder=if($Test){Join-Path $PSScriptRoot "qa-$arch"}else{'dist'}
$out=(New-Item -ItemType Directory -Force $folder).FullName
$web=(New-Item -ItemType Directory -Force "$out/web").FullName
$lib="$sdk/lib/net462"
foreach($dll in "$lib/Microsoft.Web.WebView2.Core.dll","$lib/Microsoft.Web.WebView2.WinForms.dll","$sdk/runtimes/win-$arch/native/WebView2Loader.dll"){
 if((Get-AuthenticodeSignature $dll).Status -ne 'Valid'){throw $dll}
 Copy-Item $dll $out
}
Copy-Item "$sdk/LICENSE.txt" "$out/WebView2-LICENSE.txt"
Copy-Item "$sdk/NOTICE.txt" "$out/WebView2-NOTICE.txt"
Copy-Item "$kit/assets","$kit/src" $web -Recurse -Force
Copy-Item bridge.js $web
(Get-Content "$kit/index.html" -Raw).Replace('<head>',('<head><meta http-equiv="Content-Security-Policy" content="default-src ''self''; object-src ''none''; base-uri ''none''; connect-src ''none''; frame-src ''none''; style-src ''self'' ''unsafe-inline''"><script src="bridge.js"></script>'))|Set-Content "$web/index.html" -Encoding utf8NoBOM
(Get-Content "$kit/styles.css" -Raw)+"\n".Replace('\n',[Environment]::NewLine)+(Get-Content native.css -Raw)|Set-Content "$web/styles.css" -Encoding utf8NoBOM
$hash=(Get-FileHash $playerPath).Hash
$length=(Get-Item $playerPath).Length
# Select only runtime files from the player Cargo actually linked.
$release=Split-Path $playerPath
$depsFile=Join-Path $release 'mochy-native.d'
$deps=((Get-Content $depsFile -First 1) -replace '^.*?\.exe: ','') -split ' (?=[A-Za-z]:[\\/])'
$runtime=[ordered]@{}
$runtime['tools/mochy-mcp.exe']=Join-Path $release 'mochy-mcp.exe'
$panelSource=$PSScriptRoot
& $csc /nologo /target:winexe "/platform:$arch" "/out:$PWD/MochyYouTube.exe" "/r:$lib/Microsoft.Web.WebView2.Core.dll" "/r:$lib/Microsoft.Web.WebView2.WinForms.dll" (Join-Path $panelSource 'MochyYouTube.cs')
if($LASTEXITCODE){throw 'YouTube panel'}
$runtime['tools/MochyYouTube.exe']="$PWD/MochyYouTube.exe"
$runtime['tools/YouTube.html']="$panelSource/YouTube.html"
foreach($name in 'Microsoft.Web.WebView2.Core.dll','Microsoft.Web.WebView2.WinForms.dll','WebView2Loader.dll','WebView2-LICENSE.txt','WebView2-NOTICE.txt'){
 $runtime["tools/$name"]="$out/$name"
}
foreach($dep in $deps){
 if($dep -match '[\\/]assets[\\/]icons[\\/]([^\\/]+\.svg)$'){
  $runtime["assets/icons/$($Matches[1])"]=$dep
 }
}
if(!($runtime.Contains('assets/icons/settings.svg'))){throw 'Missing compiled icon list'}
$extraZip=Join-Path $PWD 'components.zip'
$zip=[IO.Compression.ZipArchive]::new([IO.File]::Create($extraZip),[IO.Compression.ZipArchiveMode]::Create)
$entries=try{
 foreach($item in $runtime.GetEnumerator()){
  $file=(Resolve-Path -LiteralPath $item.Value).Path
  [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$file,$item.Key)
  '{"'+$item.Key+'","'+(Get-FileHash -LiteralPath $file).Hash+'"}'
 }
}finally{$zip.Dispose()}
"static class Build {public const string Version=""$Version"",AssemblyVersion=""$assemblyVersion"",Hash=""$hash"",TestId=""$id"";public const long Length=$length; public static readonly string[,] Files=new string[,] {$($entries -join ',')};}"|Set-Content Build.cs
$src=[IO.File]::OpenRead($playerPath)
$dst=[IO.File]::Create("$PWD/player.gz")
$gz=[IO.Compression.GZipStream]::new($dst,[IO.Compression.CompressionLevel]::Fastest)
try{$src.CopyTo($gz)}finally{$gz.Dispose();$src.Dispose()}
$flags=@('/nologo','/optimize+',"/platform:$arch",'/target:winexe','/codepage:65001',"/win32icon:$root/native/assets/app-icons/icon.ico",'/r:System.Windows.Forms.dll','/r:System.Drawing.dll','/r:Microsoft.CSharp.dll','/r:System.IO.Compression.dll','/r:System.IO.Compression.FileSystem.dll')
if($Test){$flags+='/define:TEST'}
& "$root/windows/Mochy-Desktop-Uninstaller-Kit/windows/package.ps1"
if($LASTEXITCODE){throw 'Remove'}
$common=@('/r:System.Web.Extensions.dll','/resource:player.gz,player','/resource:components.zip,components','/resource:Remove.exe,remove','Build.cs','Engine.cs','Product.cs')
& $csc @flags "/out:$out/Host.exe" "/r:$lib/Microsoft.Web.WebView2.Core.dll" "/r:$lib/Microsoft.Web.WebView2.WinForms.dll" @common Host.cs
if($LASTEXITCODE){throw 'Host'}
if($Test){
 & $csc @flags /target:exe "/out:$out/Tests.exe" @common Tests.cs
 if($LASTEXITCODE){throw 'Tests'}
}else{
 $target=if($OutputFile){$OutputFile}else{"$root/Entregas/Mochy-Desktop-$Version-Bento-Setup-$arch.exe"}
 [void][IO.Directory]::CreateDirectory((Split-Path $target))
 $pack="$PWD/package-$([guid]::NewGuid()).zip"
 [IO.Compression.ZipFile]::CreateFromDirectory($out,$pack,[IO.Compression.CompressionLevel]::NoCompression,$false)
 & $csc @flags "/out:$target" "/resource:$pack,package" Bootstrap.cs Build.cs
 if($LASTEXITCODE){throw 'Bootstrap'}
 & "$PSScriptRoot/Verify-Bento.ps1" -Installer $target -ExpectedPlayer $hash -Arch $arch
 $digest=Get-FileHash $target
 "$($digest.Hash)  $([IO.Path]::GetFileName($target))" | Set-Content "$target.sha256" -Encoding ascii
 $digest|Format-List
}
}finally{
 Pop-Location
 if($scratch -and (Split-Path $scratch) -eq $PSScriptRoot -and (Split-Path $scratch -Leaf) -match '^build-[a-f0-9]{32}$'){
  Remove-Item -LiteralPath $scratch -Recurse -Force
 }
}
