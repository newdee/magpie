param([string]$OutDir, [switch]$Installer)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$repo = Split-Path -Parent $PSScriptRoot
$stage = Join-Path $repo 'src-tauri/lib/windows-x64'
$release = Join-Path $repo 'target/release'
if (!$OutDir) { $OutDir = Join-Path $repo 'target/windows-artifacts' }
$version = (Get-Content -Raw -LiteralPath (Join-Path $repo 'src-tauri/tauri.conf.json') | ConvertFrom-Json).version

$dll = Join-Path $stage 'onnxruntime.dll'
if ((Get-FileHash -LiteralPath $dll).Hash -ne '0C42DC4E278F0968FDF9EBF1B1E54A74C657A9942E70803E453C91993451CF4C') {
    throw 'Unexpected staged ONNX Runtime DLL hash'
}
$signature = Get-AuthenticodeSignature -LiteralPath $dll
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Microsoft Corporation,') {
    throw "ONNX Runtime DLL signature is $($signature.Status) from $($signature.SignerCertificate.Subject)"
}

# The same layout tauri.windows-package.conf.json gives the installer
$files = [ordered]@{
    'magpie.exe'                                  = Join-Path $release 'magpie.exe'
    'onnxruntime.dll'                             = $dll
    'licenses/Magpie-LICENSE.txt'                 = Join-Path $stage 'Magpie-LICENSE.txt'
    'licenses/ONNX-Runtime-LICENSE.txt'           = Join-Path $stage 'LICENSE'
    'licenses/ONNX-Runtime-ThirdPartyNotices.txt' = Join-Path $stage 'ThirdPartyNotices.txt'
}
$expected = @{}
foreach ($name in $files.Keys) { $expected[$name] = (Get-FileHash -LiteralPath $files[$name]).Hash }

function Assert-Content([string]$What, [hashtable]$Actual) {
    foreach ($name in $expected.Keys) {
        if ($Actual[$name] -ne $expected[$name]) { throw "${What}: $name is missing or differs from the build" }
    }
}

if (Test-Path -LiteralPath $OutDir) {
    if (Get-ChildItem -LiteralPath $OutDir -Force) { throw "$OutDir already has files in it" }
} else {
    New-Item -ItemType Directory -Path $OutDir | Out-Null
}
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path

$portable = Join-Path $OutDir "magpie-plus_${version}_x64-portable.zip"
$zip = [IO.Compression.ZipFile]::Open($portable, 'Create')
try {
    foreach ($name in $files.Keys) {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $files[$name], $name, 'Optimal') | Out-Null
    }
} finally {
    $zip.Dispose()
}
$actual = @{}
$zip = [IO.Compression.ZipFile]::OpenRead($portable)
$sha = [Security.Cryptography.SHA256]::Create()
try {
    foreach ($entry in $zip.Entries) {
        $stream = $entry.Open()
        try { $actual[$entry.FullName] = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') } finally { $stream.Dispose() }
    }
} finally {
    $zip.Dispose()
    $sha.Dispose()
}
if ($actual.Count -ne $expected.Count) { throw "Portable ZIP has $($actual.Count) entries, expected $($expected.Count)" }
Assert-Content 'Portable ZIP' $actual

if ($Installer) {
    $setups = @(Get-ChildItem -LiteralPath (Join-Path $release 'bundle/nsis') -Filter "*_${version}_x64-setup.exe" -File)
    if ($setups.Count -ne 1) { throw "Expected one NSIS installer for $version, found $($setups.Count)" }
    $sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
    if (!$sevenZip) { $sevenZip = Join-Path $env:ProgramFiles '7-Zip/7z.exe' }
    if (!(Test-Path -LiteralPath $sevenZip)) { throw '7-Zip is needed to check the NSIS payload' }
    $payload = Join-Path ([IO.Path]::GetTempPath()) "magpie-nsis-$([guid]::NewGuid().ToString('N'))"
    try {
        & $sevenZip x -y "-o$payload" $setups[0].FullName | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "7-Zip could not unpack $($setups[0].Name)" }
        $actual = @{}
        foreach ($name in $expected.Keys) {
            $path = Join-Path $payload $name
            if (Test-Path -LiteralPath $path) { $actual[$name] = (Get-FileHash -LiteralPath $path).Hash }
        }
        Assert-Content $setups[0].Name $actual
    } finally {
        if (Test-Path -LiteralPath $payload) { Remove-Item -LiteralPath $payload -Recurse -Force }
    }
    Copy-Item -LiteralPath $setups[0].FullName -Destination (Join-Path $OutDir "magpie-plus_${version}_x64-setup.exe")
}

$sums = Get-ChildItem -LiteralPath $OutDir -File | Sort-Object Name | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant(), $_.Name
}
[IO.File]::WriteAllText((Join-Path $OutDir 'SHA256SUMS.txt'), (($sums -join "`n") + "`n"))
$sums | Out-Host
