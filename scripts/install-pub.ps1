<#
  Installs (or updates) a Hop pub on Windows as a background task that starts
  at boot and restarts if it stops. Run in PowerShell **as Administrator**:

    irm https://raw.githubusercontent.com/nareshkarthigeyan/hop/main/scripts/install-pub.ps1 | iex

  With options:

    & ([scriptblock]::Create((irm https://raw.githubusercontent.com/nareshkarthigeyan/hop/main/scripts/install-pub.ps1))) -Name "Our pub"
    & ([scriptblock]::Create((irm https://raw.githubusercontent.com/nareshkarthigeyan/hop/main/scripts/install-pub.ps1))) -Uninstall

  Or from an unpacked release folder:  .\install-pub.ps1 [-Name "Our pub"]

  Options:
    -Name NAME        the pub's display name (or $env:HOP_PUB_NAME); kept on update
    -Version X.Y.Z    install that release instead of the latest (or $env:HOP_VERSION)
    -Identity FILE    run the pub with an existing identity.key
    -PubArgs "..."    extra hop-pub flags, e.g. "--invite-only" (or $env:HOP_PUB_ARGS); kept on update
    -From DIR         install from an unpacked release folder, no download
    -Uninstall        remove the task, firewall rule and binaries (data is kept)
    -Purge            with -Uninstall, also delete the data, identity and logs
  $env:HOP_RELEASE_BASE overrides the release API base
  (default https://api.github.com/repos/nareshkarthigeyan/hop).

  Layout: %ProgramData%\Hop\bin (hop-pub.exe, hop.exe), \pub-data (identity
  and database), \logs\hop-pub.log, \run-pub.cmd (the loop the task runs).
  The task "\Hop\Hop pub" runs as LOCAL SERVICE.
#>
[CmdletBinding()]
param(
  [string]$Name = $env:HOP_PUB_NAME,
  [string]$Version = $env:HOP_VERSION,
  [string]$Identity = "",
  $PubArgs = $null,
  [string]$From = "",
  [switch]$Uninstall,
  [switch]$Purge
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest is very slow with the progress bar
try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch {}

$Repo      = 'nareshkarthigeyan/hop'
$Api       = if ($env:HOP_RELEASE_BASE) { $env:HOP_RELEASE_BASE.TrimEnd('/') } else { "https://api.github.com/repos/$Repo" }
$OneLiner  = "irm https://raw.githubusercontent.com/$Repo/main/scripts/install-pub.ps1 | iex"
$Root      = Join-Path $env:ProgramData 'Hop'
$BinDir    = Join-Path $Root 'bin'
$Data      = Join-Path $Root 'pub-data'
$LogDir    = Join-Path $Root 'logs'
$LogFile   = Join-Path $LogDir 'hop-pub.log'
$Wrapper   = Join-Path $Root 'run-pub.cmd'
$Settings  = Join-Path $Root 'pub-settings.json'
$TaskName  = 'Hop pub'
$TaskPath  = '\Hop\'
$RuleName  = 'HopPub-UDP-7777'
$Platform  = 'windows-x86_64'
if ($null -eq $PubArgs -and $null -ne $env:HOP_PUB_ARGS) { $PubArgs = $env:HOP_PUB_ARGS }
if ($env:HOP_PUB_UNINSTALL -eq '1') { $Uninstall = $true }

function Say([string]$m) { Write-Host $m }
function Fail([string]$m) { throw "install-pub: $m" }

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
  [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { Fail 'run this in PowerShell opened as Administrator (right-click PowerShell -> Run as administrator).' }

switch ($env:PROCESSOR_ARCHITECTURE) {
  'AMD64' { }
  'ARM64' { Say 'Windows on ARM: using the x86_64 build (runs under emulation).' }
  default { Fail "unsupported CPU: $($env:PROCESSOR_ARCHITECTURE) (64-bit Windows is needed)" }
}

function Stop-Pub {
  $t = Get-ScheduledTask -TaskName $TaskName -TaskPath $TaskPath -ErrorAction SilentlyContinue
  if ($t) { Stop-ScheduledTask -TaskName $TaskName -TaskPath $TaskPath -ErrorAction SilentlyContinue }
  $exe = Join-Path $BinDir 'hop-pub.exe'
  Get-Process -Name 'hop-pub' -ErrorAction SilentlyContinue |
    Where-Object { -not $_.Path -or $_.Path -ieq $exe } |
    Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 500
}

# ------------------------------------------------------------------ uninstall
if ($Uninstall) {
  Say 'Removing the Hop pub...'
  Stop-Pub
  Unregister-ScheduledTask -TaskName $TaskName -TaskPath $TaskPath -Confirm:$false -ErrorAction SilentlyContinue
  Remove-NetFirewallRule -Name $RuleName -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $BinDir, $Wrapper, $Settings -ErrorAction SilentlyContinue
  if ($Purge) {
    Remove-Item -Recurse -Force $Data, $LogDir -ErrorAction SilentlyContinue
    if (-not (Get-ChildItem $Root -ErrorAction SilentlyContinue)) { Remove-Item -Force $Root -ErrorAction SilentlyContinue }
    Say 'Removed the pub, its data, identity and logs.'
  } else {
    Say 'Removed the pub task, firewall rule and binaries.'
    if (Test-Path $Data) {
      Say "Its data and identity are kept in $Data (back up identity.key if you may bring"
      Say "this pub back). Logs: $LogDir. To delete them too, run the uninstall with -Purge."
    }
  }
  return
}

# ------------------------------------------------------------------- download
$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("hop-pub-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $Tmp | Out-Null
try {
  if ($Identity) {
    if (-not (Test-Path -PathType Leaf $Identity)) { Fail "-Identity: no such file: $Identity" }
    $Identity = (Resolve-Path $Identity).Path
  }
  if (-not $From -and -not $Version -and $PSScriptRoot -and
      (Test-Path (Join-Path $PSScriptRoot 'hop-pub.exe')) -and (Test-Path (Join-Path $PSScriptRoot 'hop.exe'))) {
    $From = $PSScriptRoot
  }

  $RelVersion = ''
  if ($From) {
    $Src = (Resolve-Path $From).Path
    if (-not (Test-Path (Join-Path $Src 'hop-pub.exe'))) { Fail "$Src has no hop-pub.exe" }
    if ((Split-Path -Leaf $Src) -match "^hop-pub-(.+)-$Platform$") { $RelVersion = $Matches[1] }
    Say "Installing from $Src"
  } else {
    $Version = "$Version".TrimStart('v')
    $relUrl = if ($Version) { "$Api/releases/tags/v$Version" } else { "$Api/releases/latest" }
    $headers = @{ 'User-Agent' = 'hop-pub-installer'; 'Accept' = 'application/vnd.github+json' }
    try { $rel = Invoke-RestMethod -UseBasicParsing -Headers $headers -Uri $relUrl }
    catch { Fail "couldn't read $relUrl ($($_.Exception.Message))" }
    $asset = $rel.assets | Where-Object { $_.name -like "hop-pub-*-$Platform.zip" } | Select-Object -First 1
    $sums  = $rel.assets | Where-Object { $_.name -eq 'SHA256SUMS' } | Select-Object -First 1
    if (-not $asset) { Fail "the $(if ($Version) { $Version } else { 'latest' }) release has no hop-pub build for $Platform" }
    if (-not $sums)  { Fail 'the release has no SHA256SUMS, so the download cannot be checked' }
    $zip = Join-Path $Tmp $asset.name
    Say "Downloading $($asset.name)..."
    Invoke-WebRequest -UseBasicParsing -Headers @{ 'User-Agent' = 'hop-pub-installer' } -Uri $sums.browser_download_url -OutFile (Join-Path $Tmp 'SHA256SUMS')
    Invoke-WebRequest -UseBasicParsing -Headers @{ 'User-Agent' = 'hop-pub-installer' } -Uri $asset.browser_download_url -OutFile $zip
    $want = $null
    foreach ($line in Get-Content (Join-Path $Tmp 'SHA256SUMS')) {
      if ($line.Trim() -match '^([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
        if (($Matches[2] -split '/')[-1] -eq $asset.name) { $want = $Matches[1].ToLower(); break }
      }
    }
    if (-not $want) { Fail "SHA256SUMS doesn't list $($asset.name)" }
    $got = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
    if ($want -ne $got) { Fail "checksum mismatch for $($asset.name) (expected $want, got $got); not installing" }
    Say "Checksum OK ($got)"
    Expand-Archive -Path $zip -DestinationPath (Join-Path $Tmp 'x') -Force
    $exe = Get-ChildItem -Recurse -Path (Join-Path $Tmp 'x') -Filter 'hop-pub.exe' | Select-Object -First 1
    if (-not $exe) { Fail "$($asset.name) has no hop-pub.exe" }
    $Src = $exe.DirectoryName
    if ($asset.name -match "^hop-pub-(.+)-$Platform\.zip$") { $RelVersion = $Matches[1] }
  }

  # ---------------------------------------------------- settings (kept on update)
  $old = $null
  if (Test-Path $Settings) { try { $old = Get-Content -Raw $Settings | ConvertFrom-Json } catch {} }
  if (-not $Name) { if ($old -and $old.name) { $Name = $old.name } else { $Name = 'Hop pub' } }
  if ($null -eq $PubArgs) { if ($old -and $old.args) { $PubArgs = $old.args } else { $PubArgs = '' } }

  # -------------------------------------------------------------------- install
  $fresh = -not (Test-Path (Join-Path $Data 'identity.key'))
  Stop-Pub
  foreach ($d in $Root, $BinDir, $Data, $LogDir) { New-Item -ItemType Directory -Force $d | Out-Null }
  Copy-Item -Force (Join-Path $Src 'hop-pub.exe'), (Join-Path $Src 'hop.exe') $BinDir
  foreach ($f in 'README.md', 'install-pub.ps1') {
    if (Test-Path (Join-Path $Src $f)) { Copy-Item -Force (Join-Path $Src $f) $Root }
  }

  if ($Identity) {
    Say ''
    Say "NOTICE: this pub will use the identity in $Identity."
    Say '  An identity must run on ONE machine at a time. Stop the pub everywhere else'
    Say '  that uses this identity.key before this one starts, or the two will fight'
    Say "  over members' connections."
    Say ''
    $cur = Join-Path $Data 'identity.key'
    if ((Test-Path $cur) -and ((Get-FileHash $cur).Hash -ne (Get-FileHash $Identity).Hash)) {
      $moved = "$Data.replaced-$(Get-Date -Format yyyyMMddHHmmss)"
      Move-Item $Data $moved
      New-Item -ItemType Directory -Force $Data | Out-Null
      Say "The previous identity and data were moved to $moved"
    }
    Copy-Item -Force $Identity $cur
    $fresh = $false
  }

  # Only SYSTEM, Administrators and the pub (LOCAL SERVICE) may read the
  # identity; the pub may write its data and logs.
  & icacls.exe $Data /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-19:(OI)(CI)M' /T /Q | Out-Null
  if ($LASTEXITCODE -ne 0) { Fail "couldn't set permissions on $Data" }
  & icacls.exe $LogDir /grant '*S-1-5-19:(OI)(CI)M' /Q | Out-Null

  @{ name = $Name; args = $PubArgs } | ConvertTo-Json | Set-Content -Encoding UTF8 $Settings

  # cmd.exe: inside set "X=...", only % needs escaping.
  $cmdName = $Name -replace '%', '%%'
  $cmdArgs = $PubArgs -replace '%', '%%'
  $wrapperText = @"
@echo off
rem Runs hop-pub, restarting it 5 s after it exits. Started at boot by the
rem scheduled task "\Hop\Hop pub" (written by install-pub.ps1; re-run it to change settings).
set "HOP_PUB_NAME=$cmdName"
set "HOP_PUB_LISTEN=0.0.0.0:7777"
set "RUST_LOG=info,iroh=warn,noq=warn"
set "NO_COLOR=1"
set "LOG=$LogFile"
:loop
if exist "%LOG%" for %%F in ("%LOG%") do if %%~zF GTR 10485760 move /y "%LOG%" "%LOG%.1" >nul
echo [%DATE% %TIME%] starting hop-pub>> "%LOG%"
"$BinDir\hop-pub.exe" --data-dir "$Data" $cmdArgs >> "%LOG%" 2>&1
echo [%DATE% %TIME%] hop-pub exited with code %ERRORLEVEL%>> "%LOG%"
ping -n 6 127.0.0.1 >nul
goto loop
"@
  Set-Content -Encoding ASCII -Path $Wrapper -Value $wrapperText

  $action    = New-ScheduledTaskAction -Execute "$env:SystemRoot\System32\cmd.exe" -Argument "/d /c `"$Wrapper`""
  $trigger   = New-ScheduledTaskTrigger -AtStartup
  $settingsSet = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable `
    -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew
  $desc = 'Hop pub: always-on Hop node (https://github.com/nareshkarthigeyan/hop)'
  $RunAs = 'LOCAL SERVICE'
  try {
    $principal = New-ScheduledTaskPrincipal -UserId 'NT AUTHORITY\LOCAL SERVICE' -LogonType ServiceAccount
    Register-ScheduledTask -TaskName $TaskName -TaskPath $TaskPath -Action $action -Trigger $trigger -Principal $principal `
      -Settings $settingsSet -Description $desc -Force | Out-Null
  } catch {
    # Some editions refuse LOCAL SERVICE for tasks; SYSTEM always works.
    $RunAs = 'SYSTEM'
    $principal = New-ScheduledTaskPrincipal -UserId 'NT AUTHORITY\SYSTEM' -LogonType ServiceAccount
    Register-ScheduledTask -TaskName $TaskName -TaskPath $TaskPath -Action $action -Trigger $trigger -Principal $principal `
      -Settings $settingsSet -Description $desc -Force | Out-Null
  }

  Remove-NetFirewallRule -Name $RuleName -ErrorAction SilentlyContinue
  New-NetFirewallRule -Name $RuleName -DisplayName 'Hop pub (UDP 7777)' -Direction Inbound -Protocol UDP -LocalPort 7777 `
    -Program (Join-Path $BinDir 'hop-pub.exe') -Action Allow -Profile Any | Out-Null

  $offset = if (Test-Path $LogFile) { (Get-Item $LogFile).Length } else { 0 }
  Start-ScheduledTask -TaskName $TaskName -TaskPath $TaskPath

  # --------------------------------------------------------------------- report
  Say 'Starting the pub...'
  $code = $null
  for ($i = 0; $i -lt 45 -and -not $code; $i++) {
    Start-Sleep -Seconds 1
    if (Test-Path $LogFile) {
      try {
        $fs = [IO.File]::Open($LogFile, 'Open', 'Read', 'ReadWrite')
        if ($fs.Length -lt $offset) { $offset = 0 }
        [void]$fs.Seek($offset, 'Begin')
        $text = (New-Object IO.StreamReader($fs)).ReadToEnd()
        $fs.Close()
        $m = [regex]::Matches($text, 'hop1\.[A-Za-z0-9]+')
        if ($m.Count -gt 0) { $code = $m[$m.Count - 1].Value }
      } catch {}
    }
  }

  $state = (Get-ScheduledTask -TaskName $TaskName -TaskPath $TaskPath).State
  $proc = Get-Process -Name 'hop-pub' -ErrorAction SilentlyContinue | Select-Object -First 1
  Say ''
  Say "Hop pub $(if ($RelVersion) { "$RelVersion " })installed for $Platform."
  Say "  name:      $Name$(if ($PubArgs) { "  (flags: $PubArgs)" })"
  Say "  binaries:  $BinDir   (task runs as $RunAs)"
  Say "  data:      $Data"
  if ($Identity) { Say "  identity:  $Data\identity.key (copied from $Identity)" }
  elseif ($fresh) { Say "  identity:  $Data\identity.key (new). Back it up: it IS the pub." }
  else        { Say "  identity:  $Data\identity.key (kept)" }
  Say "  status:    task $state, process $(if ($proc) { "running (pid $($proc.Id))" } else { 'not running' })   (Get-ScheduledTask -TaskPath '\Hop\')"
  Say "  logs:      $LogFile   (Get-Content -Wait -Tail 20 '$LogFile')"
  Say "  firewall:  inbound UDP 7777 allowed for hop-pub.exe (rule $RuleName)"
  Say "  restart:   Stop-ScheduledTask -TaskPath '\Hop\' -TaskName 'Hop pub'; Start-ScheduledTask -TaskPath '\Hop\' -TaskName 'Hop pub'"
  Say "  update:    run the installer again:  $OneLiner"
  Say '  uninstall: & ([scriptblock]::Create((irm https://raw.githubusercontent.com/nareshkarthigeyan/hop/main/scripts/install-pub.ps1))) -Uninstall'
  Say ''
  if ($code) {
    Say 'The pub is running. Its invite code:'
    Say ''
    Say "  $code"
    Say ''
    Say 'Phones with Hop find default pubs on their own; to add this one, open'
    Say 'Hop -> Settings -> Pubs -> Add and paste the code.'
  } else {
    Say "The pub is starting; it writes its invite code (hop1...) to $LogFile within a minute."
  }
} finally {
  Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}
