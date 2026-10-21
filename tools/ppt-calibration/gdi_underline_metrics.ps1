# Windows' own (GDI) underline and strikeout metrics for a face at whole pixel ems -- OUTLINETEXTMETRIC's otmsUnderscorePosition / Size and
# otmsStrikeoutPosition / Size, which PowerPoint's export agrees with (fit_underline_model.py compares them with a plain rounding model).
# One line per face, weight (400 / 700) and em:  Face;weight;em;em 2048 asc A desc D ul pos P size S | strike pos P size S
# usage: powershell -NoProfile -ExecutionPolicy Bypass -File gdi_underline_metrics.ps1 [-Faces "Arial,Calibri"] [-Ppems "11,15,24"] > gdi.txt
param([string]$Faces = "Arial,Calibri,Times New Roman,Courier New,Cambria", [string]$Ppems = "11,12,13,15,16,19,21,24,27,32,37,43,48,59,72")
$src = @"
using System;
using System.Runtime.InteropServices;
public static class Gdi {
    [DllImport("gdi32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateFont(int h, int w, int esc, int ori, int weight, uint italic, uint underline, uint strike, uint charset, uint outPrec, uint clipPrec, uint quality, uint pitch, string face);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr hdc);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr hdc, IntPtr obj);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr hdc);
    [DllImport("gdi32.dll", CharSet = CharSet.Unicode)] static extern uint GetOutlineTextMetrics(IntPtr hdc, uint cb, byte[] buf);
    public static string Query(string face, int ppem, int weight) {
        IntPtr dc = CreateCompatibleDC(IntPtr.Zero);
        IntPtr f = CreateFont(-ppem, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4 /*ANTIALIASED*/, 0, face);
        IntPtr old = SelectObject(dc, f);
        uint n = GetOutlineTextMetrics(dc, 0, null);
        byte[] b = new byte[n];
        GetOutlineTextMetrics(dc, n, b);
        SelectObject(dc, old); DeleteObject(f); DeleteDC(dc);
        int em = BitConverter.ToInt32(b, 96);
        int strikeSize = BitConverter.ToInt32(b, 184), strikePos = BitConverter.ToInt32(b, 188), ulSize = BitConverter.ToInt32(b, 192), ulPos = BitConverter.ToInt32(b, 196);
        int asc = BitConverter.ToInt32(b, 100), desc = BitConverter.ToInt32(b, 104);
        return string.Format("em {0} asc {1} desc {2} ul pos {3} size {4} | strike pos {5} size {6}", em, asc, desc, ulPos, ulSize, strikePos, strikeSize);
    }
}
"@
Add-Type -TypeDefinition $src
foreach ($face in $Faces.Split(",")) {
    foreach ($w in 400, 700) {
        foreach ($p in $Ppems.Split(",")) {
            "{0};{1};{2};{3}" -f $face, $w, $p, [Gdi]::Query($face, [int]$p, $w)
        }
    }
}
