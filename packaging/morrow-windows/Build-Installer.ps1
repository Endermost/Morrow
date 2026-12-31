param(
 [Parameter(Mandatory=$true)][string]$Launcher,
 [switch]$FixtureOnly, [switch]$KeepFixture, [string]$SourceRoot
)
$ErrorActionPreference='Stop'
$root=$PSScriptRoot
if(!$SourceRoot){$SourceRoot='D:\Morrow\Source'}
$srcRoot=(Resolve-Path -LiteralPath $SourceRoot).Path
$version='0.1.0-alpha.3'
$launch=(Resolve-Path -LiteralPath $Launcher).Path
if(!$FixtureOnly){
  $metadata=(Get-Item -LiteralPath $launch).VersionInfo
  if($metadata.ProductName -ne 'Morrow' -or $metadata.ProductVersion -ne $version -or $metadata.CompanyName -ne 'Endermost'){throw 'Not the expected branded release binary'}
}
$size=(Get-Item -LiteralPath $launch).Length
$sha=(Get-FileHash -LiteralPath $launch -Algorithm SHA256).Hash.ToLowerInvariant()
if($size -lt 1 -or $size -gt 256MB){throw 'Invalid payload size'}
$utf=New-Object System.Text.UTF8Encoding($false)
$stage=Join-Path $root $(if($FixtureOnly){'FixturePackaging'}else{'Packaging'})
New-Item -ItemType Directory -Path $stage -Force|Out-Null
$payload=Join-Path $stage 'PayloadInfo.cs'
[IO.File]::WriteAllText($payload,"static class PayloadInfo { public const long Size=$size; public const string Sha=`"$sha`"; }",$utf)
$gzip=Join-Path $stage 'Morrow.gz'
$input=[IO.File]::OpenRead($launch);$output=[IO.File]::Create($gzip)
try{$z=[IO.Compression.GZipStream]::new($output,[IO.Compression.CompressionLevel]::Optimal,$true);try{$input.CopyTo($z)}finally{$z.Dispose()}}finally{$input.Dispose();$output.Dispose()}
$csc='C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$src=Join-Path $root 'Setup.cs'
$ico=Join-Path $srcRoot 'crates\arctic-app\assets\morrow\morrow.ico'
$logo=Join-Path $srcRoot 'crates\arctic-app\assets\morrow\morrow-symbol-dark.png'
$license=Join-Path $srcRoot 'LICENSE'
$notices=Join-Path $stage 'THIRD_PARTY_NOTICES'
$files=@('THIRD_PARTY_NOTICES','NOTICE-EMOTES.md','mod/forge/NOTICE',
  'mod/versions/fabric/src/main/resources/resourcepacks/smooth_font/OFL.txt',
  'crates/arctic-app/assets/fonts/DejaVu-LICENSE.txt','crates/arctic-app/assets/fonts/Noto-OFL.txt',
  'crates/arctic-app/assets/fonts/OFL-Bricolage.txt','crates/arctic-app/assets/fonts/OFL-InstrumentSans.txt')
$parts=foreach($file in $files){
  $text=[IO.File]::ReadAllText((Join-Path $srcRoot $file))
  if(!$text.Trim()){throw "Missing notice: $file"}
  "$file`r`n$text"
}
[IO.File]::WriteAllText($notices,($parts -join "`r`n`r`n"),$utf)
$source=Join-Path $root 'SOURCE.txt'
$un=Join-Path $stage 'Uninstall.exe'
& $csc /nologo /target:winexe /platform:x64 /optimize+ /define:UNINSTALLER "/win32icon:$ico" "/out:$un" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll $src $payload
if($LASTEXITCODE -ne 0){throw 'Uninstaller compilation failed'}
$args=@('/nologo','/platform:x64','/optimize+',"/win32icon:$ico",'/reference:System.Windows.Forms.dll','/reference:System.Drawing.dll',"/resource:$gzip,morrow.gz","/resource:$un,uninstaller","/resource:$license,license","/resource:$notices,notices","/resource:$source,source","/resource:$logo,logo",$src,$payload)
$qa=Join-Path $stage 'FixtureQA.exe'
& $csc /target:exe /define:QA "/out:$qa" @args
if($LASTEXITCODE -ne 0){throw 'QA compilation failed'}
& $qa
if($LASTEXITCODE -ne 0){throw 'Isolated install/uninstall QA failed'}
if($FixtureOnly){if($KeepFixture){& $qa --install-fixture;if($LASTEXITCODE -ne 0){throw "Fixture install failed"}};return}
$setup=Join-Path $root "Morrow-Setup-$version.exe"
& $csc /target:winexe "/out:$setup" @args
if($LASTEXITCODE -ne 0){throw 'Setup compilation failed'}
# Verify the exact embedded payload without running or installing the final setup.
$asm=[Reflection.Assembly]::LoadFile($setup)
$stream=$asm.GetManifestResourceStream('morrow.gz')
$z=[IO.Compression.GZipStream]::new($stream,[IO.Compression.CompressionMode]::Decompress)
$h=[Security.Cryptography.SHA256]::Create()
try{$embedded=[BitConverter]::ToString($h.ComputeHash($z)).Replace('-','').ToLowerInvariant()}finally{$h.Dispose();$z.Dispose();$stream.Dispose()}
if($embedded -ne $sha){throw 'Embedded launcher hash mismatch'}
Get-Item -LiteralPath $setup|Select-Object FullName,Length
Get-FileHash -LiteralPath $setup -Algorithm SHA256