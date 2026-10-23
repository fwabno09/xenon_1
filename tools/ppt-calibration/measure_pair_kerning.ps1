# Pen positions and advances, as PowerPoint lays them out, for a list of short strings in one face at one size: the oracle behind report_pair_kerning.py.
# TextRange.Characters(i, 1).BoundLeft is the pen position of character i (the left of character 2 minus the left of character 1 is the first
# character's advance plus the pair's kerning); BoundWidth carries a constant +0.005 pt.
# Input CSV: header "cps", each row hex codepoints joined by '+' (e.g. 0041+0056 is "AV").
# Output CSV: cps,l1,w1,l2,w2   (left/width of character 1 and of character 2, points; l2/w2 empty for a 1-char string)
# Builds a throwaway presentation in a hidden instance (nothing of the user's is opened) and refuses to run if PowerPoint is already up.
param(
    [Parameter(Mandatory = $true)][string]$InCsv,
    [Parameter(Mandatory = $true)][string]$OutCsv,
    [string]$Face = "Calibri",
    [double]$Size = 100,
    [int]$Bold = 0,
    [int]$Italic = 0
)
$ErrorActionPreference = "Stop"
$inv = [Globalization.CultureInfo]::InvariantCulture
$already = Get-Process POWERPNT -ErrorAction SilentlyContinue
if ($already) { throw "PowerPoint is already running (pid $($already.Id)); refusing to drive someone else's session" }
$rows = Import-Csv $InCsv
$ppt = New-Object -ComObject PowerPoint.Application
$out = New-Object System.Text.StringBuilder
[void]$out.AppendLine("cps,l1,w1,l2,w2")
try {
    $pres = $ppt.Presentations.Add(0)
    try {
        $slide = $pres.Slides.AddSlide(1, $pres.SlideMaster.CustomLayouts.Item(7))
        $shp = $slide.Shapes.AddTextbox(1, 20, 20, 800, 200)
        $tf = $shp.TextFrame
        $tf.WordWrap = 0
        $tf.AutoSize = 0
        $tf.MarginLeft = 0; $tf.MarginRight = 0; $tf.MarginTop = 0; $tf.MarginBottom = 0
        $tr = $tf.TextRange
        $tr.Font.Name = $Face
        $tr.Font.Size = $Size
        $tr.Font.Bold = $(if ($Bold) { -1 } else { 0 })
        $tr.Font.Italic = $(if ($Italic) { -1 } else { 0 })
        $n = 0
        foreach ($r in $rows) {
            $s = -join ($r.cps.Split("+") | ForEach-Object { [char]::ConvertFromUtf32([Convert]::ToInt32($_, 16)) })
            $tr = $tf.TextRange
            $tr.Text = $s
            $tr.Font.Name = $Face
            $tr.Font.Size = $Size
            $tr.Font.Bold = $(if ($Bold) { -1 } else { 0 })
            $tr.Font.Italic = $(if ($Italic) { -1 } else { 0 })
            $c1 = $tr.Characters(1, 1)
            $l1 = [string]::Format($inv, "{0:F4}", $c1.BoundLeft)
            $w1 = [string]::Format($inv, "{0:F4}", $c1.BoundWidth)
            $l2 = ""; $w2 = ""
            if ($s.Length -ge 2) {
                $c2 = $tr.Characters(2, 1)
                $l2 = [string]::Format($inv, "{0:F4}", $c2.BoundLeft)
                $w2 = [string]::Format($inv, "{0:F4}", $c2.BoundWidth)
            }
            [void]$out.AppendLine("$($r.cps),$l1,$w1,$l2,$w2")
            $n++
        }
        Set-Content -Path $OutCsv -Value $out.ToString() -Encoding ASCII
        Write-Output ("{0}: {1} strings measured in {2} {3} pt" -f $OutCsv, $n, $Face, $Size)
    }
    finally {
        $pres.Saved = -1
        $pres.Close()
    }
}
finally {
    $ppt.Quit()
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt)
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
