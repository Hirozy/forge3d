# Package the existing release executable. No installer plug-ins or downloads.
$ErrorActionPreference = 'Stop'
$compiler = Get-Command makensis.exe -CommandType Application -ErrorAction SilentlyContinue
if ($compiler) {
    $makensis = $compiler.Source
} else {
    $makensis = @(
        "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
        "$env:ProgramFiles\NSIS\makensis.exe"
    ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (!$makensis) { throw 'Install NSIS 3 or add makensis.exe to PATH.' }

# Cargo emits UTF-8, including when the project resides in a non-ASCII path.
$encoding = [Console]::OutputEncoding
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $json = cargo metadata --manifest-path "$PSScriptRoot\..\Cargo.toml" --format-version 1 --no-deps --locked --offline
    if ($LASTEXITCODE -ne 0) { throw 'Could not read Cargo workspace metadata.' }
} finally {
    [Console]::OutputEncoding = $encoding
}
$workspace = $json | ConvertFrom-Json
$version = ($workspace.packages | Where-Object name -eq 'forge3d').version
if (!$version) { throw 'Missing forge3d package version.' }
$release = Join-Path $workspace.target_directory 'release'
$exe = Join-Path $release 'forge3d.exe'
if (!(Test-Path -LiteralPath $exe)) { throw 'Run cargo build --release --locked first.' }

# Read the PE machine field so a cross-built executable is labelled correctly.
$reader = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
try {
    $reader.BaseStream.Position = 0x3c
    $reader.BaseStream.Position = $reader.ReadUInt32()
    if ($reader.ReadUInt32() -ne 0x4550) { throw "Invalid PE executable: $exe" }
    $arch = switch ($reader.ReadUInt16().ToString('X4')) {
        '8664' { 'x64' }
        'AA64' { 'arm64' }
        '014C' { 'x86' }
        default { throw "Unknown architecture: $exe" }
    }
} finally {
    $reader.Dispose()
}

$directory = Join-Path $release 'bundle\nsis'
[IO.Directory]::CreateDirectory($directory) | Out-Null
$installer = Join-Path $directory "Forge3D_$($version)_$arch-setup.exe"
& $makensis /V3 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DEXE=$exe" "/DOUTPUT=$installer" "$PSScriptRoot\forge3d.nsi"
if ($LASTEXITCODE -ne 0) { throw 'NSIS packaging failed.' }
Write-Host "Created $installer"
