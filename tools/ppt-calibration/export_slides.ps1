# Export every slide of the calibration decks through PowerPoint's own COM exporter (the same pipeline that made the
# ground-truth PNGs): a hidden window, 960 x 720, one PNG per slide. Refuses to run when a PowerPoint
# process already exists, so it never drives (or quits) somebody's open session.
param(
    [string]$DeckDir = ".\decks",
    [string]$OutDir = ".\exports",
    [string]$Filter = "*.pptx"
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
            for ($i = 1; $i -le $n; $i++) {
                $pres.Slides.Item($i).Export((Join-Path $dst ("slide{0}.png" -f $i)), "PNG", 960, 720)
            }
            Write-Output ("{0}: exported {1} slides" -f $deck.BaseName, $n)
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
