# Per-line text bounds of every table cell on the given slides: Table.Cell(r, c).Shape.TextFrame.TextRange.Lines(i, 1) Bound* (points, slide space), with the
# cell's own box worked out from the frame's position and the rows' and columns' sizes. Read-only copy, hidden window; refuses if PowerPoint is already running.
param([string]$Deck, [string]$Slides, [string]$OutCsv)
$ErrorActionPreference = "Stop"
$inv = [Globalization.CultureInfo]::InvariantCulture
$already = Get-Process POWERPNT -ErrorAction SilentlyContinue
if ($already) { throw "PowerPoint is already running; refusing" }
$ppt = New-Object -ComObject PowerPoint.Application
$sb = New-Object System.Text.StringBuilder
[void]$sb.AppendLine("slide,frame,row,col,cellL,cellT,cellW,cellH,line,left,top,width,height,text")
function F($v) { [string]::Format($inv, "{0:F3}", $v) }
function Dump-Table($slideNo, $shp, $sb) {
    $tbl = $shp.Table
    $rows = $tbl.Rows.Count; $cols = $tbl.Columns.Count
    $xs = @($shp.Left); for ($c = 1; $c -le $cols; $c++) { $xs += ($xs[-1] + $tbl.Columns.Item($c).Width) }
    $ys = @($shp.Top); for ($r = 1; $r -le $rows; $r++) { $ys += ($ys[-1] + $tbl.Rows.Item($r).Height) }
    for ($r = 1; $r -le $rows; $r++) {
        for ($c = 1; $c -le $cols; $c++) {
            try {
                $cell = $tbl.Cell($r, $c)
                $tr = $cell.Shape.TextFrame.TextRange
                if ($tr.Length -eq 0) { continue }
                for ($i = 1; $i -le 60; $i++) {
                    $ln = $tr.Lines($i, 1)
                    if ($ln.Length -eq 0) { break }
                    $t = $ln.Text -replace "[,\r\n\x0b]", " "
                    [void]$sb.AppendLine(("{0},{1},{2},{3},{4},{5},{6},{7},{8},{9},{10},{11},{12},{13}" -f $slideNo, $shp.Name, ($r - 1), ($c - 1), (F $xs[$c - 1]), (F $ys[$r - 1]), (F ($xs[$c] - $xs[$c - 1])), (F ($ys[$r] - $ys[$r - 1])), $i, (F $ln.BoundLeft), (F $ln.BoundTop), (F $ln.BoundWidth), (F $ln.BoundHeight), $t))
                }
            } catch { }
        }
    }
}
function Walk($slideNo, $shp, $sb) {
    if ($shp.Type -eq 6) { foreach ($g in $shp.GroupItems) { Walk $slideNo $g $sb } }
    elseif ($shp.HasTable) { Dump-Table $slideNo $shp $sb }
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
