# Per-line text bounds of every SmartArt node on the given slides: TextFrame2.TextRange.Lines(i,1) Bound* (points, diagram-frame space as PowerPoint reports them),
# with the node shape's own bounds so a line can be placed inside its shape.   read-only copy, hidden window, refuses if PowerPoint is already running.
param([string]$Deck, [string]$Slides, [string]$OutCsv)
$ErrorActionPreference = "Stop"
$inv = [Globalization.CultureInfo]::InvariantCulture
$already = Get-Process POWERPNT -ErrorAction SilentlyContinue
if ($already) { throw "PowerPoint is already running; refusing" }
$ppt = New-Object -ComObject PowerPoint.Application
$sb = New-Object System.Text.StringBuilder
[void]$sb.AppendLine("slide,frame,node,shL,shT,shW,shH,line,left,top,width,height,text")
function F($v) { [string]::Format($inv, "{0:F3}", $v) }
function Dump-Smart($slideNo, $shp, $sb) {
    $sa = $shp.SmartArt
    $ni = 0
    foreach ($node in $sa.AllNodes) {
        $ni++
        foreach ($s in $node.Shapes) {
            try {
                $tr = $s.TextFrame2.TextRange
                if ($tr.Length -eq 0) { continue }
                for ($i = 1; $i -le 60; $i++) {
                    $ln = $tr.Lines($i, 1)
                    if ($ln.Length -eq 0) { break }
                    $t = $ln.Text -replace "[,\r\n\x0b]", " "
                    [void]$sb.AppendLine(("{0},{1},{2},{3},{4},{5},{6},{7},{8},{9},{10},{11},{12}" -f $slideNo, $shp.Name, $ni, (F $s.Left), (F $s.Top), (F $s.Width), (F $s.Height), $i, (F $ln.BoundLeft), (F $ln.BoundTop), (F $ln.BoundWidth), (F $ln.BoundHeight), $t))
                }
            } catch { }
        }
    }
}
function Walk($slideNo, $shp, $sb) {
    if ($shp.Type -eq 6) { foreach ($g in $shp.GroupItems) { Walk $slideNo $g $sb } }
    elseif ($shp.HasSmartArt) { Dump-Smart $slideNo $shp $sb }
}
try {
    $pres = $ppt.Presentations.Open($Deck, -1, 0, 0)
    try {
        foreach ($n in $Slides.Split(",")) {
            $slide = $pres.Slides.Item([int]$n)
            foreach ($shp in $slide.Shapes) { Walk $n $shp $sb }
        }
        Set-Content -Path $OutCsv -Value $sb.ToString() -Encoding UTF8
        Write-Output "wrote $OutCsv"
    } finally { $pres.Saved = -1; $pres.Close() }
} finally { $ppt.Quit(); [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt); [GC]::Collect(); [GC]::WaitForPendingFinalizers() }
