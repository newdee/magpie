param([string]$Package)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$stage = Join-Path $repo 'src-tauri/lib/windows-x64'
if (!$Package) {
    $Package = Join-Path ([IO.Path]::GetTempPath()) 'microsoft.ml.onnxruntime.1.31.0.nupkg'
    if (!(Test-Path -LiteralPath $Package)) {
        Invoke-WebRequest 'https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.31.0/microsoft.ml.onnxruntime.1.31.0.nupkg' -OutFile $Package
    }
}
if ((Get-FileHash -Algorithm SHA512 -LiteralPath $Package).Hash -ne '27B6AB4E7FBB9EB59D67E3C5D9297D68D5B5FC16B90C2B75CB0677AF99772CAAB38F7C3CA02EC297FB9A806DD7A758AFB98258400312B9EC3479FFFBE1FED70B') {
    throw 'Unexpected Microsoft ONNX Runtime package hash'
}
dotnet nuget verify --all --certificate-fingerprint 9A1B131BEE0605433056A4EA3815478A8E177961A968C6C0027C1093D1FEB630 $Package | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'ONNX Runtime signature verification failed' }

New-Item -ItemType Directory -Path $stage -Force | Out-Null
$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Package).Path)
try {
    foreach ($name in 'runtimes/win-x64/native/onnxruntime.dll', 'LICENSE', 'ThirdPartyNotices.txt') {
        $entry = $zip.GetEntry($name)
        if (!$entry) { throw "Missing package entry $name" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $stage $entry.Name), $true)
    }
} finally {
    $zip.Dispose()
}
Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $stage 'Magpie-LICENSE.txt')
