# PowerPoint's own layout of every chart on a list of (deck copy, slide) pairs, read through the chart object model: one CSV row per chart element.
#   InCsv:  deck,slide,label           (deck = path to a COPY of a deck; the script opens it read-write without a window and never saves it)
#   OutCsv: label,part,k,v             (part = shape / title / legend / plot / valax / catax / ser / group; k = property; v = its value in points or text)
# Refuses to run when PowerPoint is already running (it never drives somebody else's session).
param([Parameter(Mandatory = $true)][string]$InCsv, [Parameter(Mandatory = $true)][string]$OutCsv)
$ErrorActionPreference = "Stop"
$inv = [Globalization.CultureInfo]::InvariantCulture
$already = Get-Process POWERPNT -ErrorAction SilentlyContinue
if ($already) { throw "PowerPoint is already running (pid $($already.Id)); refusing to drive someone else's session" }
$rows = Import-Csv $InCsv
$out = New-Object System.Text.StringBuilder
[void]$out.AppendLine("label,part,k,v")
function Emit($label, $part, $k, $v) {
    $s = if ($v -is [double] -or $v -is [single]) { [string]::Format($inv, "{0:F4}", $v) } else { [string]$v }
    $s = $s.Replace('"', "'").Replace("`r", " ").Replace("`n", " ")
    [void]$script:out.AppendLine(('{0},{1},{2},"{3}"' -f $label, $part, $k, $s))
}
function Try-Emit($label, $part, $k, [scriptblock]$get) {
    try { $v = & $get; Emit $label $part $k $v } catch { Emit $label $part $k ("ERR " + $_.Exception.Message.Split("`n")[0]) }
}
$ppt = New-Object -ComObject PowerPoint.Application
try {
    $byDeck = $rows | Group-Object deck
    foreach ($g in $byDeck) {
        $pres = $ppt.Presentations.Open($g.Name, 0, 0, 0)
        try {
            foreach ($r in $g.Group) {
                $label = $r.label
                $sl = $pres.Slides.Item([int]$r.slide)
                $n = 0
                foreach ($shp in $sl.Shapes) {
                    if (-not $shp.HasChart) { continue }
                    $n++
                    $lab = if ($n -eq 1) { $label } else { "$label#$n" }
                    $ch = $shp.Chart
                    Emit $lab "shape" "rect" ("{0:F3} {1:F3} {2:F3} {3:F3}" -f $shp.Left, $shp.Top, $shp.Width, $shp.Height)
                    Try-Emit $lab "chart" "type" { $ch.ChartType }
                    Try-Emit $lab "chart" "area" { "{0:F3} {1:F3}" -f $ch.ChartArea.Width, $ch.ChartArea.Height }
                    Try-Emit $lab "chart" "hasTitle" { $ch.HasTitle }
                    Try-Emit $lab "chart" "hasLegend" { $ch.HasLegend }
                    if ($ch.HasTitle) {
                        Try-Emit $lab "title" "text" { $ch.ChartTitle.Text }
                        Try-Emit $lab "title" "rect" { "{0:F3} {1:F3} {2:F3} {3:F3}" -f $ch.ChartTitle.Left, $ch.ChartTitle.Top, $ch.ChartTitle.Width, $ch.ChartTitle.Height }
                        Try-Emit $lab "title" "font" { "{0} bold={1} name={2}" -f $ch.ChartTitle.Font.Size, $ch.ChartTitle.Font.Bold, $ch.ChartTitle.Font.Name }
                    }
                    if ($ch.HasLegend) {
                        Try-Emit $lab "legend" "rect" { "{0:F3} {1:F3} {2:F3} {3:F3}" -f $ch.Legend.Left, $ch.Legend.Top, $ch.Legend.Width, $ch.Legend.Height }
                        Try-Emit $lab "legend" "pos" { $ch.Legend.Position }
                        Try-Emit $lab "legend" "font" { "{0} bold={1} name={2}" -f $ch.Legend.Font.Size, $ch.Legend.Font.Bold, $ch.Legend.Font.Name }
                    }
                    Try-Emit $lab "plot" "inside" { "{0:F3} {1:F3} {2:F3} {3:F3}" -f $ch.PlotArea.InsideLeft, $ch.PlotArea.InsideTop, $ch.PlotArea.InsideWidth, $ch.PlotArea.InsideHeight }
                    Try-Emit $lab "plot" "outer" { "{0:F3} {1:F3} {2:F3} {3:F3}" -f $ch.PlotArea.Left, $ch.PlotArea.Top, $ch.PlotArea.Width, $ch.PlotArea.Height }
                    foreach ($t in 1, 2) {
                        $nm = if ($t -eq 1) { "catax" } else { "valax" }
                        $has = $false
                        try { $has = $ch.HasAxis($t) } catch { $has = $true }
                        if (-not $has) { continue }
                        Try-Emit $lab $nm "rect" { $a = $ch.Axes($t); "{0:F3} {1:F3} {2:F3} {3:F3}" -f $a.Left, $a.Top, $a.Width, $a.Height }
                        Try-Emit $lab $nm "ticklabels" { $a = $ch.Axes($t); "size={0} bold={1} name={2} orient={3} pos={4}" -f $a.TickLabels.Font.Size, $a.TickLabels.Font.Bold, $a.TickLabels.Font.Name, $a.TickLabels.Orientation, $a.TickLabelPosition }
                        if ($t -eq 2) {
                            Try-Emit $lab $nm "scale" { $a = $ch.Axes(2); "min={0} max={1} major={2} minor={3} minAuto={4} maxAuto={5} majorAuto={6}" -f $a.MinimumScale, $a.MaximumScale, $a.MajorUnit, $a.MinorUnit, $a.MinimumScaleIsAuto, $a.MaximumScaleIsAuto, $a.MajorUnitIsAuto }
                            Try-Emit $lab $nm "numfmt" { $ch.Axes(2).TickLabels.NumberFormat }
                        }
                    }
                    Try-Emit $lab "ser" "count" { $ch.SeriesCollection().Count }
                    Try-Emit $lab "ser" "labels" { $c = $ch.SeriesCollection().Count; $o = @(); for ($i = 1; $i -le $c; $i++) { $o += [string]$ch.SeriesCollection($i).HasDataLabels }; $o -join "," }
                    Try-Emit $lab "dlbl" "rects" {
                        $c = $ch.SeriesCollection().Count; $o = @()
                        for ($i = 1; $i -le $c; $i++) {
                            $sr = $ch.SeriesCollection($i)
                            if (-not $sr.HasDataLabels) { continue }
                            $np = $sr.Points().Count
                            for ($j = 1; $j -le $np; $j++) {
                                $d = $sr.Points($j).DataLabel
                                $o += ("{0}.{1}: {2:F3} {3:F3} {4:F3} {5:F3}" -f $i, $j, $d.Left, $d.Top, $d.Width, $d.Height)
                            }
                        }
                        $o -join "; "
                    }
                    Try-Emit $lab "group" "gap" { "gap={0} overlap={1}" -f $ch.ChartGroups(1).GapWidth, $ch.ChartGroups(1).Overlap }
                }
                if ($n -eq 0) { Emit $label "slide" "nochart" "1" }
            }
        }
        finally { $pres.Saved = -1; $pres.Close() }
    }
}
finally {
    $ppt.Quit()
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt)
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
}
[IO.File]::WriteAllText($OutCsv, $out.ToString(), (New-Object System.Text.UTF8Encoding($false)))
Write-Output ("wrote " + $OutCsv)
