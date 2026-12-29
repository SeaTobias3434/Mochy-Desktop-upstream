param([Parameter(Mandatory)][string]$Installer,[Parameter(Mandatory)][string]$ExpectedPlayer,
      [ValidateSet('x64','x86')][string]$Arch)
$ErrorActionPreference='Stop'
function Test-MochyFile([byte[]]$b,$name){
 $peOffset=[BitConverter]::ToInt32($b,60)
 $machine=if($Arch -eq 'x86'){332}else{34404}
 if([BitConverter]::ToUInt16($b,$peOffset+4) -ne $machine){throw "Expected $Arch in $name"}
}
function Read-Bytes($stream){
 $ms=[IO.MemoryStream]::new()
 try{$stream.CopyTo($ms);return ,$ms.ToArray()}finally{$stream.Dispose();$ms.Dispose()}
}
function Read-Resource([byte[]]$bytes,$name){
 $pe=[System.Reflection.PortableExecutable.PEReader]::new([IO.MemoryStream]::new($bytes))
 try{
   $md=[System.Reflection.Metadata.PEReaderExtensions]::GetMetadataReader($pe)
   $rva=$pe.PEHeaders.CorHeader.ResourcesDirectory.RelativeVirtualAddress
   $section=$pe.PEHeaders.SectionHeaders | Where-Object {$rva -ge $_.VirtualAddress -and $rva -lt ($_.VirtualAddress+$_.SizeOfRawData)}
   foreach($handle in $md.ManifestResources){
    $entry=$md.GetManifestResource($handle)
    if($md.GetString($entry.Name) -ne $name){continue}
    $at=[int]($section.PointerToRawData+$rva-$section.VirtualAddress+$entry.Offset)
    $size=[BitConverter]::ToInt32($bytes,$at)
    $result=[byte[]]::new($size)
    [Array]::Copy($bytes,$at+4,$result,0,$size)
    return ,$result
   }
   throw "Missing resource $name"
 }finally{$pe.Dispose()}
}
function Read-Entry([byte[]]$bytes,$name){
 $z=[IO.Compression.ZipArchive]::new([IO.MemoryStream]::new($bytes))
 try{
 $item=$z.Entries|Where-Object {$_.FullName.Replace('\','/') -eq $name}
 return ,(Read-Bytes $item.Open())
 }finally{$z.Dispose()}
}
function Digest([byte[]]$bytes){[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))}

$raw=[IO.File]::ReadAllBytes((Resolve-Path $Installer).Path)
Test-MochyFile $raw 'Installer'
$hostBytes=Read-Entry (Read-Resource $raw package) 'Host.exe'
Test-MochyFile $hostBytes 'Setup/Host.exe'
$gz=Read-Resource $hostBytes player
$playerBytes=Read-Bytes ([IO.Compression.GzipStream]::new([IO.MemoryStream]::new($gz),[IO.Compression.CompressionMode]::Decompress))
Test-MochyFile $playerBytes 'Mochy.exe'
if($ExpectedPlayer -and (Digest $playerBytes) -ne $ExpectedPlayer){throw 'Unexpected player'}
$removeBytes=Read-Resource $hostBytes remove
Test-MochyFile $removeBytes 'Uninstall.exe'
$inner=Read-Entry (Read-Resource $removeBytes package) 'Host.exe'
Test-MochyFile $inner 'Removal/Host.exe'
$components=Read-Resource $hostBytes components
Test-MochyFile (Read-Entry $components 'tools/mochy-mcp.exe') 'MCP'
Test-MochyFile (Read-Entry (Read-Resource $raw package) 'WebView2Loader.dll') 'Setup loader'
Test-MochyFile (Read-Entry (Read-Resource $removeBytes package) 'WebView2Loader.dll') 'Removal loader'
