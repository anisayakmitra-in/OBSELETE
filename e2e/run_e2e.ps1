<#
.SYNOPSIS
    Opaque-box 4-tier E2E test runner for OBSELETE (PowerShell 5.1 compatible).
#>
param(
    [ValidateSet("all", "1", "2", "3", "4")]
    [string]$Tier = "all",

    [string]$Filter = "",

    [ValidateSet("all", "baseline", "M1", "M2", "M3", "M4", "M5", "M6", "final")]
    [string]$Stage = "all",

    [string]$BinDir = "",

    [switch]$Build,
    [switch]$KeepTmp,
    [switch]$VerboseOutput,
    [string]$JsonOut = ""
)

$ErrorActionPreference = "Stop"

$e2eRoot = $PSScriptRoot
$repoRoot = Split-Path -Parent $e2eRoot
. (Join-Path $e2eRoot "helpers\E2E.Common.ps1")

$stageRank = @{
    "baseline" = 0
    "M1"       = 1
    "M2"       = 2
    "M3"       = 3
    "M4"       = 4
    "M5"       = 5
    "M6"       = 6
    "final"    = 99
    "all"      = 99
}

$targetRank = $stageRank[$Stage]

$binInfo = Resolve-ObseleteBinDir -RepoRoot $repoRoot -BinDir $BinDir -Build:$Build
Write-Host ("=== OBSELETE E2E Runner (Tier={0}, Stage={1}, BinDir={2} [{3}]) ===" -f $Tier, $Stage, $binInfo.BinDir, $binInfo.Source) -ForegroundColor Cyan

$tierList = switch ($Tier) {
    "1" { @("tier1") }
    "2" { @("tier2") }
    "3" { @("tier3") }
    "4" { @("tier4") }
    default { @("tier1", "tier2", "tier3", "tier4") }
}

$allCases = New-Object System.Collections.Generic.List[object]
foreach ($tName in $tierList) {
    $mPath = Join-Path $e2eRoot "$tName\manifest.json"
    if (-not (Test-Path $mPath)) {
        throw "Missing manifest: $mPath"
    }
    $parsed = (Get-Content $mPath -Raw -Encoding UTF8) | ConvertFrom-Json
    foreach ($item in $parsed) {
        $allCases.Add($item)
    }
}

$results = New-Object System.Collections.Generic.List[object]
$passedCount = 0
$failedCount = 0
$skippedCount = 0
$totalSw = [System.Diagnostics.Stopwatch]::StartNew()

foreach ($tc in $allCases) {
    $id = [string](Get-ObjectProp $tc "id")
    $feat = [string](Get-ObjectProp $tc "feature")
    $name = [string](Get-ObjectProp $tc "name")
    $minStage = [string](Get-ObjectProp $tc "min_stage")
    if (-not $minStage) { $minStage = "M6" }

    if ($Filter) {
        $tagsVal = ""
        $tagsProp = Get-ObjectProp $tc "tags"
        if ($tagsProp) { $tagsVal = ($tagsProp -join " ") }
        $haystack = "$id $feat $name $tagsVal"
        if ($haystack -notmatch $Filter) {
            continue
        }
    }

    $tcRank = $stageRank[$minStage]
    if ($null -eq $tcRank) { $tcRank = 6 }

    if ($tcRank -gt $targetRank) {
        $skippedCount++
        if ($VerboseOutput) {
            Write-Host ("  [SKIP (requires {0})] {1} - {2}" -f $minStage, $id, $name) -ForegroundColor DarkYellow
        }
        $results.Add([PSCustomObject]@{
            id          = $id
            tier        = [int](Get-ObjectProp $tc "tier")
            feature     = $feat
            min_stage   = $minStage
            name        = $name
            status      = "SKIP"
            duration_ms = 0
            error       = ""
        })
        continue
    }

    $res = Invoke-E2ETestCase -TestCase $tc -RepoRoot $repoRoot -BinDir $binInfo.BinDir -KeepTmp:$KeepTmp
    $results.Add($res)

    if ($res.status -eq "PASS") {
        $passedCount++
        if ($VerboseOutput) {
            Write-Host ("  [PASS] {0} ({1}ms) - {2}" -f $res.id, $res.duration_ms, $res.name) -ForegroundColor Green
        }
    } else {
        $failedCount++
        Write-Host ("  [FAIL] {0} ({1}ms) - {2}" -f $res.id, $res.duration_ms, $res.name) -ForegroundColor Red
        Write-Host ("         {0}" -f $res.error) -ForegroundColor DarkRed
    }
}

$totalSw.Stop()
$executedCount = $passedCount + $failedCount

if (-not $KeepTmp) {
    $tmpRoot = Join-Path $e2eRoot ".tmp"
    if (Test-Path $tmpRoot) {
        $remaining = @(Get-ChildItem -Path $tmpRoot -Force)
        if ($remaining.Count -eq 0) {
            Remove-Item -Path $tmpRoot -Force
        }
    }
}

Write-Host ""
Write-Host "=== Summary ===" -ForegroundColor Cyan
Write-Host ("  Executed: {0} | Passed: {1} | Failed: {2} | Skipped: {3} | Duration: {4}ms" -f $executedCount, $passedCount, $failedCount, $skippedCount, $totalSw.ElapsedMilliseconds)

if ($JsonOut) {
    $jsonOutAbs = $JsonOut
    if (-not [System.IO.Path]::IsPathRooted($jsonOutAbs)) {
        $jsonOutAbs = Join-Path $repoRoot $JsonOut
    }
    $outParent = Split-Path -Parent $jsonOutAbs
    if ($outParent -and -not (Test-Path $outParent)) {
        [void](New-Item -ItemType Directory -Path $outParent -Force)
    }
    $report = [PSCustomObject]@{
        tier        = $Tier
        stage       = $Stage
        filter      = $Filter
        total       = $results.Count
        executed    = $executedCount
        passed      = $passedCount
        failed      = $failedCount
        skipped     = $skippedCount
        duration_ms = [int]$totalSw.ElapsedMilliseconds
        cases       = $results
    }
    $reportJson = $report | ConvertTo-Json -Depth 6
    [System.IO.File]::WriteAllText($jsonOutAbs, $reportJson, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host ("  JSON report written to: {0}" -f $jsonOutAbs)
}

if (($Stage -eq "all" -or $Stage -eq "final") -and $skippedCount -gt 0) {
    Write-Error "Stage '$Stage' requires 0 skipped tests, but $skippedCount were skipped."
    exit 1
}

if ($failedCount -gt 0) {
    exit 1
}
exit 0
