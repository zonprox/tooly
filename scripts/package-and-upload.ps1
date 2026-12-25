[CmdletBinding()]
param(
    [switch]$SkipUpload,
    [string]$OutputZip = "tooly.zip",
    [string]$UploadUrl = "https://storage.to/upload"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

function Ensure-CMakeOnPath {
    if (Get-Command cmake -ErrorAction SilentlyContinue) {
        return
    }
    $candidates = @(
        "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Professional\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Enterprise\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\CMake\bin"
    )
    foreach ($dir in $candidates) {
        if (Test-Path (Join-Path $dir "cmake.exe")) {
            $env:PATH = "$dir;$env:PATH"
            return
        }
    }
    throw "CMake not found on PATH or standard Visual Studio 2022 directories."
}

function Find-MtExe {
    $cmd = Get-Command mt.exe -ErrorAction SilentlyContinue
    if ($cmd) {
        return $cmd.Source
    }
    $kitsRoot = "C:\Program Files (x86)\Windows Kits\10\bin"
    if (Test-Path $kitsRoot) {
        $found = Get-ChildItem $kitsRoot -Filter "mt.exe" -Recurse -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -like "*\x64\mt.exe" } |
            Sort-Object FullName -Descending |
            Select-Object -First 1
        if ($found) {
            return $found.FullName
        }
    }
    throw "Windows SDK mt.exe not found; required to stamp requireAdministrator manifest into tooly.exe."
}

Ensure-CMakeOnPath
$MtExe = Find-MtExe

Write-Host "[1/5] Building release binary (x86_64-pc-windows-msvc)..."
& cargo build --release --target x86_64-pc-windows-msvc -p tooly-app
if ($LASTEXITCODE -ne 0) {
    throw "cargo build --release failed with exit code $LASTEXITCODE"
}

$ExePath = Join-Path $RepoRoot "target\x86_64-pc-windows-msvc\release\tooly.exe"
$ManifestPath = Join-Path $RepoRoot "crates\tooly-app\assets\app.manifest"
$ReadmePath = Join-Path $RepoRoot "README.md"
if (-not (Test-Path $ExePath)) {
    throw "Release binary not found at $ExePath"
}
if (-not (Test-Path $ManifestPath)) {
    throw "Application manifest not found at $ManifestPath"
}
if (-not (Test-Path $ReadmePath)) {
    throw "README.md not found at $ReadmePath"
}

Write-Host "[2/5] Stamping UAC requireAdministrator + PerMonitorV2 + longPathAware manifest via mt.exe..."
& $MtExe -nologo -manifest $ManifestPath "-outputresource:$ExePath;#1"
if ($LASTEXITCODE -ne 0) {
    throw "mt.exe failed to stamp application manifest (exit code $LASTEXITCODE)"
}

$TmpManifestCheck = Join-Path ([System.IO.Path]::GetTempPath()) "tooly_manifest_verify_$([guid]::NewGuid().ToString('N')).xml"
try {
    & $MtExe -nologo "-inputresource:$ExePath;#1" "-out:$TmpManifestCheck"
    if ($LASTEXITCODE -ne 0) {
        throw "mt.exe failed to verify embedded manifest (exit code $LASTEXITCODE)"
    }
    $embeddedXml = Get-Content -LiteralPath $TmpManifestCheck -Raw
    foreach ($token in @("requireAdministrator", "PerMonitorV2", "longPathAware")) {
        if ($embeddedXml -notmatch $token) {
            throw "Embedded manifest verification failed: missing '$token'."
        }
    }
} finally {
    if (Test-Path $TmpManifestCheck) {
        Remove-Item -LiteralPath $TmpManifestCheck -Force
    }
}

$ZipFullPath = if ([System.IO.Path]::IsPathRooted($OutputZip)) {
    $OutputZip
} else {
    Join-Path $RepoRoot $OutputZip
}
if (Test-Path $ZipFullPath) {
    Remove-Item -LiteralPath $ZipFullPath -Force
}

Write-Host "[3/5] Packaging strict 4-entry portable archive: $ZipFullPath"
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$zip = [System.IO.Compression.ZipFile]::Open($ZipFullPath, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $zip,
        $ExePath,
        "tooly.exe",
        [System.IO.Compression.CompressionLevel]::Optimal
    )
    [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $zip,
        $ReadmePath,
        "README.md",
        [System.IO.Compression.CompressionLevel]::Optimal
    )
    [void]$zip.CreateEntry("Logs/")
    $placeholderEntry = $zip.CreateEntry("Logs/placeholder.log", [System.IO.Compression.CompressionLevel]::Optimal)
    $writer = New-Object System.IO.StreamWriter($placeholderEntry.Open(), (New-Object System.Text.UTF8Encoding($false)))
    try {
        $writer.WriteLine("Tooly portable runtime logs directory.")
    } finally {
        $writer.Dispose()
    }
} finally {
    $zip.Dispose()
}

Write-Host "[4/5] Verifying strict 4-entry whitelist and SHA-256 checksums..."
$expected = @("tooly.exe", "README.md", "Logs/", "Logs/placeholder.log")
$verify = [System.IO.Compression.ZipFile]::OpenRead($ZipFullPath)
try {
    $actual = @($verify.Entries | ForEach-Object { $_.FullName })
    if ($actual.Count -ne $expected.Count) {
        throw "Archive entry count mismatch: expected $($expected.Count), got $($actual.Count) ($($actual -join ', '))"
    }
    foreach ($entryName in $expected) {
        if ($actual -notcontains $entryName) {
            throw "Missing required archive entry: $entryName"
        }
    }
} finally {
    $verify.Dispose()
}

$exeSizeMb = [Math]::Round((Get-Item $ExePath).Length / 1MB, 2)
$zipSizeMb = [Math]::Round((Get-Item $ZipFullPath).Length / 1MB, 2)
$exeHash = (Get-FileHash -Path $ExePath -Algorithm SHA256).Hash
$zipHash = (Get-FileHash -Path $ZipFullPath -Algorithm SHA256).Hash

Write-Host "  tooly.exe : $exeSizeMb MB | SHA256: $exeHash"
Write-Host "  tooly.zip : $zipSizeMb MB | SHA256: $zipHash"
Write-Host "  Entries   : $($expected -join ', ')"

if ($SkipUpload) {
    Write-Host "[5/5] Upload skipped (-SkipUpload)."
    exit 0
}

Write-Host "[5/5] Uploading $ZipFullPath to $UploadUrl..."
$curlCmd = Get-Command curl.exe -ErrorAction SilentlyContinue
if (-not $curlCmd) {
    throw "curl.exe is required for uploading to $UploadUrl"
}
& curl.exe --fail --show-error -F "file=@$ZipFullPath" $UploadUrl
if ($LASTEXITCODE -ne 0) {
    throw "Upload failed with exit code $LASTEXITCODE"
}
Write-Host "Upload completed successfully."
