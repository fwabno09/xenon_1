# Export every slide of the calibration decks through PowerPoint's own COM exporter (the same pipeline that made the
# ground-truth PNGs): a hidden window, 960 x 720 unless -Width/-Height say otherwise (a corpus slide whose size is not a whole number of pixels is exported at its rounded size), one PNG per slide. Refuses to run when a PowerPoint
# process already exists, so it never drives (or quits) somebody's open session. -SkipFailed reports a slide PowerPoint itself cannot save ("An error occurred while
# PowerPoint was saving the file": sixteen bars under textWave2 is one) and goes on to the next, where the default is to stop at it.
param(
    [string]$DeckDir = ".\decks",
    [string]$OutDir = ".\exports",
    [string]$Filter = "*.pptx",
    [int]$Width = 960,
    [int]$Height = 720,
    [switch]$SkipFailed
)
$ErrorActionPreference = "Stop"
$already = Get-Process POWERPNT -ErrorAction SilentlyContinue
if ($already) { throw "PowerPoint is already running (pid $($already.Id)); refusing to drive someone else's session" }
$ppt = New-Object -ComObject PowerPoint.Application
try {
    foreach ($deck in Get-ChildItem $DeckDir -Filter $Filter | Sort-Object Name) {
        $dst = Join-Path $OutDir $deck.BaseName
        New-Item -ItemType Directory -Force $dst | Out-Null
        # ReadOnly = true, Untitled = false, WithWindow = false
        $pres = $ppt.Presentations.Open($deck.FullName, -1, 0, 0)
        try {
            $n = $pres.Slides.Count
            $failed = 0
            for ($i = 1; $i -le $n; $i++) {
                try {
                    $pres.Slides.Item($i).Export((Join-Path $dst ("slide{0}.png" -f $i)), "PNG", $Width, $Height)
                }
                catch {
                    if (-not $SkipFailed) { throw }
                    $failed++
                    Write-Output ("{0}: slide {1} FAILED: {2}" -f $deck.BaseName, $i, $_.Exception.Message)
                }
            }
            Write-Output ("{0}: exported {1} slides" -f $deck.BaseName, ($n - $failed))
        }
        finally {
            $pres.Close()
        }
    }
}
finally {
    $ppt.Quit()
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt)
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
