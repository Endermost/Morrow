param([Parameter(Mandatory=$true)][string]$SourceRoot,[Parameter(Mandatory=$true)][string]$OutputDir)
$ErrorActionPreference='Stop'
$config=Get-Content -LiteralPath (Join-Path $PSScriptRoot 'release-config.json') -Raw|ConvertFrom-Json
if($config.repo -ne 'Endermost/Morrow' -or $config.channel -ne 'alpha' -or $config.publicEd25519RawHex -cne '9640c91df0713abd46ec573d45f6414f5cb1a63dbbaeba7069490369b8a927bb'){throw 'Unapproved release trust configuration'}
if($env:ARCTIC_MSA_CLIENT_ID -or $env:ARCTIC_INTERNAL_VERSION -or $env:ARCTIC_DEV_PACK){throw 'Unexpected build override'}
# Only the public key. Never request, read, or pass any private signing key.
$env:MORROW_UPDATE_REPO=$config.repo
$env:MORROW_UPDATE_CHANNEL=$config.channel
$env:MORROW_UPDATE_PUBLIC_KEY_HEX=$config.publicEd25519RawHex
Remove-Item Env:MORROW_FIXTURE_VERSION -ErrorAction SilentlyContinue
$env:CARGO_PROFILE_RELEASE_LTO='false';$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16';$env:CARGO_PROFILE_RELEASE_OPT_LEVEL='2'
Push-Location (Resolve-Path -LiteralPath $SourceRoot).Path
try{
    cargo build --target x86_64-pc-windows-msvc --offline --locked --release -p arctic-app --features morrow-signed-updates
    if($LASTEXITCODE -ne 0){throw 'Release build failed'}
    $target=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{Join-Path (Get-Location).Path 'target'}
    $exe=Join-Path $target 'x86_64-pc-windows-msvc\release\arctic-launcher.exe'
    $info=(Get-Item -LiteralPath $exe).VersionInfo
    if($info.ProductName -ne 'Morrow' -or $info.CompanyName -ne 'Endermost' -or $info.ProductVersion -ne $config.version){throw 'Unexpected native release metadata'}
    $binary=[IO.File]::ReadAllBytes($exe)
    $ascii=[Text.Encoding]::ASCII.GetString($binary)
    if(!$ascii.Contains($config.publicEd25519RawHex)){throw 'Release public trust key not found in compiled executable'}
    New-Item -ItemType Directory -Path $OutputDir -Force|Out-Null
    $asset=Join-Path $OutputDir 'Morrow-windows-x64.exe'
    Copy-Item -LiteralPath $exe -Destination $asset
    Get-Item $asset|Select FullName,Length
    Get-FileHash -LiteralPath $asset -Algorithm SHA256
}finally{Pop-Location}