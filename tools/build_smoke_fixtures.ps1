# build_smoke_fixtures.ps1 -- deterministic OPC/.pptx builder for corpus fixture
# buckets (00_smoke by default; -Bucket selects any other bucket built the same
# way, e.g. 07_i18n -- SPEC-16's own conformance-program fixtures).
#
# Interim hand-author aid per App K B.31 (fixgen v0 in Rust is the W3 ticket,
# CO-REQ-9; this script only zips the checked-in part sources verbatim).
# Sources:  tools/fixture-src/<bucket>/<fixture>/**   (edit these, re-run)
# Outputs:  corpus/<bucket>/<fixture>.pptx
#
# -Bucket defaults to "00_smoke" so every existing invocation (no arguments)
# builds exactly what it always has -- this is a pure generalization of the
# original hardcoded 00_smoke-only script, not a behavior change for it.
#
# Determinism pins (mirrors the SPEC-03 writer-pin table where a zip tool can):
#   - entry order: [Content_Types].xml, _rels/.rels, then ordinal path sort
#   - entry timestamps: 1980-01-01T00:00:00 (DOS epoch)
#   - Deflate, .NET CompressionLevel::Optimal, no data descriptors
#     (seekable output stream => local headers carry sizes/crc directly)
# NOTE: byte-level output additionally depends on the .NET Framework deflate
# implementation; the double-build check below asserts same-machine
# reproducibility only. Cross-machine byte-identity is NOT claimed.
#
# Verification performed per fixture (and reported on stdout):
#   1. every part parses as XML with DTD processing prohibited (well-formedness)
#   2. build twice in memory -> byte-identical
#   3. written .pptx re-opened; every entry byte-compared against its source
#   4. SHA-256 of the .pptx printed (paste into the fixture manifest)
# NOT verified here: ECMA-376 schema validity, PowerPoint acceptance,
# engine round-trip (B.31's `xenon serialize --check` gate -- engine pending).

param(
    [string]$Bucket = '00_smoke'
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem | Out-Null

$repoRoot = Split-Path -Parent $PSScriptRoot
$srcRoot  = Join-Path $repoRoot "tools\fixture-src\$Bucket"
$outDir   = Join-Path $repoRoot "corpus\$Bucket"
if (-not (Test-Path -LiteralPath $outDir)) { New-Item -ItemType Directory -Path $outDir -Force | Out-Null }

function Get-EntryList([string]$fixtureDir) {
    $files = Get-ChildItem -LiteralPath $fixtureDir -Recurse -File
    $entries = foreach ($f in $files) {
        $rel = $f.FullName.Substring($fixtureDir.Length + 1).Replace('\', '/')
        $key = if ($rel -eq '[Content_Types].xml') { "0" }
               elseif ($rel -eq '_rels/.rels')     { "1" }
               else                                 { "2" + $rel }
        [pscustomobject]@{ Rel = $rel; Full = $f.FullName; Key = $key }
    }
    $entries | Sort-Object { $_.Key } -Culture ''  # ordinal-ish; keys are ASCII
}

function Assert-WellFormedXml([object[]]$entries, [string]$fixture) {
    $settings = New-Object System.Xml.XmlReaderSettings
    $settings.DtdProcessing = [System.Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    foreach ($e in $entries) {
        $fs = [System.IO.File]::OpenRead($e.Full)
        try {
            $reader = [System.Xml.XmlReader]::Create($fs, $settings)
            while ($reader.Read()) { }
            $reader.Close()
        } catch {
            throw "XML not well-formed: $fixture :: $($e.Rel) :: $($_.Exception.Message)"
        } finally { $fs.Dispose() }
    }
}

function Build-FixtureBytes([object[]]$entries) {
    $ms = New-Object System.IO.MemoryStream
    $zip = New-Object System.IO.Compression.ZipArchive($ms, [System.IO.Compression.ZipArchiveMode]::Create, $true)
    $stamp = New-Object System.DateTimeOffset(1980, 1, 1, 0, 0, 0, ([TimeSpan]::Zero))
    foreach ($e in $entries) {
        $bytes = [System.IO.File]::ReadAllBytes($e.Full)
        $entry = $zip.CreateEntry($e.Rel, [System.IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = $stamp
        $es = $entry.Open()
        $es.Write($bytes, 0, $bytes.Length)
        $es.Dispose()
    }
    $zip.Dispose()
    $bytesOut = $ms.ToArray()
    $ms.Dispose()
    return ,$bytesOut
}

function Get-Sha256Hex([byte[]]$bytes) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try { return ([System.BitConverter]::ToString($sha.ComputeHash($bytes)) -replace '-', '').ToLowerInvariant() }
    finally { $sha.Dispose() }
}

$failures = 0
$fixtures = Get-ChildItem -LiteralPath $srcRoot -Directory | Sort-Object Name
foreach ($fx in $fixtures) {
    $entries = @(Get-EntryList $fx.FullName)
    Assert-WellFormedXml $entries $fx.Name

    $a = Build-FixtureBytes $entries
    $b = Build-FixtureBytes $entries
    if (-not [System.Linq.Enumerable]::SequenceEqual([byte[]]$a, [byte[]]$b)) {
        Write-Output "FAIL $($fx.Name): double-build differs (nondeterministic build)"
        $failures++
        continue
    }

    $outPath = Join-Path $outDir ($fx.Name + '.pptx')
    [System.IO.File]::WriteAllBytes($outPath, $a)

    # re-open and byte-compare every entry against its source
    $zin = [System.IO.Compression.ZipFile]::OpenRead($outPath)
    try {
        if ($zin.Entries.Count -ne $entries.Count) { throw "entry count mismatch" }
        foreach ($e in $entries) {
            $ze = $zin.GetEntry($e.Rel)
            if ($null -eq $ze) { throw "missing entry $($e.Rel)" }
            $zs = $ze.Open()
            $msz = New-Object System.IO.MemoryStream
            $zs.CopyTo($msz); $zs.Dispose()
            $got = $msz.ToArray(); $msz.Dispose()
            $want = [System.IO.File]::ReadAllBytes($e.Full)
            if (-not [System.Linq.Enumerable]::SequenceEqual([byte[]]$got, [byte[]]$want)) {
                throw "entry bytes differ after round-open: $($e.Rel)"
            }
        }
    } finally { $zin.Dispose() }

    $sha = Get-Sha256Hex $a
    Write-Output ("OK   {0}: {1} entries, sha256={2}, double-build identical, round-open verified" -f $fx.Name, $entries.Count, $sha)
}

if ($failures -gt 0) { exit 1 }
Write-Output "all fixtures built"
exit 0
