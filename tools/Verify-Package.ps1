<#
.SYNOPSIS
    Reports what is actually inside an AntiPilot package: version, languages, and whether the
    executables its manifest names are really there.

.DESCRIPTION
    "Is this the build I think it is?" is a question that comes up every release and is miserable
    to answer by clicking around the app. This reads it out of the bytes instead.

    Point it at an installed package (the default), or at a .msix / .msixbundle file — including
    one downloaded from Partner Center — to compare what shipped against what you built.

.PARAMETER Path
    A .msix or .msixbundle to inspect. Omit to inspect the installed AntiPilot instead.

.EXAMPLE
    .\tools\Verify-Package.ps1
    .\tools\Verify-Package.ps1 -Path build\out\AntiPilot.Store.msixbundle
#>
[CmdletBinding()]
param(
    [string]$Path
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

# Both halves have to be there and the manifest has to point at them: an entry naming an exe that is
# not in the package is a dead key or a dead Start menu tile, and the key entry naming AntiPilot.exe
# is a key press that pays for a window it never shows.
$expected = [ordered]@{
    'AntiPilot' = 'AntiPilot.Key.exe'
    'Settings'  = 'AntiPilot.exe'
    'Tray'      = 'AntiPilot.exe'
}

# Leftovers of the C++ and .NET builds. Any of them in a package means it was staged over an old
# layout, and is carrying megabytes nothing loads.
$stale = 'AntiPilot.dll', 'AntiPilot.Shell.exe', 'MainWindow.xbf', 'coreclr.dll', 'hostfxr.dll'

function Show-Entries([xml]$manifest, [scriptblock]$sizeOf, [scriptblock]$exists) {
    foreach ($id in $expected.Keys) {
        $entry = @($manifest.Package.Applications.Application) | Where-Object { $_.Id -eq $id } | Select-Object -First 1
        $target = if ($entry) { [string]$entry.Executable } else { '(no entry)' }
        $present = & $exists $target
        $ok = $present -and $target -eq $expected[$id]
        $detail = if ($present) { "$target ($([math]::Round((& $sizeOf $target) / 1KB)) KB)" } else { "$target, which is missing" }
        Write-Host ("      {0}  {1,-9} -> {2}" -f $(if ($ok) { 'yes' } else { 'NO ' }), $id, $detail) -ForegroundColor $(if ($ok) { 'Green' } else { 'Red' })
    }

    $runtime = @($manifest.Package.Dependencies.PackageDependency) | Where-Object { $_.Name -like 'Microsoft.WindowsAppRuntime.*' } | Select-Object -First 1
    $text = if ($runtime) { "$($runtime.Name) $($runtime.MinVersion) or later" } else { 'not declared: WinUI will not load from a clean Store install' }
    Write-Host ("      {0}  WinUI runtime: {1}" -f $(if ($runtime) { 'yes' } else { 'NO ' }), $text) -ForegroundColor $(if ($runtime) { 'Green' } else { 'Red' })

    $found = @($stale | Where-Object { & $exists $_ })
    if ($found.Count -gt 0) {
        Write-Host ("      NO   leftovers of the old build: {0}" -f ($found -join ', ')) -ForegroundColor Red
    }
}

function Show-Payload([string]$msix, [string]$label) {
    $zip = [IO.Compression.ZipFile]::OpenRead($msix)
    try {
        $manifest = $zip.Entries | Where-Object { $_.FullName -eq 'AppxManifest.xml' }
        $reader = New-Object IO.StreamReader($manifest.Open())
        $xml = [xml]$reader.ReadToEnd()
        $reader.Dispose()

        $id = $xml.Package.Identity
        Write-Host "  $label" -ForegroundColor Cyan
        Write-Host "    Identity  : $($id.Name)"
        Write-Host "    Version   : $($id.Version)"
        Write-Host "    Arch      : $($id.ProcessorArchitecture)"
        Write-Host "    Languages : $(($xml.Package.Resources.Resource.Language) -join ', ')"
        Write-Host "    Contains:"

        $entries = @{}
        foreach ($entry in $zip.Entries) { $entries[$entry.FullName] = $entry.Length }
        Show-Entries $xml { param($name) $entries[$name] } { param($name) $entries.ContainsKey($name) }
    }
    finally { $zip.Dispose() }
}

if ($Path) {
    $full = (Resolve-Path -LiteralPath $Path).Path
    Write-Host "File: $full" -ForegroundColor Yellow
    $file = Get-Item $full
    Write-Host ("      {0:N1} MB, built {1}" -f ($file.Length / 1MB), $file.LastWriteTime)

    if ($full -like '*.msixbundle') {
        $temp = Join-Path $env:TEMP ("apverify-" + [Guid]::NewGuid().ToString('N').Substring(0, 6))
        New-Item -ItemType Directory -Force -Path $temp | Out-Null
        try {
            $bundle = [IO.Compression.ZipFile]::OpenRead($full)
            try {
                foreach ($entry in $bundle.Entries | Where-Object { $_.FullName -like '*.msix' }) {
                    $inner = Join-Path $temp $entry.Name
                    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $inner, $true)
                    Show-Payload $inner $entry.Name
                }
            }
            finally { $bundle.Dispose() }
        }
        finally { [IO.Directory]::Delete($temp, $true) }
    }
    else {
        Show-Payload $full (Split-Path -Leaf $full)
    }

    return
}

$installed = @(Get-AppxPackage -Name '*AntiPilot*')
if ($installed.Count -eq 0) {
    Write-Host "No AntiPilot package is installed. Install it, or pass -Path to inspect a file." -ForegroundColor Yellow
    return
}

foreach ($p in $installed) {
    Write-Host "Installed: $($p.PackageFullName)" -ForegroundColor Yellow
    Write-Host "    Version   : $($p.Version)"
    Write-Host "    Family    : $($p.PackageFamilyName)"
    Write-Host "    Signature : $($p.SignatureKind)   (Store = came from the Store)"
    Write-Host "    Installed : $($p.InstallDate)"

    Write-Host "    Contains:"
    $location = $p.InstallLocation
    $installedManifest = [xml](Get-Content (Join-Path $location 'AppxManifest.xml') -Raw)
    Show-Entries $installedManifest { param($name) (Get-Item (Join-Path $location $name)).Length } { param($name) Test-Path (Join-Path $location $name) }
}
