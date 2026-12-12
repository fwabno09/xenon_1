# Try the installer where Windows' antivirus is watching.
#
# Why this exists. On 2026-12-12 the antivirus that comes with Windows
# (Microsoft Defender) took the program that the first published preview
# installs for a threat, on a person's computer, and locked it away. The
# installer's trial (tools/preview_installer.py try) had passed on the
# runner and could say nothing about it: a hosted Windows runner's image has
# that antivirus installed, with its watching switched off and both drives
# excluded.
#
# What it does, on a hosted runner and nowhere else:
#
#   1. It switches the antivirus on for the rest of the job: the watching,
#      its questions to Microsoft's service, the day's signatures. It takes
#      the image's exclusions away.
#   2. It proves that this antivirus reports at all, with the industry's
#      harmless test file. One that stays silent about that file cannot
#      vouch for anything, and the step fails.
#   3. It does what a person does: the installer lies in the Downloads
#      folder, marked as a file from the internet; it is run; Xenon is
#      started with a click on its Start-menu entry.
#   4. It watches for -WatchSeconds. A report in the antivirus' own log, the
#      program taken away or made unreadable, or Xenon not answering at the
#      end: each one fails the step, and a preview that fails is not
#      published.
#   5. It closes Xenon and removes it again.
#
# What it cannot say. The antivirus' verdict on a new program without a
# publisher's signature comes from a statistical model and belongs to a day:
# a build that is left alone here can still be reported elsewhere or later
# (on that day one and the same installer was stopped on three runners and
# left alone on three others, in the same minutes). A pass means "not
# reported on this runner, with these signatures, in this many seconds",
# which is what the notice on the run's page says.
#
# The account goes to the run's page as one notice (and each failure as an
# error), because GitHub shows a job's log only to somebody who is signed
# in, and the run's page to anybody.
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools/preview_antivirus.ps1 -Setup dist/NAME-setup.exe
param(
    [Parameter(Mandatory = $true)][string]$Setup,
    [string]$Label = 'the installer',
    [int]$WatchSeconds = 180
)
$ErrorActionPreference = 'Continue'
$lines = New-Object System.Collections.Generic.List[string]
$failures = New-Object System.Collections.Generic.List[string]
$logName = 'Microsoft-Windows-Windows Defender/Operational'
$usualPort = 7391
# The folder of the self-check's test file begins with this, and a report
# that names it is a report about that file, not about Xenon.
$selfCheckMark = 'antivirus-self-check-'
$begun = Get-Date
$itsTool = Join-Path $env:ProgramFiles 'Windows Defender\MpCmdRun.exe'

# Each line goes to the job's summary as it is written, with the seconds
# since the start: should the step be stopped half-way, what it had seen by
# then is still on the run's page.
function Add-Line([string]$text) {
    $timed = '[' + ([int]((Get-Date) - $script:begun).TotalSeconds).ToString().PadLeft(3) + ' s] ' + $text
    $script:lines.Add($timed)
    Write-Host $timed
    Add-Summary @($timed)
}

function Add-Summary([string[]]$rows) {
    if (-not $env:GITHUB_STEP_SUMMARY) { return }
    $plain = New-Object System.Text.UTF8Encoding $false
    [System.IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, (($rows -join "`n") + "`n"), $plain)
}

# Start a program the way a script does and not the way a click does, and
# wait for it no longer than `seconds`. Started through the shell, a file
# that is marked as coming from the internet brings up a box ("do you want
# to run this file?") that nobody is there to answer. Returns the exit
# code, or nothing when the program had to be stopped.
function Start-Bounded([string]$file, [string]$arguments, [int]$seconds) {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $file
    $info.Arguments = $arguments
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $run = [System.Diagnostics.Process]::Start($info)
    if ($run.WaitForExit($seconds * 1000)) { return $run.ExitCode }
    try { $run.Kill() } catch { }
    return $null
}

function Add-Failure([string]$text) {
    $script:failures.Add($text)
    Add-Line ('FAILED: ' + $text)
}

# A click on the Start-menu entry goes through the shell, and so does this.
# When Windows will not start a program (one that the antivirus has locked,
# for instance) the shell shows a box and does not come back until somebody
# answers it. On a runner nobody does, and the job would wait for its time
# limit and tell nothing. So the click is made by a helper that can be
# ended. Returns whether the shell came back by itself.
function Start-WithAClick([string]$lnk, [int]$seconds) {
    $shell = Join-Path $env:SystemRoot 'System32\cmd.exe'
    $code = Start-Bounded $shell ('/c start "" "' + $lnk + '"') $seconds
    return ($null -ne $code)
}

function Get-StatusText {
    try {
        $s = Get-MpComputerStatus -ErrorAction Stop
        $parts = @(
            ('service=' + $s.AMServiceEnabled), ('antivirus=' + $s.AntivirusEnabled), ('mode=' + $s.AMRunningMode),
            ('realtime=' + $s.RealTimeProtectionEnabled), ('onaccess=' + $s.OnAccessProtectionEnabled),
            ('ioav=' + $s.IoavProtectionEnabled), ('behaviour=' + $s.BehaviorMonitorEnabled),
            ('tamper=' + $s.IsTamperProtected), ('signatures=' + $s.AntivirusSignatureVersion),
            ('of ' + $s.AntivirusSignatureLastUpdated), ('platform=' + $s.AMProductVersion),
            ('engine=' + $s.AMEngineVersion)
        )
        return ($parts -join ' ')
    } catch {
        return ('status not readable: ' + $_.Exception.Message)
    }
}

function Get-PreferenceText {
    try {
        $p = Get-MpPreference -ErrorAction Stop
        $parts = @(
            ('DisableRealtimeMonitoring=' + $p.DisableRealtimeMonitoring),
            ('DisableBlockAtFirstSeen=' + $p.DisableBlockAtFirstSeen),
            ('DisableIOAVProtection=' + $p.DisableIOAVProtection),
            ('DisableBehaviorMonitoring=' + $p.DisableBehaviorMonitoring),
            ('MAPSReporting=' + $p.MAPSReporting), ('SubmitSamplesConsent=' + $p.SubmitSamplesConsent),
            ('CloudBlockLevel=' + $p.CloudBlockLevel),
            ('exclusions=[' + (@($p.ExclusionPath) -join ';') + ']')
        )
        return ($parts -join ' ')
    } catch {
        return ('preferences not readable: ' + $_.Exception.Message)
    }
}

function Test-Readable([string]$path) {
    try {
        $f = [System.IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
        $f.Close()
        return 'yes'
    } catch {
        return ('NO: ' + $_.Exception.Message)
    }
}

# The antivirus' own reports: 1116 "found", 1117 "acted", 1118 and 1119 the
# two ways an action can fail.
function Get-Detections([datetime]$since) {
    try {
        $found = Get-WinEvent -FilterHashtable @{ LogName = $logName; Id = 1116, 1117, 1118, 1119; StartTime = $since } -ErrorAction Stop
    } catch {
        return @()
    }
    return @($found | Sort-Object TimeCreated)
}

# The reports that are not about the self-check's test file. The antivirus
# logs its action on that file up to half a minute after it found it, which
# is while Xenon is being watched.
function Get-ReportsOfXenon([datetime]$since) {
    return @(Get-Detections $since | Where-Object { $_.Message -notlike ('*' + $selfCheckMark + '*') })
}

function Format-Detection($record, [datetime]$from) {
    $want = 'Name:|Path:|Detection Type:|Detection Source:|Process Name:|Action:'
    $kept = ($record.Message -split "`r?`n" | Where-Object { $_ -match $want } | ForEach-Object { $_.Trim() }) -join '; '
    $after = [int]($record.TimeCreated - $from).TotalSeconds
    return ('+' + $after + 's event ' + $record.Id + ': ' + $kept)
}

function Enable-Antivirus {
    try {
        $svc = Get-Service WinDefend -ErrorAction Stop
        Add-Line ('service WinDefend: ' + $svc.Status + ', start type ' + $svc.StartType)
        if ($svc.Status -ne 'Running') { Start-Service WinDefend -ErrorAction Stop }
    } catch {
        Add-Line ('service: ' + $_.Exception.Message)
    }
    try {
        $p = Get-MpPreference -ErrorAction Stop
        foreach ($x in @($p.ExclusionPath)) { if ($x) { Remove-MpPreference -ExclusionPath $x } }
        foreach ($x in @($p.ExclusionProcess)) { if ($x) { Remove-MpPreference -ExclusionProcess $x } }
        foreach ($x in @($p.ExclusionExtension)) { if ($x) { Remove-MpPreference -ExclusionExtension $x } }
    } catch {
        Add-Line ('exclusions: ' + $_.Exception.Message)
    }
    # What a home computer has: everything watching, questions to
    # Microsoft's service allowed (2), safe samples sent when asked (1).
    $wanted = @(
        @{ DisableRealtimeMonitoring = $false }, @{ DisableBehaviorMonitoring = $false },
        @{ DisableBlockAtFirstSeen = $false }, @{ DisableIOAVProtection = $false },
        @{ DisableScriptScanning = $false }, @{ DisableArchiveScanning = $false },
        @{ MAPSReporting = 2 }, @{ SubmitSamplesConsent = 1 }
    )
    foreach ($one in $wanted) {
        try {
            Set-MpPreference @one -ErrorAction Stop
        } catch {
            Add-Line ('could not set ' + ($one.Keys -join ',') + ': ' + $_.Exception.Message)
        }
    }
    try {
        $code = Start-Bounded $itsTool '-SignatureUpdate' 300
        if ($null -eq $code) { Add-Line 'the day''s signatures: not fetched in 300 s' }
        elseif ($code -ne 0) { Add-Line ('the day''s signatures: code ' + $code) }
    } catch {
        Add-Line ('the day''s signatures: ' + $_.Exception.Message)
    }
    for ($i = 0; $i -lt 12; $i++) {
        try {
            if ((Get-MpComputerStatus -ErrorAction Stop).RealTimeProtectionEnabled) { break }
        } catch { }
        Start-Sleep -Seconds 5
    }
}

# Can the antivirus reach Microsoft's service, which is where a verdict on a
# program it has never seen comes from? Code 0 says yes.
function Test-CloudConnection {
    try {
        $code = Start-Bounded $itsTool '-ValidateMapsConnection' 90
        if ($null -eq $code) { Add-Line 'Microsoft''s service: no answer in 90 s' }
        else { Add-Line ('Microsoft''s service: asked, code ' + $code) }
    } catch {
        Add-Line ('Microsoft''s service: ' + $_.Exception.Message)
    }
}

# The industry's harmless test file, which every antivirus reports by
# agreement. It is kept in two pieces here so that this script is not itself
# the test file.
function Test-ReportsAtAll {
    $folder = Join-Path $env:TEMP ($selfCheckMark + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $folder | Out-Null
    $test = Join-Path $folder 'standard-test-file.com'
    $a = 'X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR-'
    $b = 'STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'
    $from = Get-Date
    try {
        [System.IO.File]::WriteAllText($test, $a + $b, [System.Text.Encoding]::ASCII)
    } catch {
        Add-Line ('self-check: writing the test file was refused: ' + $_.Exception.Message)
    }
    $how = ''
    for ($i = 0; $i -lt 12 -and -not $how; $i++) {
        Start-Sleep -Seconds 5
        if (-not (Test-Path $test)) { $how = 'the file was taken away' }
        elseif ((Test-Readable $test) -ne 'yes') { $how = 'the file can no longer be read' }
        elseif (@(Get-Detections $from).Count -gt 0) { $how = 'a report was logged' }
    }
    Start-Sleep -Seconds 5
    $events = (@(Get-Detections $from) | Select-Object -First 2 | ForEach-Object { Format-Detection $_ $from }) -join ' | '
    if ($how) {
        Add-Line ('self-check (the standard test file): reported, ' + $how + '; ' + $events)
    } else {
        Add-Failure 'the antivirus did not report the standard test file in 60 s, so its silence about Xenon would mean nothing'
    }
}

function Install-AsDownloaded {
    $downloads = Join-Path $env:USERPROFILE 'Downloads'
    New-Item -ItemType Directory -Force -Path $downloads | Out-Null
    $name = Split-Path $Setup -Leaf
    $copy = Join-Path $downloads $name
    Copy-Item -LiteralPath $Setup -Destination $copy -Force
    $project = 'https://github.com/' + $env:GITHUB_REPOSITORY
    $mark = @('[ZoneTransfer]', 'ZoneId=3', ('ReferrerUrl=' + $project), ('HostUrl=' + $project + '/releases/download/' + $name))
    Set-Content -LiteralPath $copy -Stream Zone.Identifier -Value $mark
    $digest = (Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash.ToLower()
    Add-Line ('installer: ' + $name + ', ' + (Get-Item -LiteralPath $copy).Length + ' bytes, sha256 ' + $digest + ', marked as a file from the internet')
    $log = Join-Path $env:TEMP 'antivirus-trial-setup.log'
    try {
        $code = Start-Bounded $copy ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- "/LOG=' + $log + '"') 180
        if ($null -eq $code) { Add-Failure 'the installer was still running after 180 s and was stopped' }
        elseif ($code -ne 0) { Add-Failure ('the installer ended with code ' + $code) }
        else { Add-Line 'the installer ended with code 0' }
    } catch {
        Add-Failure ('the installer could not be started: ' + $_.Exception.Message)
    }
}

function Get-Listeners {
    return @(Get-NetTCPConnection -LocalPort $usualPort -State Listen -ErrorAction SilentlyContinue).Count
}

function Watch-Installed([datetime]$since, [string]$exe, [string]$lnk) {
    Add-Line ('installed: program there=' + (Test-Path $exe) + ', Start-menu entry there=' + (Test-Path $lnk))
    $started = Get-Date
    $click = 'failed'
    try {
        if (Start-WithAClick $lnk 30) { $click = 'came back' } else { $click = 'ended' }
    } catch {
        Add-Failure ('the start from the Start-menu entry failed: ' + $_.Exception.Message)
    }
    $deadline = (Get-Date).AddSeconds($WatchSeconds)
    if ($click -eq 'came back') {
        Add-Line 'started with a click on the Start-menu entry'
    } else {
        $deadline = (Get-Date).AddSeconds(20)
    }
    if ($click -eq 'ended') {
        Add-Failure ('the click on the Start-menu entry had not come back after 30 s and was ended, as when Windows shows a box about a program that it will not start; can the program be read: ' + (Test-Readable $exe))
    }
    $first = $null
    $cameUp = $false
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 5
        if (-not $cameUp -and (Get-Listeners) -gt 0) {
            $cameUp = $true
            Add-Line ('Xenon answers on its usual address after ' + [int]((Get-Date) - $started).TotalSeconds + ' s')
        }
        if (-not $first -and @(Get-ReportsOfXenon $since).Count -gt 0) {
            $first = Get-Date
            $deadline = $first.AddSeconds(20)
        }
    }
    $found = @(Get-ReportsOfXenon $since)
    $there = Test-Path $exe
    $readable = 'gone'
    if ($there) { $readable = Test-Readable $exe }
    $alive = @(Get-Process -Name 'Xenon' -ErrorAction SilentlyContinue).Count
    $listening = Get-Listeners
    Add-Line ('after ' + [int]((Get-Date) - $started).TotalSeconds + ' s: program there=' + $there + ', Xenon processes=' + $alive + ', listeners on its address=' + $listening + ', readable=' + $readable)
    if ($found.Count -gt 0) {
        Add-Failure ('the antivirus reported it, ' + $found.Count + ' events')
        foreach ($r in @($found | Select-Object -First 6)) { Add-Line ('  ' + (Format-Detection $r $since)) }
    }
    if ($readable -eq 'gone') {
        Add-Failure 'the installed program is gone'
    } elseif ($readable -ne 'yes') {
        # Seen on 2026-12-12 with no report in the log: the antivirus lets
        # a running Xenon go on and refuses the file to whoever opens it
        # next, which is how Windows comes to say that it cannot start it.
        Add-Failure ('the antivirus no longer lets the installed program be read (' + $readable + ')')
    } else {
        try {
            $digest = (Get-FileHash -LiteralPath $exe -Algorithm SHA256 -ErrorAction Stop).Hash.ToLower()
            Add-Line ('the installed program: ' + (Get-Item -LiteralPath $exe).Length + ' bytes, sha256 ' + $digest)
        } catch {
            Add-Line ('the installed program could not be read through: ' + $_.Exception.Message)
        }
    }
    if ($listening -eq 0) { Add-Failure 'Xenon does not answer on its usual address at the end of the watch' }
}

function Remove-Installed([string]$app) {
    Get-Process -Name 'Xenon' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
    $uninstaller = Join-Path $app 'unins000.exe'
    if (-not (Test-Path $uninstaller)) { return }
    try {
        $null = Start-Bounded $uninstaller '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' 120
        Start-Sleep -Seconds 10
        Add-Line ('removed again: program there=' + (Test-Path (Join-Path $app 'Xenon.exe')))
    } catch {
        Add-Line ('removing it again: ' + $_.Exception.Message)
    }
}

function Publish-Account {
    $text = ($script:lines -join "`n")
    $escaped = $text.Replace('%', '%25').Replace("`r", '%0D').Replace("`n", '%0A')
    Write-Host ('::notice title=the antivirus trial of ' + $Label + '::' + $escaped)
    foreach ($f in $script:failures) {
        Write-Host ('::error title=the antivirus trial of ' + $Label + '::' + $f.Replace('%', '%25').Replace("`n", '%0A'))
    }
    Add-Summary @('```', '')
}

# It changes the antivirus' settings and writes a test file that an
# antivirus reports: on a runner that is thrown away after the job, and
# never on a person's computer.
if ($env:GITHUB_ACTIONS -ne 'true') {
    Write-Host 'This trial changes the settings of the antivirus. It runs on a hosted GitHub runner only (GITHUB_ACTIONS=true), never on a computer somebody uses.'
    exit 2
}
if (-not (Test-Path -LiteralPath $Setup)) {
    Write-Host ('::error title=the antivirus trial::there is no installer at ' + $Setup)
    exit 2
}

$app = Join-Path $env:LOCALAPPDATA 'Programs\Xenon'
$exe = Join-Path $app 'Xenon.exe'
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Xenon.lnk'
if (Test-Path $exe) {
    Write-Host ('::error title=the antivirus trial::Xenon is installed here already (' + $exe + '); the trial is for a computer without it')
    exit 2
}

Add-Summary @(('### The antivirus trial of ' + $Label), '', '```')
Add-Line ('the antivirus trial of ' + $Label + ': ' + (Split-Path $Setup -Leaf) + ', watched for ' + $WatchSeconds + ' s')
Add-Line ('as the image has it: ' + (Get-StatusText))
Add-Line ('as the image has it: ' + (Get-PreferenceText))
Enable-Antivirus
Add-Line ('switched on:         ' + (Get-StatusText))
Add-Line ('switched on:         ' + (Get-PreferenceText))
Test-CloudConnection
Test-ReportsAtAll
$since = Get-Date
Install-AsDownloaded
Watch-Installed $since $exe $lnk
Remove-Installed $app
if ($failures.Count -eq 0) {
    Add-Line ('RESULT: not reported. Windows'' antivirus on this runner, with these signatures, left the installed Xenon alone for ' + $WatchSeconds + ' s')
} else {
    Add-Line ('RESULT: ' + $failures.Count + ' failed')
}
Publish-Account
if ($failures.Count -gt 0) { exit 1 }
exit 0
