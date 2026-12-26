[CmdletBinding()]
param(
    [switch]$SkipUpload,
    [switch]$ReleaseLayout,
    [switch]$BuildInstaller,
    [switch]$GenerateChecksums,
    [string]$Version = "",
    [string]$OutputDir = "",
    [string]$OutputZip = "tooly.zip",
    [string]$UploadUrl = "https://storage.to/upload"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

function Resolve-WorkspaceVersion {
    param([string]$ExplicitVersion)
    if (-not [string]::IsNullOrWhiteSpace($ExplicitVersion)) {
        return $ExplicitVersion.TrimStart("v")
    }
    $cargoToml = Get-Content -LiteralPath (Join-Path $RepoRoot "Cargo.toml") -Raw
    if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        return $Matches[1]
    }
    throw "Could not resolve workspace version from Cargo.toml."
}

function Ensure-CMakeOnPath {
    if (Get-Command cmake -ErrorAction SilentlyContinue) {
        return
    }
    $candidates = @(
        "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Enterprise\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Professional\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\CMake\bin"
    )
    foreach ($dir in $candidates) {
        if (Test-Path (Join-Path $dir "cmake.exe")) {
            $env:PATH = "$dir;$env:PATH"
            return
        }
    }
    throw "CMake not found on PATH or standard Visual Studio directories."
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

function Find-IsccExe {
    $cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
    if ($cmd) {
        return $cmd.Source
    }
    $candidates = @(
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )
    foreach ($path in $candidates) {
        if (Test-Path $path) {
            return $path
        }
    }
    throw "Inno Setup compiler (ISCC.exe) not found on PATH or standard install locations."
}

$ResolvedVersion = Resolve-WorkspaceVersion -ExplicitVersion $Version
Ensure-CMakeOnPath
$MtExe = Find-MtExe

$OutDirFull = if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $RepoRoot
} elseif ([System.IO.Path]::IsPathRooted($OutputDir)) {
    $OutputDir
} else {
    Join-Path $RepoRoot $OutputDir
}
if (-not (Test-Path $OutDirFull)) {
    New-Item -ItemType Directory -Path $OutDirFull -Force | Out-Null
}

Write-Host "[1/6] Building release binary v$ResolvedVersion (x86_64-pc-windows-msvc)..."
& cargo build --release --locked --target x86_64-pc-windows-msvc -p tooly-app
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

Write-Host "[2/6] Stamping and verifying UAC requireAdministrator + PerMonitorV2 + longPathAware manifest..."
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

$ZipName = if ($ReleaseLayout) {
    "tooly-v$ResolvedVersion-x86_64-portable.zip"
} else {
    $OutputZip
}
$ZipFullPath = if ([System.IO.Path]::IsPathRooted($ZipName)) {
    $ZipName
} else {
    Join-Path $OutDirFull $ZipName
}
if (Test-Path $ZipFullPath) {
    Remove-Item -LiteralPath $ZipFullPath -Force
}

Write-Host "[3/6] Packaging strict 4-entry portable archive: $ZipFullPath"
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

Write-Host "[4/6] Verifying strict 4-entry archive whitelist..."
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

$ArtifactFiles = [System.Collections.Generic.List[string]]::new()
$ArtifactFiles.Add($ZipFullPath)

if ($ReleaseLayout) {
    $StandaloneExe = Join-Path $OutDirFull "tooly-v$ResolvedVersion-x86_64.exe"
    Copy-Item -LiteralPath $ExePath -Destination $StandaloneExe -Force
    $ArtifactFiles.Add($StandaloneExe)
}

if ($BuildInstaller) {
    Write-Host "[5/6] Building Windows x64 Inno Setup installer..."
    $IsccExe = Find-IsccExe
    $IssPath = Join-Path $RepoRoot "installer\tooly.iss"
    $SetupBaseName = "tooly-v$ResolvedVersion-x86_64-setup"
    & $IsccExe `
        "/Q" `
        "/DMyAppVersion=$ResolvedVersion" `
        "/DSourceExe=$ExePath" `
        "/DOutputDir=$OutDirFull" `
        "/DOutputBaseFilename=$SetupBaseName" `
        $IssPath
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE"
    }
    $SetupPath = Join-Path $OutDirFull "$SetupBaseName.exe"
    if (-not (Test-Path $SetupPath)) {
        throw "Installer output not found at $SetupPath"
    }
    $ArtifactFiles.Add($SetupPath)
} else {
    Write-Host "[5/6] Windows installer build skipped (pass -BuildInstaller to enable)."
}

$checksumLines = [System.Collections.Generic.List[string]]::new()
foreach ($file in $ArtifactFiles) {
    $item = Get-Item -LiteralPath $file
    $sizeMb = [Math]::Round($item.Length / 1MB, 2)
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ("  {0,-42} {1,7} MB | SHA256: {2}" -f $item.Name, $sizeMb, $hash)
    $checksumLines.Add("$hash  $($item.Name)")
}

if ($GenerateChecksums) {
    $ChecksumsPath = Join-Path $OutDirFull "SHA256SUMS.txt"
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllLines($ChecksumsPath, $checksumLines, $utf8NoBom)
    Write-Host "  Wrote checksums manifest: $ChecksumsPath"
}

if ($SkipUpload) {
    Write-Host "[6/6] Upload skipped (-SkipUpload)."
    exit 0
}

Write-Host "[6/6] Uploading $ZipFullPath to $UploadUrl..."
$curlCmd = Get-Command curl.exe -ErrorAction SilentlyContinue
if (-not $curlCmd) {
    throw "curl.exe is required for uploading to $UploadUrl"
}
& curl.exe --fail --show-error -F "file=@$ZipFullPath" $UploadUrl
if ($LASTEXITCODE -ne 0) {
    throw "Upload failed with exit code $LASTEXITCODE"
}
Write-Host "Upload completed successfully."
