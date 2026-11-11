# Ask the installed PowerPoint whether it can open each .pptx in a folder.
#
# The strongest check an editing op can pass is that PowerPoint opens what
# it wrote. Unit tests cannot say that: in op set 0.19 the viewer's demo
# deck, built entirely by the engine's own ops with every test green, would
# not open at all (a partial `a:avLst` on a two-handle preset). Saving the
# deck after every step and running this over the folder found the step.
#
# Opening read-only, untitled and without a window makes a file PowerPoint
# would repair fail fast with "PowerPoint could not open the file" instead
# of waiting on a dialog. Windows with PowerPoint installed only; run as
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\ppt-open-check.ps1 -Dir <folder>
param(
    [Parameter(Mandatory = $true)][string]$Dir,
    [string]$Filter = "*.pptx"
)

$ppt = New-Object -ComObject PowerPoint.Application
$failed = 0
try {
    foreach ($f in (Get-ChildItem $Dir -Filter $Filter | Sort-Object Name)) {
        try {
            $deck = $ppt.Presentations.Open($f.FullName, -1, 0, 0)
            Write-Output "OK   $($f.Name) ($($deck.Slides.Count) slides)"
            $deck.Close()
        } catch {
            Write-Output "FAIL $($f.Name) : $($_.Exception.Message)"
            $failed++
        }
    }
} finally {
    $ppt.Quit()
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
}
exit $failed
