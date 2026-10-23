# PowerPoint's own text layout, line by line, for a list of deck COPIES: one CSV per deck.
# usage: pp_lines_batch.ps1 -ListFile decks.txt -OutDir pp_lines
# Opens each copy read-only in a hidden window, saves nothing, refuses to run while PowerPoint is already up.
# Columns: slide, shape_id, shape_name, shape left/top/width/height (pt), rotation, autosize, paragraph, line (within the shape), the line's
# BoundLeft/BoundTop/BoundWidth/BoundHeight (pt) and its first 40 characters.
param(
    [Parameter(Mandatory = $true)][string]$ListFile,
    [Parameter(Mandatory = $true)][string]$OutDir
)
$ErrorActionPreference = "Stop"
$inv = [Globalization.CultureInfo]::InvariantCulture
$already = Get-Process POWERPNT -ErrorAction SilentlyContinue
if ($already) { throw "PowerPoint is already running (pid $($already.Id)); refusing to drive someone else's session" }
function F([double]$v) { [string]::Format($inv, "{0:F3}", $v) }
New-Item -ItemType Directory -Force $OutDir | Out-Null

function Dump-Shape($shp, [int]$si, $sb) {
    if ($shp.Type -eq 6) {
        foreach ($c in $shp.GroupItems) { Dump-Shape $c $si $sb }
        return
    }
    if (-not $shp.HasTextFrame) { return }
    if (-not $shp.TextFrame.HasText) { return }
    $tr = $shp.TextFrame.TextRange
    $auto = $shp.TextFrame2.AutoSize
    $np = $tr.Paragraphs().Count
    $li = 0
    for ($pi = 1; $pi -le $np; $pi++) {
        $para = $tr.Paragraphs($pi)
        $nl = $para.Lines().Count
        for ($k = 1; $k -le $nl; $k++) {
            $ln = $para.Lines($k)
            $li++
            $txt = ($ln.Text -replace "[\r\n\t\v,`"]", " ")
            if ($txt.Length -gt 40) { $txt = $txt.Substring(0, 40) }
            [void]$sb.AppendLine(("{0},{1},{2},{3},{4},{5},{6},{7},{8},{9},{10},{11},{12},{13},{14},{15}" -f $si, $shp.Id, ($shp.Name -replace "[,`"]", " "), (F $shp.Left), (F $shp.Top), (F $shp.Width), (F $shp.Height), (F $shp.Rotation), $auto, $pi, $li, (F $ln.BoundLeft), (F $ln.BoundTop), (F $ln.BoundWidth), (F $ln.BoundHeight), $txt))
        }
    }
}

$ppt = New-Object -ComObject PowerPoint.Application
try {
    foreach ($deck in (Get-Content $ListFile)) {
        if (-not $deck.Trim()) { continue }
        $stem = [IO.Path]::GetFileNameWithoutExtension($deck)
        $sb = New-Object System.Text.StringBuilder
        [void]$sb.AppendLine("slide,shape_id,shape_name,sl,st,sw,sh,rot,autosize,para,line,left,top,width,height,text")
        try {
            $pres = $ppt.Presentations.Open($deck, -1, 0, 0)   # ReadOnly, Untitled = false, WithWindow = false
            try {
                $n = $pres.Slides.Count
                for ($si = 1; $si -le $n; $si++) {
                    $slide = $pres.Slides.Item($si)
                    foreach ($shp in $slide.Shapes) { Dump-Shape $shp $si $sb }
                }
                Set-Content -Path (Join-Path $OutDir "$stem.csv") -Value $sb.ToString() -Encoding UTF8
                Write-Output ("ok {0} {1}" -f $stem, $n)
            }
            finally {
                $pres.Saved = -1
                $pres.Close()
            }
        }
        catch {
            Write-Output ("FAIL {0} {1}" -f $stem, ($_.Exception.Message -replace "[\r\n]", " "))
        }
    }
}
finally {
    $ppt.Quit()
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt)
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
