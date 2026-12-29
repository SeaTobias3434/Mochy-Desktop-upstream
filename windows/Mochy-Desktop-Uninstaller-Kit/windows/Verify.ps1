$ErrorActionPreference='Stop'
$root=Split-Path (Split-Path $PSScriptRoot)
function Read-Bytes($stream){
 $ms=[IO.MemoryStream]::new()
 try{$stream.CopyTo($ms);return ,$ms.ToArray()}finally{$stream.Dispose();$ms.Dispose()}
}
function Read-Resource([byte[]]$bytes,$name){
 $asm=[Reflection.Assembly]::Load($bytes)
 return ,(Read-Bytes $asm.GetManifestResourceStream($name))
}
function Read-Entry([byte[]]$bytes,$name){
 $z=[IO.Compression.ZipArchive]::new([IO.MemoryStream]::new($bytes))
 try{
 $item=$z.Entries|Where-Object {$_.FullName.Replace('\','/') -eq $name}
 return ,(Read-Bytes $item.Open())
 }finally{$z.Dispose()}
}
function Digest([byte[]]$bytes){[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))}
foreach($version in 'R4','R5'){
 $file="$root/Entregas/Mochy-Desktop-1.0.8-Instalador-$version-x64.exe"
 $raw=[IO.File]::ReadAllBytes($file)
 "$version $(Digest $raw)"
 $installer=Read-Entry (Read-Resource $raw package) 'Host.exe'
 $gz=Read-Resource $installer player
 $hash=Digest (Read-Bytes ([IO.Compression.GzipStream]::new([IO.MemoryStream]::new($gz),[IO.Compression.CompressionMode]::Decompress)))
 "Mochy.exe $hash"
 if($version -eq 'R4'){$ref=$hash;continue}
 if($ref -ne $hash){throw 'Player changed'}
 $exe=Read-Resource $installer remove
 "Uninstall.exe $(Digest $exe)"
 $inner=Read-Resource $exe package
 $engine=Read-Entry $inner 'Host.exe'
 if([Text.Encoding]::Unicode.GetString($engine).Contains('MochyQA-')){throw 'QA'}
 foreach($clip in 'farewell.mp4','greet-loop.mp4','progress-loop.mp4'){
   $video=Read-Entry $inner "web/assets/mascot/$clip"
   if((Digest $video) -ne (Get-FileHash "$PSScriptRoot/../assets/mascot/$clip").Hash){throw $clip}
   "$clip OK"
 }
}
