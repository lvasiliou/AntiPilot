<#
.SYNOPSIS
    Checks the string tables in tools\strings, and optionally writes the .resw files the package
    resource index is built from.

.DESCRIPTION
    en.txt is the source of truth. crates\app\build.rs turns every key in it into a variant of the
    S enum, so a typo in calling code is a compile error rather than a blank label at runtime, and
    embeds every table in the executable. Each other <tag>.txt is a translation and needs only the
    keys it actually translates; the rest fall back to English.

    What the compiler cannot see is checked here: a translation carrying a key English does not
    have, and a format string that has lost a placeholder. CI runs this on every push.

.PARAMETER ReswDir
    Where to write one <language>\Resources.resw per language, holding the app's name. build.ps1
    passes the staging folder: makepri indexes them, which is what makes the package carry a
    resource in each language its manifest declares.
#>
[CmdletBinding()]
param(
    [string]$StringsDir = (Join-Path $PSScriptRoot 'strings'),
    [string]$ReswDir
)

$ErrorActionPreference = 'Stop'

function Read-StringTable([string]$path) {
    $table = [ordered]@{}
    $lineNumber = 0

    foreach ($line in Get-Content -LiteralPath $path -Encoding UTF8) {
        $lineNumber++
        $trimmed = $line.Trim()
        if ($trimmed.Length -eq 0 -or $trimmed.StartsWith('#')) { continue }

        $split = $trimmed.IndexOf('=')
        if ($split -lt 1) { throw "${path}:${lineNumber}: expected 'Key = value'." }

        $key = $trimmed.Substring(0, $split).Trim()
        $value = $trimmed.Substring($split + 1).Trim()

        if ($table.Contains($key)) { throw "${path}:${lineNumber}: duplicate key '$key'." }
        $table[$key] = $value -replace '\\n', "`n"
    }

    return $table
}

# The placeholders a string uses, so a translation cannot quietly drop one and crash string.Format.
function Get-Placeholders([string]$value) {
    [regex]::Matches($value, '\{(\d+)\}') | ForEach-Object { [int]$_.Groups[1].Value } | Sort-Object -Unique
}

function Write-Resw([string]$tag, [string]$appName) {
    if (-not $ReswDir) { return }

    $escaped = [Security.SecurityElement]::Escape($appName)
    $text = @"
<?xml version="1.0" encoding="utf-8"?>
<root>
  <resheader name="resmimetype"><value>text/microsoft-resx</value></resheader>
  <resheader name="version"><value>2.0</value></resheader>
  <data name="AppName" xml:space="preserve">
    <value>$escaped</value>
  </data>
</root>
"@
    $path = Join-Path $ReswDir "$tag\Resources.resw"
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $path) | Out-Null
    [IO.File]::WriteAllText($path, $text, [Text.UTF8Encoding]::new($false))
}

$englishPath = Join-Path $StringsDir 'en.txt'
if (-not (Test-Path -LiteralPath $englishPath)) { throw "Missing $englishPath." }
$english = Read-StringTable $englishPath
Write-Host "en.txt: $($english.Count) strings" -ForegroundColor Cyan

$problems = [Collections.Generic.List[string]]::new()
$translations = Get-ChildItem -LiteralPath $StringsDir -Filter '*.txt' |
    Where-Object { $_.Name -ne 'en.txt' } | Sort-Object Name

foreach ($file in $translations) {
    $tag = [IO.Path]::GetFileNameWithoutExtension($file.Name)
    $table = Read-StringTable $file.FullName

    foreach ($key in $table.Keys) {
        if (-not $english.Contains($key)) {
            $problems.Add("$($file.Name): key '$key' does not exist in en.txt.")
            continue
        }

        $wanted = @(Get-Placeholders $english[$key])
        $got = @(Get-Placeholders $table[$key])
        if (Compare-Object $wanted $got) {
            $problems.Add("$($file.Name): '$key' uses placeholders {$($got -join ',')} but English uses {$($wanted -join ',')}.")
        }
    }

    $missing = @($english.Keys | Where-Object { -not $table.Contains($_) })
    $coverage = [math]::Round(($english.Count - $missing.Count) / $english.Count * 100)
    Write-Host ("{0,-8} {1,3}/{2} translated ({3}%)" -f $tag, ($english.Count - $missing.Count), $english.Count, $coverage)

    Write-Resw $tag $(if ($table.Contains('AppName')) { $table['AppName'] } else { $english['AppName'] })
}

if ($problems.Count -gt 0) {
    $problems | ForEach-Object { Write-Host "  $_" -ForegroundColor Red }
    throw "$($problems.Count) problem(s) in the string tables."
}

# makepri wants the language spelled out; en-US is the package default.
Write-Resw 'en-US' $english['AppName']

Write-Host "Checked $($english.Count) strings, $($translations.Count) translation(s)." -ForegroundColor Green
