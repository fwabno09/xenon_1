# The pen position of EVERY character of a styled line as PowerPoint lays it out: TextRange.Characters(i, 1).BoundLeft for i = 1..N, one text box (no wrap, no
# insets) holding the runs of a RUNS CSV in one face at one size. The position-level oracle behind report_char_lefts.py: where the engine's cumulative glyph
# advances and PowerPoint's pen positions part company is the glyph, pair or rounding rule that differs.
# Input CSV: header "bold,underline,cps"; one row per run, cps = hex codepoints joined by '+'; bold/underline are 0 or 1.
# Output CSV: i,cp,left   (character index, its codepoint in hex, BoundLeft in points; the box starts at 20 pt).
# Builds a throwaway presentation in a hidden instance and refuses to run if PowerPoint is already up.
param(
    [Parameter(Mandatory = $true)][string]$InCsv,
    [Parameter(Mandatory = $true)][string]$OutCsv,
    [string]$Face = "Calibri",
    [double]$Size = 14
)
$ErrorActionPreference = "Stop"
$inv = [Globalization.CultureInfo]::InvariantCulture
$already = Get-Process POWERPNT -ErrorAction SilentlyContinue
if ($already) { throw "PowerPoint is already running (pid $($already.Id)); refusing to drive someone else's session" }
$rows = Import-Csv $InCsv
$ppt = New-Object -ComObject PowerPoint.Application
$out = New-Object System.Text.StringBuilder
[void]$out.AppendLine("i,cp,left")
try {
    $pres = $ppt.Presentations.Add(0)
    try {
        $slide = $pres.Slides.AddSlide(1, $pres.SlideMaster.CustomLayouts.Item(7))
        $shp = $slide.Shapes.AddTextbox(1, 20, 20, 900, 100)
        $tf = $shp.TextFrame
        $tf.WordWrap = 0
        $tf.AutoSize = 0
        $tf.MarginLeft = 0; $tf.MarginRight = 0; $tf.MarginTop = 0; $tf.MarginBottom = 0
        $texts = @()
        foreach ($r in $rows) {
            $texts += -join ($r.cps.Split("+") | ForEach-Object { [char]::ConvertFromUtf32([Convert]::ToInt32($_, 16)) })
        }
        $tr = $tf.TextRange
        $tr.Text = -join $texts
        $tr.Font.Name = $Face
        $tr.Font.Size = $Size
        $tr.Font.Bold = 0
        $tr.Font.Underline = 0
        $pos = 1
        for ($k = 0; $k -lt $rows.Count; $k++) {
            $len = $texts[$k].Length
            $seg = $tf.TextRange.Characters($pos, $len)
            if ($rows[$k].bold -eq "1") { $seg.Font.Bold = -1 }
            if ($rows[$k].underline -eq "1") { $seg.Font.Underline = -1 }
            $pos += $len
        }
        $all = $tf.TextRange
        $n = $all.Length
        for ($i = 1; $i -le $n; $i++) {
            $c = $all.Characters($i, 1)
            $cp = [Convert]::ToString([int][char]$c.Text, 16).ToUpper().PadLeft(4, "0")
            [void]$out.AppendLine(("{0},{1},{2}" -f $i, $cp, [string]::Format($inv, "{0:F4}", $c.BoundLeft)))
        }
        Set-Content -Path $OutCsv -Value $out.ToString() -Encoding ASCII
        Write-Output ("{0}: {1} characters in {2} {3} pt" -f $OutCsv, $n, $Face, $Size)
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
