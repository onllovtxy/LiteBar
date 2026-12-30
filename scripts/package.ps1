# Run with PowerShell 7 after cargo build --release.
param([string]$Destination = (Join-Path $PSScriptRoot '..\out'),
      [ValidateSet('x64','arm64')][string]$Architecture = 'x64')
$ErrorActionPreference = 'Stop'
$binary = Join-Path $PSScriptRoot '..\target\release\smooth.exe'
$Destination = (New-Item -ItemType Directory -Path $Destination -Force).FullName
$file = if ($Architecture -eq 'arm64') { 'LiteBar-arm64.exe' } else { 'LiteBar.exe' }
$asset = Join-Path $Destination $file
$archive = Join-Path $Destination "LiteBar-$Architecture.zip"
Copy-Item -LiteralPath $binary -Destination $asset -Force
if (Test-Path -LiteralPath $archive) { Remove-Item -LiteralPath $archive -Force }
$zip = [IO.Compression.ZipFile]::Open($archive, [IO.Compression.ZipArchiveMode]::Create)
try {
    $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $asset, 'LiteBar/LiteBar.exe', [IO.Compression.CompressionLevel]::Optimal)
} finally {
    $zip.Dispose()
}
Get-FileHash -LiteralPath $asset,$archive -Algorithm SHA256
