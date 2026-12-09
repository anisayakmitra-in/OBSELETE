# E2E.Common.ps1 - PowerShell 5.1 compatible opaque-box E2E helpers for OBSELETE
# Zero internal Rust dependencies. Never modifies stage0/, vault/, examples/, docs/.

Set-StrictMode -Version Latest

function Get-RepoRoot {
    param([string]$StartDir)
    if (-not $StartDir) {
        $StartDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
    }
    return (Resolve-Path $StartDir).Path
}

function Resolve-ObseleteBinDir {
    param(
        [string]$RepoRoot,
        [string]$BinDir,
        [switch]$Build
    )

    if ($BinDir) {
        $resolved = $BinDir
        if (-not [System.IO.Path]::IsPathRooted($resolved)) {
            $resolved = Join-Path $RepoRoot $BinDir
        }
        if (-not (Test-Path (Join-Path $resolved "cork.exe")) -or -not (Test-Path (Join-Path $resolved "obs.exe"))) {
            throw "Specified -BinDir '$resolved' does not contain both cork.exe and obs.exe"
        }
        return [PSCustomObject]@{
            BinDir = (Resolve-Path $resolved).Path
            Source = "explicit"
        }
    }

    if ($Build) {
        Write-Host "[BUILD] Running cargo build --release --manifest-path stage0/Cargo.toml ..." -ForegroundColor Cyan
        $cargoRes = Invoke-ProcessExact -FilePath "cargo" -Arguments @("build", "--release", "--manifest-path", (Join-Path $RepoRoot "stage0\Cargo.toml")) -WorkingDirectory $RepoRoot -TimeoutMs 180000
        if ($cargoRes.ExitCode -ne 0) {
            throw ("cargo build --release failed (exit {0}):`n{1}" -f $cargoRes.ExitCode, $cargoRes.Stderr)
        }
        $relDir = Join-Path $RepoRoot "stage0\target\release"
        return [PSCustomObject]@{
            BinDir = $relDir
            Source = "built-release"
        }
    }

    $releaseDir = Join-Path $RepoRoot "stage0\target\release"
    if ((Test-Path (Join-Path $releaseDir "cork.exe")) -and (Test-Path (Join-Path $releaseDir "obs.exe"))) {
        return [PSCustomObject]@{
            BinDir = $releaseDir
            Source = "stage0-release"
        }
    }

    $debugDir = Join-Path $RepoRoot "stage0\target\debug"
    if ((Test-Path (Join-Path $debugDir "cork.exe")) -and (Test-Path (Join-Path $debugDir "obs.exe"))) {
        return [PSCustomObject]@{
            BinDir = $debugDir
            Source = "stage0-debug"
        }
    }

    $legacyBinDir = Join-Path $RepoRoot "bin"
    if ((Test-Path (Join-Path $legacyBinDir "cork.exe")) -and (Test-Path (Join-Path $legacyBinDir "obs.exe"))) {
        Write-Warning "Using fallback binaries in '$legacyBinDir' (may be stale; pass -Build or build stage0/)."
        return [PSCustomObject]@{
            BinDir = $legacyBinDir
            Source = "fallback-bin"
        }
    }

    Write-Host "[BUILD] No prebuilt cork.exe/obs.exe found; running cargo build --release ..." -ForegroundColor Cyan
    $cargoAuto = Invoke-ProcessExact -FilePath "cargo" -Arguments @("build", "--release", "--manifest-path", (Join-Path $RepoRoot "stage0\Cargo.toml")) -WorkingDirectory $RepoRoot -TimeoutMs 180000
    if ($cargoAuto.ExitCode -ne 0) {
        throw ("cargo build --release failed (exit {0}):`n{1}" -f $cargoAuto.ExitCode, $cargoAuto.Stderr)
    }
    return [PSCustomObject]@{
        BinDir = $releaseDir
        Source = "auto-built-release"
    }
}

function Join-ProcessArguments {
    param([string[]]$Arguments)
    if (-not $Arguments -or $Arguments.Count -eq 0) {
        return ""
    }
    $escaped = New-Object System.Collections.Generic.List[string]
    foreach ($arg in $Arguments) {
        if ($null -eq $arg) {
            $escaped.Add('""')
            continue
        }
        $s = [string]$arg
        if ($s.Length -eq 0) {
            $escaped.Add('""')
            continue
        }
        if ($s -match '[\s"]') {
            # Standard Windows CreateProcess quoting
            $sb = New-Object System.Text.StringBuilder
            [void]$sb.Append('"')
            $backslashes = 0
            for ($i = 0; $i -lt $s.Length; $i++) {
                $ch = $s[$i]
                if ($ch -eq '\') {
                    $backslashes++
                } elseif ($ch -eq '"') {
                    if ($backslashes -gt 0) {
                        [void]$sb.Append(('\' * ($backslashes * 2)))
                        $backslashes = 0
                    }
                    [void]$sb.Append('\"')
                } else {
                    if ($backslashes -gt 0) {
                        [void]$sb.Append(('\' * $backslashes))
                        $backslashes = 0
                    }
                    [void]$sb.Append($ch)
                }
            }
            if ($backslashes -gt 0) {
                [void]$sb.Append(('\' * ($backslashes * 2)))
            }
            [void]$sb.Append('"')
            $escaped.Add($sb.ToString())
        } else {
            $escaped.Add($s)
        }
    }
    return ($escaped -join ' ')
}

function Invoke-ProcessExact {
    param(
        [string]$FilePath,
        [string[]]$Arguments = @(),
        [string]$WorkingDirectory = "",
        $StdinText = $null,
        [hashtable]$EnvVars = @{},
        [int]$TimeoutMs = 15000
    )

    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $sw = [System.Diagnostics.Stopwatch]::StartNew()

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $psi.Arguments = Join-ProcessArguments -Arguments $Arguments
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardInput = $true
    $psi.CreateNoWindow = $true
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $psi.StandardOutputEncoding = $utf8NoBom
    $psi.StandardErrorEncoding = $utf8NoBom

    if ($WorkingDirectory) {
        $psi.WorkingDirectory = $WorkingDirectory
    }

    if ($EnvVars) {
        foreach ($key in $EnvVars.Keys) {
            $psi.EnvironmentVariables[$key] = [string]$EnvVars[$key]
        }
    }

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi

    try {
        [void]$proc.Start()

        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()

        if ($null -ne $StdinText) {
            $bytes = $utf8NoBom.GetBytes([string]$StdinText)
            $proc.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
            $proc.StandardInput.BaseStream.Flush()
        }
        $proc.StandardInput.Close()

        $exited = $proc.WaitForExit($TimeoutMs)
        $timedOut = $false
        if (-not $exited) {
            $timedOut = $true
            try { $proc.Kill() } catch {}
            $proc.WaitForExit()
        }

        [void][System.Threading.Tasks.Task]::WaitAll(@($outTask, $errTask), 3000)
        $sw.Stop()

        $exitCode = if ($timedOut) { -999 } else { $proc.ExitCode }
        $stdoutText = if ($outTask.IsCompleted) { $outTask.Result } else { "" }
        $stderrText = if ($errTask.IsCompleted) { $errTask.Result } else { "" }

        return [PSCustomObject]@{
            ExitCode   = $exitCode
            Stdout     = $stdoutText
            Stderr     = $stderrText
            TimedOut   = $timedOut
            DurationMs = [int]$sw.ElapsedMilliseconds
        }
    } finally {
        $proc.Dispose()
        $ErrorActionPreference = $prevPref
    }
}

function Strip-AnsiCodes {
    param([string]$Text)
    if ($null -eq $Text) { return "" }
    return [System.Text.RegularExpressions.Regex]::Replace($Text, "\x1b\[[0-9;]*[A-Za-z]", "")
}

function New-E2EScratchDir {
    param(
        [string]$RepoRoot,
        [string]$TestId
    )
    $tmpRoot = Join-Path $RepoRoot "e2e\.tmp"
    if (-not (Test-Path $tmpRoot)) {
        [void](New-Item -ItemType Directory -Path $tmpRoot -Force)
    }
    $safeName = $TestId -replace '[^A-Za-z0-9_\-]', '_'
    $dir = Join-Path $tmpRoot $safeName
    if (Test-Path $dir) {
        Remove-Item -Path $dir -Recurse -Force
    }
    [void](New-Item -ItemType Directory -Path $dir -Force)
    return $dir
}

function Remove-E2EScratchDir {
    param([string]$Dir)
    if ($Dir -and (Test-Path $Dir)) {
        try {
            Remove-Item -Path $Dir -Recurse -Force
        } catch {}
    }
}

function Test-WasmMagic {
    param([string]$FilePath)
    if (-not (Test-Path $FilePath)) {
        return [PSCustomObject]@{ Ok = $false; Reason = "Wasm file not found: $FilePath" }
    }
    $bytes = [System.IO.File]::ReadAllBytes($FilePath)
    if ($bytes.Length -lt 8) {
        return [PSCustomObject]@{ Ok = $false; Reason = "Wasm file too small ($($bytes.Length) bytes)" }
    }
    if ($bytes[0] -ne 0x00 -or $bytes[1] -ne 0x61 -or $bytes[2] -ne 0x73 -or $bytes[3] -ne 0x6D) {
        return [PSCustomObject]@{ Ok = $false; Reason = "Invalid Wasm magic bytes (expected 00 61 73 6D)" }
    }
    return [PSCustomObject]@{ Ok = $true; Reason = "" }
}

function Test-PE32PlusHeader {
    param([string]$FilePath)
    if (-not (Test-Path $FilePath)) {
        return [PSCustomObject]@{ Ok = $false; Reason = "PE file not found: $FilePath" }
    }
    $bytes = [System.IO.File]::ReadAllBytes($FilePath)
    if ($bytes.Length -lt 128) {
        return [PSCustomObject]@{ Ok = $false; Reason = "PE file too small ($($bytes.Length) bytes)" }
    }
    if ($bytes[0] -ne 0x4D -or $bytes[1] -ne 0x5A) {
        return [PSCustomObject]@{ Ok = $false; Reason = "Missing MZ DOS header" }
    }
    $eLfanew = [System.BitConverter]::ToInt32($bytes, 0x3C)
    if ($eLfanew -lt 64 -or ($eLfanew + 26) -gt $bytes.Length) {
        return [PSCustomObject]@{ Ok = $false; Reason = "Invalid e_lfanew offset: $eLfanew" }
    }
    if ($bytes[$eLfanew] -ne 0x50 -or $bytes[$eLfanew + 1] -ne 0x45 -or $bytes[$eLfanew + 2] -ne 0x00 -or $bytes[$eLfanew + 3] -ne 0x00) {
        return [PSCustomObject]@{ Ok = $false; Reason = "Missing PE\\0\\0 signature" }
    }
    $machine = [System.BitConverter]::ToUInt16($bytes, $eLfanew + 4)
    if ($machine -ne 0x8664) {
        return [PSCustomObject]@{ Ok = $false; Reason = ("Unexpected PE Machine 0x{0:X4} (expected 0x8664 AMD64)" -f $machine) }
    }
    $optMagic = [System.BitConverter]::ToUInt16($bytes, $eLfanew + 24)
    if ($optMagic -ne 0x020B) {
        return [PSCustomObject]@{ Ok = $false; Reason = ("Unexpected OptionalHeader Magic 0x{0:X4} (expected 0x020B PE32+)" -f $optMagic) }
    }
    return [PSCustomObject]@{ Ok = $true; Reason = "" }
}

function Get-ObjectProp {
    param(
        $Obj,
        [string]$PropName
    )
    if ($null -eq $Obj) { return $null }
    $prop = $Obj.PSObject.Properties[$PropName]
    if ($null -eq $prop) { return $null }
    return $prop.Value
}

function Assert-TextConditions {
    param(
        [string]$Text,
        [string]$StreamLabel,
        $ContainsList,
        $NotContainsList,
        $RegexList,
        $OrderList,
        $ExactText = $null
    )

    if ($null -ne $ExactText) {
        $normActual = ($Text -replace "`r`n", "`n").TrimEnd("`n")
        $normExpected = (([string]$ExactText) -replace "`r`n", "`n").TrimEnd("`n")
        if ($normActual -ne $normExpected) {
            throw "${StreamLabel} exact mismatch. Expected:`n$normExpected`nActual:`n$normActual"
        }
    }

    if ($ContainsList) {
        foreach ($needle in $ContainsList) {
            if ($Text.IndexOf([string]$needle, [System.StringComparison]::Ordinal) -lt 0) {
                throw "${StreamLabel} missing substring '$needle'. Actual ${StreamLabel}:`n$Text"
            }
        }
    }

    if ($NotContainsList) {
        foreach ($forbidden in $NotContainsList) {
            if ($Text.IndexOf([string]$forbidden, [System.StringComparison]::Ordinal) -ge 0) {
                throw "${StreamLabel} unexpectedly contained '$forbidden'. Actual ${StreamLabel}:`n$Text"
            }
        }
    }

    if ($RegexList) {
        foreach ($pat in $RegexList) {
            if (-not ([System.Text.RegularExpressions.Regex]::IsMatch($Text, [string]$pat))) {
                throw "${StreamLabel} did not match regex '$pat'. Actual ${StreamLabel}:`n$Text"
            }
        }
    }

    if ($OrderList) {
        $cursor = 0
        foreach ($item in $OrderList) {
            $idx = $Text.IndexOf([string]$item, $cursor, [System.StringComparison]::Ordinal)
            if ($idx -lt 0) {
                throw "${StreamLabel} missing ordered fragment '$item' after offset $cursor. Actual ${StreamLabel}:`n$Text"
            }
            $cursor = $idx + ([string]$item).Length
        }
    }
}

function Assert-JsonEnvelope {
    param(
        [string]$RawStdout,
        $JsonAssert
    )
    if (-not $JsonAssert) { return }

    $parsed = $null
    try {
        $parsed = $RawStdout | ConvertFrom-Json
    } catch {
        throw "Failed to parse stdout as JSON: $($_.Exception.Message)`nRaw stdout:`n$RawStdout"
    }

    $expVersion = Get-ObjectProp $JsonAssert "version"
    if ($null -ne $expVersion) {
        if ([string](Get-ObjectProp $parsed "version") -ne [string]$expVersion) {
            throw "JSON envelope 'version' expected '$expVersion', got '$(Get-ObjectProp $parsed 'version')'"
        }
    }

    $expCmd = Get-ObjectProp $JsonAssert "command"
    if ($null -ne $expCmd) {
        if ([string](Get-ObjectProp $parsed "command") -ne [string]$expCmd) {
            throw "JSON envelope 'command' expected '$expCmd', got '$(Get-ObjectProp $parsed 'command')'"
        }
    }

    $expOk = Get-ObjectProp $JsonAssert "ok"
    if ($null -ne $expOk) {
        $actualOk = [bool](Get-ObjectProp $parsed "ok")
        if ($actualOk -ne [bool]$expOk) {
            throw "JSON envelope 'ok' expected '$expOk', got '$actualOk'. Raw:`n$RawStdout"
        }
    }

    $diags = @(Get-ObjectProp $parsed "diagnostics")
    if ($diags.Count -eq 1 -and $null -eq $diags[0]) {
        $diags = @()
    }

    $minDiags = Get-ObjectProp $JsonAssert "min_diagnostics"
    if ($null -ne $minDiags -and $diags.Count -lt [int]$minDiags) {
        throw "Expected at least $minDiags diagnostics, got $($diags.Count). Raw:`n$RawStdout"
    }

    $maxDiags = Get-ObjectProp $JsonAssert "max_diagnostics"
    if ($null -ne $maxDiags -and $diags.Count -gt [int]$maxDiags) {
        throw "Expected at most $maxDiags diagnostics, got $($diags.Count). Raw:`n$RawStdout"
    }

    $codeRegex = Get-ObjectProp $JsonAssert "diagnostic_code_regex"
    if ($null -ne $codeRegex -and $diags.Count -gt 0) {
        $matchedAny = $false
        foreach ($d in $diags) {
            $c = [string](Get-ObjectProp $d "code")
            if ([System.Text.RegularExpressions.Regex]::IsMatch($c, [string]$codeRegex)) {
                $matchedAny = $true
            }
        }
        if (-not $matchedAny) {
            throw "No diagnostic code matched regex '$codeRegex'. Raw:`n$RawStdout"
        }
    }

    $hasLineCol = Get-ObjectProp $JsonAssert "diagnostic_has_line_col"
    if ($hasLineCol -eq $true -and $diags.Count -gt 0) {
        foreach ($d in $diags) {
            $ln = [int](Get-ObjectProp $d "line")
            $cl = [int](Get-ObjectProp $d "col")
            if ($ln -lt 1 -or $cl -lt 1) {
                throw "Diagnostic missing 1-based line/col: $($d | ConvertTo-Json -Compress)"
            }
        }
    }

    $expectedLines = Get-ObjectProp $JsonAssert "diagnostic_lines"
    if ($expectedLines) {
        $actualLines = @()
        foreach ($d in $diags) {
            $actualLines += [int](Get-ObjectProp $d "line")
        }
        foreach ($reqLine in $expectedLines) {
            if ($actualLines -notcontains [int]$reqLine) {
                throw "Expected diagnostic on line $reqLine, actual lines: $($actualLines -join ', ')"
            }
        }
    }

    $msgContains = Get-ObjectProp $JsonAssert "diagnostic_message_contains"
    if ($msgContains) {
        $foundMsg = $false
        foreach ($d in $diags) {
            $m = [string](Get-ObjectProp $d "message")
            if ($m.IndexOf([string]$msgContains, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
                $foundMsg = $true
            }
        }
        if (-not $foundMsg) {
            throw "No diagnostic message contained '$msgContains'. Raw:`n$RawStdout"
        }
    }

    $sevCheck = Get-ObjectProp $JsonAssert "diagnostic_severity"
    if ($sevCheck) {
        $foundSev = $false
        foreach ($d in $diags) {
            if ([string](Get-ObjectProp $d "severity") -eq [string]$sevCheck) {
                $foundSev = $true
            }
        }
        if (-not $foundSev) {
            throw "No diagnostic had severity '$sevCheck'. Raw:`n$RawStdout"
        }
    }

    $resNotNull = Get-ObjectProp $JsonAssert "result_not_null"
    if ($resNotNull -eq $true) {
        $resVal = Get-ObjectProp $parsed "result"
        if ($null -eq $resVal) {
            throw "Expected JSON 'result' to be non-null. Raw:`n$RawStdout"
        }
    }

    $resContains = Get-ObjectProp $JsonAssert "result_contains"
    if ($resContains) {
        $resJson = (Get-ObjectProp $parsed "result") | ConvertTo-Json -Depth 10 -Compress
        foreach ($needle in $resContains) {
            if ($resJson.IndexOf([string]$needle, [System.StringComparison]::Ordinal) -lt 0) {
                throw "JSON 'result' missing '$needle'. Result JSON: $resJson"
            }
        }
    }
}

function Resolve-ToolPath {
    param(
        [string]$ToolName,
        [string]$BinDir
    )
    switch ($ToolName) {
        "cork"  { return (Join-Path $BinDir "cork.exe") }
        "obs"   { return (Join-Path $BinDir "obs.exe") }
        "node"  { return "node" }
        "cargo" { return "cargo" }
        "git"   { return "git" }
        default { return $ToolName }
    }
}

function Expand-ArgTokens {
    param(
        $ArgsList,
        [string]$RepoRoot,
        [string]$TmpDir,
        [string]$FixturePath,
        [string]$BinDir,
        [int]$Port = 0
    )
    $out = New-Object System.Collections.Generic.List[string]
    if (-not $ArgsList) { return @() }
    foreach ($raw in $ArgsList) {
        $s = [string]$raw
        $s = $s.Replace("{REPO}", $RepoRoot)
        $s = $s.Replace("{TMP}", $TmpDir)
        $s = $s.Replace("{FIXTURE}", $FixturePath)
        $s = $s.Replace("{BINDIR}", $BinDir)
        $s = $s.Replace("{CORK}", (Join-Path $BinDir "cork.exe"))
        $s = $s.Replace("{OBS}", (Join-Path $BinDir "obs.exe"))
        if ($Port -gt 0) {
            $s = $s.Replace("{PORT}", [string]$Port)
        }
        $out.Add($s)
    }
    return $out.ToArray()
}

function Invoke-SingleCliStep {
    param(
        $Step,
        [string]$RepoRoot,
        [string]$BinDir,
        [string]$TmpDir,
        [int]$Port = 0
    )

    $tool = [string](Get-ObjectProp $Step "tool")
    if (-not $tool) { $tool = "cork" }
    $exePath = Resolve-ToolPath -ToolName $tool -BinDir $BinDir

    $fixtureRel = Get-ObjectProp $Step "fixture"
    $fixtureAbs = ""
    if ($fixtureRel) {
        $fixtureAbs = Join-Path $RepoRoot ($fixtureRel -replace '/', '\')
    }

    $workInTmp = [bool](Get-ObjectProp $Step "work_in_tmp")
    $copyDirRel = Get-ObjectProp $Step "copy_dir"
    if ($copyDirRel) {
        $srcDir = Join-Path $RepoRoot ($copyDirRel -replace '/', '\')
        if (-not (Test-Path $srcDir)) {
            throw "copy_dir not found: $srcDir"
        }
        Copy-Item -Path (Join-Path $srcDir "*") -Destination $TmpDir -Recurse -Force
        if ($fixtureRel) {
            $leaf = Split-Path -Leaf $fixtureAbs
            $candidate = Join-Path $TmpDir $leaf
            if (Test-Path $candidate) {
                $fixtureAbs = $candidate
            } else {
                # Try relative subpath under copy_dir
                $normCopy = ($copyDirRel -replace '\\', '/').TrimEnd('/') + "/"
                $normFix = ($fixtureRel -replace '\\', '/')
                if ($normFix.StartsWith($normCopy)) {
                    $subRel = $normFix.Substring($normCopy.Length) -replace '/', '\'
                    $fixtureAbs = Join-Path $TmpDir $subRel
                }
            }
        }
    } elseif ($workInTmp -and $fixtureAbs -and (Test-Path $fixtureAbs)) {
        $destFile = Join-Path $TmpDir (Split-Path -Leaf $fixtureAbs)
        Copy-Item -Path $fixtureAbs -Destination $destFile -Force
        $fixtureAbs = $destFile
    }

    $cwd = $RepoRoot
    $explicitCwd = Get-ObjectProp $Step "cwd"
    if ($explicitCwd) {
        $cwd = ([string]$explicitCwd).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
    } elseif ($workInTmp -or $copyDirRel) {
        $cwd = $TmpDir
    }

    $args = Expand-ArgTokens -ArgsList (Get-ObjectProp $Step "args") -RepoRoot $RepoRoot -TmpDir $TmpDir -FixturePath $fixtureAbs -BinDir $BinDir -Port $Port

    $envMap = @{}
    $envObj = Get-ObjectProp $Step "env"
    if ($envObj) {
        foreach ($p in $envObj.PSObject.Properties) {
            $val = ([string]$p.Value).Replace("{REPO}", $RepoRoot).Replace("{TMP}", $TmpDir).Replace("{BINDIR}", $BinDir)
            if ($Port -gt 0) { $val = $val.Replace("{PORT}", [string]$Port) }
            $envMap[$p.Name] = $val
        }
    }
    # Ensure BinDir is prepended to PATH so .flow action: "cork ..." / "obs ..." always find test binaries
    $origPath = $env:PATH
    $envMap["PATH"] = "$BinDir;$origPath"

    $stdinText = Get-ObjectProp $Step "stdin"
    $timeoutMs = Get-ObjectProp $Step "timeout_ms"
    if (-not $timeoutMs) { $timeoutMs = 15000 }

    $res = Invoke-ProcessExact -FilePath $exePath -Arguments $args -WorkingDirectory $cwd -StdinText $stdinText -EnvVars $envMap -TimeoutMs ([int]$timeoutMs)
    if ($res.TimedOut) {
        throw "Process timed out after ${timeoutMs}ms: $exePath $($args -join ' ')"
    }

    $expectNonZero = [bool](Get-ObjectProp $Step "expect_exit_nonzero")
    $expectExit = Get-ObjectProp $Step "expect_exit"
    if ($expectNonZero) {
        if ($res.ExitCode -eq 0) {
            throw "Expected non-zero exit code, got 0. Stdout:`n$($res.Stdout)`nStderr:`n$($res.Stderr)"
        }
    } elseif ($null -ne $expectExit) {
        if ($res.ExitCode -ne [int]$expectExit) {
            throw "Expected exit code $expectExit, got $($res.ExitCode). Cmd: $exePath $($args -join ' ')`nStdout:`n$($res.Stdout)`nStderr:`n$($res.Stderr)"
        }
    }

    Assert-TextConditions -Text $res.Stdout -StreamLabel "stdout" `
        -ContainsList (Get-ObjectProp $Step "stdout_contains") `
        -NotContainsList (Get-ObjectProp $Step "stdout_not_contains") `
        -RegexList (Get-ObjectProp $Step "stdout_regex") `
        -OrderList (Get-ObjectProp $Step "stdout_order") `
        -ExactText (Get-ObjectProp $Step "stdout_exact")

    Assert-TextConditions -Text $res.Stderr -StreamLabel "stderr" `
        -ContainsList (Get-ObjectProp $Step "stderr_contains") `
        -NotContainsList (Get-ObjectProp $Step "stderr_not_contains") `
        -RegexList (Get-ObjectProp $Step "stderr_regex") `
        -OrderList (Get-ObjectProp $Step "stderr_order")

    $combined = $res.Stdout + "`n" + $res.Stderr
    Assert-TextConditions -Text $combined -StreamLabel "output(stdout+stderr)" `
        -ContainsList (Get-ObjectProp $Step "output_contains") `
        -NotContainsList (Get-ObjectProp $Step "output_not_contains") `
        -RegexList (Get-ObjectProp $Step "output_regex") `
        -OrderList $null

    $jsonAssert = Get-ObjectProp $Step "json_assert"
    if ($jsonAssert) {
        Assert-JsonEnvelope -RawStdout $res.Stdout -JsonAssert $jsonAssert
    }

    $filesExist = Get-ObjectProp $Step "file_exists"
    if ($filesExist) {
        foreach ($f in $filesExist) {
            $fp = ([string]$f).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
            if (-not (Test-Path $fp)) {
                throw "Expected file to exist: $fp"
            }
        }
    }

    $filesNotExist = Get-ObjectProp $Step "file_not_exists"
    if ($filesNotExist) {
        foreach ($f in $filesNotExist) {
            $fp = ([string]$f).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
            if (Test-Path $fp) {
                throw "Expected file NOT to exist: $fp"
            }
        }
    }

    $fileContains = Get-ObjectProp $Step "file_contains"
    if ($fileContains) {
        foreach ($fc in $fileContains) {
            $fp = ([string](Get-ObjectProp $fc "path")).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
            if (-not (Test-Path $fp)) {
                throw "file_contains target missing: $fp"
            }
            $content = [System.IO.File]::ReadAllText($fp, [System.Text.Encoding]::UTF8)
            $needle = [string](Get-ObjectProp $fc "contains")
            if ($content.IndexOf($needle, [System.StringComparison]::Ordinal) -lt 0) {
                throw "File '$fp' missing expected text '$needle'"
            }
        }
    }

    $fileMagicWasm = Get-ObjectProp $Step "file_is_wasm"
    if ($fileMagicWasm) {
        foreach ($wf in $fileMagicWasm) {
            $fp = ([string]$wf).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
            $chk = Test-WasmMagic -FilePath $fp
            if (-not $chk.Ok) { throw $chk.Reason }
        }
    }

    $fileMagicPe = Get-ObjectProp $Step "file_is_pe"
    if ($fileMagicPe) {
        foreach ($pf in $fileMagicPe) {
            $fp = ([string]$pf).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
            $chk = Test-PE32PlusHeader -FilePath $fp
            if (-not $chk.Ok) { throw $chk.Reason }
        }
    }

    $filesIdentical = Get-ObjectProp $Step "files_identical"
    if ($filesIdentical -and $filesIdentical.Count -eq 2) {
        $p1 = ([string]$filesIdentical[0]).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
        $p2 = ([string]$filesIdentical[1]).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
        $b1 = [System.IO.File]::ReadAllBytes($p1)
        $b2 = [System.IO.File]::ReadAllBytes($p2)
        if ($b1.Length -ne $b2.Length) {
            throw "Files '$p1' and '$p2' differ in byte length ($($b1.Length) vs $($b2.Length))"
        }
        for ($idx = 0; $idx -lt $b1.Length; $idx++) {
            if ($b1[$idx] -ne $b2[$idx]) {
                throw "Files '$p1' and '$p2' differ at byte offset $idx"
            }
        }
    }
}

function Invoke-PsCheck {
    param(
        $TestCase,
        [string]$RepoRoot,
        [string]$BinDir,
        [string]$TmpDir
    )

    $checkType = [string](Get-ObjectProp $TestCase "check_type")
    $corkExe = Join-Path $BinDir "cork.exe"
    $obsExe = Join-Path $BinDir "obs.exe"

    switch ($checkType) {
        "version_parity_cargo" {
            $cargoToml = Get-Content (Join-Path $RepoRoot "stage0\Cargo.toml") -Raw
            if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
                throw "Could not parse version from stage0/Cargo.toml"
            }
            $cargoVer = $Matches[1]
            $rCork = Invoke-ProcessExact -FilePath $corkExe -Arguments @("--version") -WorkingDirectory $RepoRoot
            $rObs = Invoke-ProcessExact -FilePath $obsExe -Arguments @("--version") -WorkingDirectory $RepoRoot
            if ($rCork.ExitCode -ne 0 -or $rObs.ExitCode -ne 0) {
                throw "cork/obs --version failed"
            }
            if ($rCork.Stdout -notmatch [regex]::Escape($cargoVer)) {
                throw "cork --version ($($rCork.Stdout.Trim())) does not match Cargo.toml version '$cargoVer'"
            }
            if ($rObs.Stdout -notmatch [regex]::Escape($cargoVer)) {
                throw "obs --version ($($rObs.Stdout.Trim())) does not match Cargo.toml version '$cargoVer'"
            }
            if ($rCork.Stdout -match "v0\.0\.1" -or $rObs.Stdout -match "v0\.0\.1") {
                throw "Stale v0.0.1 version string found in --version output"
            }
        }
        "cargo_zero_warnings" {
            $res = Invoke-ProcessExact -FilePath "cargo" -Arguments @("build", "--manifest-path", (Join-Path $RepoRoot "stage0\Cargo.toml")) -WorkingDirectory $RepoRoot -TimeoutMs 180000
            if ($res.ExitCode -ne 0) {
                throw "cargo build failed with exit $($res.ExitCode):`n$($res.Stderr)"
            }
            if ($res.Stderr -match "(?m)^warning:") {
                throw "cargo build emitted compiler warnings:`n$($res.Stderr)"
            }
            $binCork = Join-Path $RepoRoot "stage0\src\bin\cork.rs"
            $binObs = Join-Path $RepoRoot "stage0\src\bin\obs.rs"
            if (-not (Test-Path $binCork) -or -not (Test-Path $binObs)) {
                throw "Expected separate bin/cork.rs and bin/obs.rs under stage0/src/bin/"
            }
        }
        "cargo_zero_deps" {
            $lines = Get-Content (Join-Path $RepoRoot "stage0\Cargo.toml")
            $inDeps = $false
            foreach ($line in $lines) {
                $trim = $line.Trim()
                if ($trim -match '^\[(.+)\]$') {
                    $inDeps = ($Matches[1] -eq "dependencies")
                    continue
                }
                if ($inDeps -and $trim -ne "" -and -not $trim.StartsWith("#")) {
                    throw "stage0/Cargo.toml [dependencies] must be empty! Found: $trim"
                }
            }
        }
        "gitignore_check" {
            $giPath = Join-Path $RepoRoot ".gitignore"
            $gi = Get-Content $giPath -Raw
            if ($gi -notmatch '\.agents/?') {
                throw ".gitignore does not list .agents/"
            }
            $gRes = Invoke-ProcessExact -FilePath "git" -Arguments @("check-ignore", "-q", ".agents/test_probe") -WorkingDirectory $RepoRoot
            if ($gRes.ExitCode -ne 0) {
                throw "git check-ignore -q .agents/test_probe exited $($gRes.ExitCode)"
            }
        }
        "vscode_json_check" {
            $vsDir = Join-Path $RepoRoot "editors\vscode"
            $pkgPath = Join-Path $vsDir "package.json"
            $lcPath = Join-Path $vsDir "language-configuration.json"
            $obsTmPath = Join-Path $vsDir "syntaxes\obselete.tmLanguage.json"
            $flowTmPath = Join-Path $vsDir "syntaxes\flow.tmLanguage.json"
            foreach ($p in @($pkgPath, $lcPath, $obsTmPath, $flowTmPath)) {
                if (-not (Test-Path $p)) { throw "Missing VS Code extension file: $p" }
                $null = (Get-Content $p -Raw) | ConvertFrom-Json
            }
            $tmRaw = Get-Content $obsTmPath -Raw
            foreach ($kw in @("use", "canon", "axiom", "spin", "scan", "over", "impl", "test", "break", "continue")) {
                if ($tmRaw -notmatch "\b$kw\b") {
                    throw "obselete.tmLanguage.json missing keyword '$kw'"
                }
            }
            $pkgRaw = Get-Content $pkgPath -Raw
            if ($pkgRaw -notmatch "lsp|languageServer|obselete\.lsp") {
                throw "editors/vscode/package.json missing LSP configuration/command metadata"
            }
        }
        "vault_all_run" {
            $vaultDir = Join-Path $RepoRoot "vault"
            $expected15 = @(
                "actor.obs","buffer.obs","crypto.obs","elf.obs","io.obs",
                "live.obs","lsp.obs","math.obs","os.obs","quantum.obs",
                "result.obs","strand.obs","time.obs","vector.obs","verify.obs"
            )
            $mode = [string](Get-ObjectProp $TestCase "vault_mode")
            if ($mode -eq "original15") {
                $files = $expected15
            } else {
                $files = Get-ChildItem -Path $vaultDir -Filter "*.obs" | ForEach-Object { $_.Name }
            }
            foreach ($fn in $files) {
                $fp = Join-Path $vaultDir $fn
                if (-not (Test-Path $fp)) { throw "Missing vault module: $fp" }
                $r = Invoke-ProcessExact -FilePath $corkExe -Arguments @($fp) -WorkingDirectory $RepoRoot -TimeoutMs 15000
                if ($r.ExitCode -ne 0) {
                    throw "cork $fp exited $($r.ExitCode):`n$($r.Stderr)"
                }
            }
        }
        "vault_all_deny_density" {
            $vaultDir = Join-Path $RepoRoot "vault"
            $files = @(Get-ChildItem -Path $vaultDir -Filter "*.obs")
            if ($files.Count -lt 15) {
                throw "Expected at least 15 vault modules, found $($files.Count)"
            }
            foreach ($f in $files) {
                $r = Invoke-ProcessExact -FilePath $corkExe -Arguments @("--deny-density", $f.FullName) -WorkingDirectory $RepoRoot -TimeoutMs 15000
                if ($r.ExitCode -ne 0) {
                    throw "cork --deny-density $($f.Name) exited $($r.ExitCode):`n$($r.Stderr)"
                }
            }
        }
        "cork_flow_artifacts" {
            $r = Invoke-ProcessExact -FilePath $corkExe -Arguments @("--flow", (Join-Path $RepoRoot "cork.flow")) -WorkingDirectory $RepoRoot -EnvVars @{ PATH = "$BinDir;$env:PATH" } -TimeoutMs 120000
            if ($r.ExitCode -ne 0) {
                throw "cork --flow cork.flow exited $($r.ExitCode):`n$($r.Stdout)`n$($r.Stderr)"
            }
            $nox = Join-Path $RepoRoot "compiler.nox"
            $non = Join-Path $RepoRoot "compiler.non"
            $chkPe = Test-PE32PlusHeader -FilePath $nox
            if (-not $chkPe.Ok) { throw "compiler.nox PE check failed: $($chkPe.Reason)" }
            $chkWasm = Test-WasmMagic -FilePath $non
            if (-not $chkWasm.Ok) { throw "compiler.non Wasm check failed: $($chkWasm.Reason)" }
            if ($r.Stdout -notmatch "\[SUCCESS\]") {
                throw "cork --flow cork.flow missing [SUCCESS] summary"
            }
        }
        "flow_clean_git" {
            $r = Invoke-ProcessExact -FilePath $corkExe -Arguments @("--flow", (Join-Path $RepoRoot "cork.flow")) -WorkingDirectory $RepoRoot -EnvVars @{ PATH = "$BinDir;$env:PATH" } -TimeoutMs 120000
            if ($r.ExitCode -ne 0) {
                throw "cork --flow cork.flow failed: $($r.Stderr)"
            }
            $gs = Invoke-ProcessExact -FilePath "git" -Arguments @("status", "--porcelain", "--", "stage0/", "vault/", "examples/", "docs/", "cork.flow") -WorkingDirectory $RepoRoot
            if ($gs.ExitCode -ne 0) { throw "git status failed" }
            if ($gs.Stdout.Trim() -ne "") {
                throw "cork --flow cork.flow mutated tracked repo files:`n$($gs.Stdout)"
            }
        }
        "docs_spec_sync" {
            $spec = Get-Content (Join-Path $RepoRoot "docs\SPEC.md") -Raw
            foreach ($term in @("use", "spin", "scan", "form", "impl", "prism", "match", "?", "canon", "axiom", "--legacy-syntax")) {
                if ($spec.IndexOf($term, [System.StringComparison]::Ordinal) -lt 0) {
                    throw "docs/SPEC.md missing required language feature documentation for '$term'"
                }
            }
        }
        "docs_version_sync" {
            $files = @("README.md", "ARCHITECTURE.md", "CHANGELOG.md", "docs\index.html")
            foreach ($rel in $files) {
                $p = Join-Path $RepoRoot $rel
                if (-not (Test-Path $p)) { throw "Missing doc file: $p" }
                $txt = Get-Content $p -Raw
                if ($txt -match "v0\.0\.1") {
                    throw "Stale v0.0.1 claim found in $rel"
                }
                if ($rel -ne "docs\index.html" -and ($txt -notmatch "0\.0\.4")) {
                    throw "Missing 0.0.4 version reference in $rel"
                }
            }
            $html = Get-Content (Join-Path $RepoRoot "docs\index.html") -Raw
            if ($html -match "mock|fake|simulated" -and $html -notmatch "WebAssembly|Wasm|\.non") {
                throw "docs/index.html appears unaligned with Wasm playground"
            }
        }
        "docs_no_watermarks" {
            $docFiles = New-Object System.Collections.Generic.List[string]
            foreach ($rel in @("README.md", "ARCHITECTURE.md", "CHANGELOG.md")) {
                $p = Join-Path $RepoRoot $rel
                if (Test-Path $p) { $docFiles.Add($p) }
            }
            $docsDir = Join-Path $RepoRoot "docs"
            if (Test-Path $docsDir) {
                foreach ($f in (Get-ChildItem -Path $docsDir -Filter "*.md")) {
                    $docFiles.Add($f.FullName)
                }
            }
            $badChars = @([char]0x200B, [char]0x200C, [char]0x200D, [char]0x2060, [char]0x00AD)
            foreach ($df in $docFiles) {
                $txt = [System.IO.File]::ReadAllText($df, [System.Text.Encoding]::UTF8)
                foreach ($ch in $badChars) {
                    if ($txt.IndexOf($ch) -ge 0) {
                        throw ("Invisible watermark char U+{0:X4} found in {1}" -f [int]$ch, $df)
                    }
                }
            }
        }
        "docs_links_exist" {
            $mdFiles = @(
                (Join-Path $RepoRoot "README.md"),
                (Join-Path $RepoRoot "ARCHITECTURE.md"),
                (Join-Path $RepoRoot "docs\SPEC.md")
            )
            foreach ($mf in $mdFiles) {
                if (-not (Test-Path $mf)) { throw "Missing doc: $mf" }
                $txt = [System.IO.File]::ReadAllText($mf, [System.Text.Encoding]::UTF8)
                $dir = Split-Path -Parent $mf
                $matches = [System.Text.RegularExpressions.Regex]::Matches($txt, '\[[^\]]+\]\(([^)]+)\)')
                foreach ($m in $matches) {
                    $target = $m.Groups[1].Value.Trim()
                    if ($target -match '^(https?://|mailto:|#)') { continue }
                    $clean = ($target -split '#')[0]
                    if (-not $clean) { continue }
                    $resolved = Join-Path $dir ($clean -replace '/', '\')
                    if (-not (Test-Path $resolved)) {
                        throw "Broken relative Markdown link '$target' in $mf (expected $resolved)"
                    }
                }
            }
        }
        "cli_docs_commands" {
            $sample = Join-Path $RepoRoot "examples\hello.obs"
            $tmpObs = Join-Path $TmpDir "fmt_sample.obs"
            Copy-Item $sample $tmpObs -Force
            $checks = @(
                @($corkExe, @("--version")),
                @($corkExe, @("--help")),
                @($corkExe, @("check", $sample)),
                @($corkExe, @("fmt", "--check", $tmpObs)),
                @($corkExe, @("lint", $sample)),
                @($corkExe, @("test", $sample)),
                @($obsExe,  @("build", $sample, "-o", (Join-Path $TmpDir "cli_doc.non")))
            )
            foreach ($c in $checks) {
                $r = Invoke-ProcessExact -FilePath $c[0] -Arguments $c[1] -WorkingDirectory $TmpDir -TimeoutMs 15000
                if ($r.ExitCode -ne 0) {
                    throw "CLI command '$($c[0]) $($c[1] -join ' ')' exited $($r.ExitCode):`n$($r.Stderr)"
                }
            }
        }
        "ci_parity_check" {
            $ciPath = Join-Path $RepoRoot ".github\workflows\ci.yml"
            if (-not (Test-Path $ciPath)) { throw "Missing .github/workflows/ci.yml" }
            $ciRaw = Get-Content $ciPath -Raw
            if ($ciRaw -match "\t") { throw "Tab character found in .github/workflows/ci.yml" }
            foreach ($needle in @("cargo test", "cork", "--flow", "cork.flow", "--deny-density")) {
                if ($ciRaw.IndexOf($needle, [System.StringComparison]::Ordinal) -lt 0) {
                    throw ".github/workflows/ci.yml missing '$needle'"
                }
            }
            $flowRes = Invoke-ProcessExact -FilePath $corkExe -Arguments @("--flow", (Join-Path $RepoRoot "cork.flow")) -WorkingDirectory $RepoRoot -EnvVars @{ PATH = "$BinDir;$env:PATH" } -TimeoutMs 120000
            if ($flowRes.ExitCode -ne 0) {
                throw "CI parity cork --flow cork.flow failed: $($flowRes.Stderr)"
            }
            $ddRes = Invoke-ProcessExact -FilePath $corkExe -Arguments @("--deny-density", (Join-Path $RepoRoot "examples\wasm_math.obs")) -WorkingDirectory $RepoRoot
            if ($ddRes.ExitCode -ne 0) {
                throw "CI parity --deny-density failed: $($ddRes.Stderr)"
            }
        }
        "examples_apps_all_run" {
            $dirs = @("examples", "apps")
            $count = 0
            foreach ($d in $dirs) {
                $full = Join-Path $RepoRoot $d
                if (Test-Path $full) {
                    foreach ($f in (Get-ChildItem -Path $full -Filter "*.obs")) {
                        $count++
                        $r = Invoke-ProcessExact -FilePath $corkExe -Arguments @($f.FullName) -WorkingDirectory $RepoRoot -TimeoutMs 15000
                        if ($r.ExitCode -ne 0) {
                            throw "cork $($f.FullName) exited $($r.ExitCode):`n$($r.Stderr)"
                        }
                    }
                }
            }
            if ($count -lt 5) {
                throw "Expected at least 5 example/app .obs files (including Padora/Etas demos), found $count"
            }
        }
        "examples_test_sweep" {
            $exDir = Join-Path $RepoRoot "examples"
            $r = Invoke-ProcessExact -FilePath $corkExe -Arguments @("test", $exDir) -WorkingDirectory $RepoRoot -TimeoutMs 30000
            if ($r.ExitCode -ne 0) {
                throw "cork test examples/ exited $($r.ExitCode):`n$($r.Stdout)`n$($r.Stderr)"
            }
        }
        "cork_copy_cli_parity" {
            $corkCopy = Join-Path $TmpDir "cork.exe"
            $obsCopy = Join-Path $TmpDir "obs.exe"
            Copy-Item $corkExe $corkCopy -Force
            Copy-Item $obsExe $obsCopy -Force
            $r1 = Invoke-ProcessExact -FilePath $corkCopy -Arguments @("--version") -WorkingDirectory $TmpDir
            $r2 = Invoke-ProcessExact -FilePath $obsCopy -Arguments @("--version") -WorkingDirectory $TmpDir
            if ($r1.ExitCode -ne 0 -or $r2.ExitCode -ne 0) {
                throw "Copied cork.exe/obs.exe --version failed"
            }
            $sample = Join-Path $RepoRoot "examples\hello.obs"
            $outWasm = Join-Path $TmpDir "parity.non"
            $r3 = Invoke-ProcessExact -FilePath $obsCopy -Arguments @("build", $sample, "-o", $outWasm) -WorkingDirectory $TmpDir
            if ($r3.ExitCode -ne 0 -or -not (Test-Path $outWasm)) {
                throw "Copied obs.exe build failed: $($r3.Stderr)"
            }
        }
        default {
            throw "Unknown ps_check type: $checkType"
        }
    }
}

function Invoke-TcpLocalhostTest {
    param(
        $TestCase,
        [string]$RepoRoot,
        [string]$BinDir,
        [string]$TmpDir
    )

    $fixtureRel = [string](Get-ObjectProp $TestCase "fixture")
    $fixtureAbs = Join-Path $RepoRoot ($fixtureRel -replace '/', '\')
    $templateText = [System.IO.File]::ReadAllText($fixtureAbs, [System.Text.Encoding]::UTF8)

    $respBody = [string](Get-ObjectProp $TestCase "http_response_body")
    if (-not $respBody) { $respBody = '{"status":"ok","value":42}' }
    $httpMode = [bool](Get-ObjectProp $TestCase "http_mode")

    $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port

    $renderedObs = $templateText.Replace("{PORT}", [string]$port).Replace("{TMP}", ($TmpDir -replace '\\', '/'))
    $obsFile = Join-Path $TmpDir (Split-Path -Leaf $fixtureAbs)
    [System.IO.File]::WriteAllText($obsFile, $renderedObs, (New-Object System.Text.UTF8Encoding($false)))

    $rs = [System.Management.Automation.Runspaces.RunspaceFactory]::CreateRunspace()
    $rs.Open()
    $ps = [System.Management.Automation.PowerShell]::Create()
    $ps.Runspace = $rs
    [void]$ps.AddScript({
        param($ListenerObj, $Body, $IsHttp)
        try {
            $deadline = [DateTime]::UtcNow.AddSeconds(12)
            while ([DateTime]::UtcNow -lt $deadline) {
                if ($ListenerObj.Pending()) {
                    $client = $ListenerObj.AcceptTcpClient()
                    try {
                        $stream = $client.GetStream()
                        $stream.ReadTimeout = 2000
                        $buf = New-Object byte[] 4096
                        try { [void]$stream.Read($buf, 0, $buf.Length) } catch {}
                        $payload = if ($IsHttp) {
                            $bLen = [System.Text.Encoding]::UTF8.GetByteCount($Body)
                            "HTTP/1.1 200 OK`r`nContent-Type: application/json`r`nContent-Length: $bLen`r`nConnection: close`r`n`r`n$Body"
                        } else {
                            $Body
                        }
                        $outBytes = [System.Text.Encoding]::UTF8.GetBytes($payload)
                        $stream.Write($outBytes, 0, $outBytes.Length)
                        $stream.Flush()
                    } finally {
                        $client.Close()
                    }
                    break
                }
                Start-Sleep -Milliseconds 25
            }
        } catch {}
    }).AddArgument($listener).AddArgument($respBody).AddArgument($httpMode)

    $asyncResult = $ps.BeginInvoke()

    try {
        $corkExe = Join-Path $BinDir "cork.exe"
        $args = Expand-ArgTokens -ArgsList (Get-ObjectProp $TestCase "args") -RepoRoot $RepoRoot -TmpDir $TmpDir -FixturePath $obsFile -BinDir $BinDir -Port $port
        if (-not $args -or $args.Count -eq 0) {
            $args = @($obsFile)
        }
        $envMap = @{ PATH = "$BinDir;$env:PATH"; OBS_TEST_PORT = [string]$port }
        $res = Invoke-ProcessExact -FilePath $corkExe -Arguments $args -WorkingDirectory $TmpDir -EnvVars $envMap -TimeoutMs 15000

        $expectExit = Get-ObjectProp $TestCase "expect_exit"
        if ($null -eq $expectExit) { $expectExit = 0 }
        if ($res.ExitCode -ne [int]$expectExit) {
            throw "tcp_localhost test expected exit $expectExit, got $($res.ExitCode).`nStdout:`n$($res.Stdout)`nStderr:`n$($res.Stderr)"
        }

        Assert-TextConditions -Text $res.Stdout -StreamLabel "stdout" `
            -ContainsList (Get-ObjectProp $TestCase "stdout_contains") `
            -NotContainsList (Get-ObjectProp $TestCase "stdout_not_contains") `
            -RegexList (Get-ObjectProp $TestCase "stdout_regex") `
            -OrderList (Get-ObjectProp $TestCase "stdout_order")

        $fileContains = Get-ObjectProp $TestCase "file_contains"
        if ($fileContains) {
            foreach ($fc in $fileContains) {
                $fp = ([string](Get-ObjectProp $fc "path")).Replace("{TMP}", $TmpDir).Replace("{REPO}", $RepoRoot)
                if (-not (Test-Path $fp)) { throw "Expected file missing: $fp" }
                $txt = [System.IO.File]::ReadAllText($fp, [System.Text.Encoding]::UTF8)
                $needle = [string](Get-ObjectProp $fc "contains")
                if ($txt.IndexOf($needle, [System.StringComparison]::Ordinal) -lt 0) {
                    throw "File '$fp' missing '$needle'"
                }
            }
        }
    } finally {
        try { $listener.Stop() } catch {}
        try { $ps.EndInvoke($asyncResult) } catch {}
        $ps.Dispose()
        $rs.Close()
        $rs.Dispose()
    }
}

function Invoke-RunnerStep {
    param(
        $TestCase,
        [string]$RepoRoot,
        [string]$BinDir,
        [string]$TmpDir
    )

    $runner = [string](Get-ObjectProp $TestCase "runner")
    switch ($runner) {
        "cli" {
            $cmds = Get-ObjectProp $TestCase "commands"
            if ($cmds) {
                foreach ($c in $cmds) {
                    Invoke-SingleCliStep -Step $c -RepoRoot $RepoRoot -BinDir $BinDir -TmpDir $TmpDir
                }
            } else {
                Invoke-SingleCliStep -Step $TestCase -RepoRoot $RepoRoot -BinDir $BinDir -TmpDir $TmpDir
            }
        }
        "wasm" {
            $obsExe = Join-Path $BinDir "obs.exe"
            $copyDirRel = Get-ObjectProp $TestCase "copy_dir"
            $fixtureRel = [string](Get-ObjectProp $TestCase "fixture")
            if ($fixtureRel.Contains("{TMP}")) {
                $fixtureAbs = $fixtureRel.Replace("{TMP}", $TmpDir) -replace '/', '\'
            } else {
                $fixtureAbs = Join-Path $RepoRoot ($fixtureRel -replace '/', '\')
            }
            if ($copyDirRel) {
                $srcDir = Join-Path $RepoRoot ($copyDirRel -replace '/', '\')
                Copy-Item -Path (Join-Path $srcDir "*") -Destination $TmpDir -Recurse -Force
                $fixtureAbs = Join-Path $TmpDir (Split-Path -Leaf $fixtureAbs)
            }

            $outNon = Join-Path $TmpDir "out.non"
            $buildArgs = New-Object System.Collections.Generic.List[string]
            $buildArgs.Add("build")
            $buildArgs.Add($fixtureAbs)
            $extraArgs = Get-ObjectProp $TestCase "extra_build_args"
            if ($extraArgs) {
                foreach ($ea in $extraArgs) { $buildArgs.Add([string]$ea) }
            }
            $buildArgs.Add("-o")
            $buildArgs.Add($outNon)

            $buildRes = Invoke-ProcessExact -FilePath $obsExe -Arguments $buildArgs.ToArray() -WorkingDirectory $TmpDir -TimeoutMs 15000
            $expectBuildFail = [bool](Get-ObjectProp $TestCase "expect_build_fail")
            if ($expectBuildFail) {
                if ($buildRes.ExitCode -eq 0) {
                    throw "Expected obs build to fail, but it exited 0"
                }
                return
            }
            if ($buildRes.ExitCode -ne 0) {
                throw "obs build .non failed (exit $($buildRes.ExitCode)):`n$($buildRes.Stderr)`n$($buildRes.Stdout)"
            }

            $magicChk = Test-WasmMagic -FilePath $outNon
            if (-not $magicChk.Ok) { throw $magicChk.Reason }

            $abi = Get-ObjectProp $TestCase "wasm_abi"
            if (-not $abi) { $abi = "default" }
            $fnName = Get-ObjectProp $TestCase "wasm_fn"
            if (-not $fnName) { $fnName = "main" }

            $runnerJs = Join-Path $RepoRoot "e2e\helpers\wasm_runner.js"

            $invocations = Get-ObjectProp $TestCase "wasm_invocations"
            if (-not $invocations) {
                $invocations = @($TestCase)
            }

            foreach ($inv in $invocations) {
                $nodeArgs = New-Object System.Collections.Generic.List[string]
                $nodeArgs.Add($runnerJs)
                $nodeArgs.Add($outNon)
                $nodeArgs.Add("--abi")
                $nodeArgs.Add([string]$abi)
                $invFn = Get-ObjectProp $inv "wasm_fn"
                if ($invFn) { $fnName = [string]$invFn }
                $nodeArgs.Add("--fn")
                $nodeArgs.Add([string]$fnName)

                $wInput = Get-ObjectProp $inv "wasm_input"
                if ($null -ne $wInput) {
                    $nodeArgs.Add("--input")
                    $nodeArgs.Add([string]$wInput)
                }
                $wInputLen = Get-ObjectProp $inv "wasm_input_repeat_len"
                if ($null -ne $wInputLen) {
                    $padStr = '{"payload":"' + ('x' * ([int]$wInputLen - 14)) + '"}'
                    $inFile = Join-Path $TmpDir "pandora_big_input.json"
                    [System.IO.File]::WriteAllText($inFile, $padStr, (New-Object System.Text.UTF8Encoding($false)))
                    $nodeArgs.Add("--input-file")
                    $nodeArgs.Add($inFile)
                }
                $wArgs = Get-ObjectProp $inv "wasm_args"
                if ($wArgs) {
                    foreach ($wa in $wArgs) {
                        $nodeArgs.Add("--arg")
                        $nodeArgs.Add([string]$wa)
                    }
                }

                $nodeRes = Invoke-ProcessExact -FilePath "node" -Arguments $nodeArgs.ToArray() -WorkingDirectory $TmpDir -TimeoutMs 15000
                if ($nodeRes.ExitCode -ne 0) {
                    throw "wasm_runner.js failed (exit $($nodeRes.ExitCode)):`n$($nodeRes.Stdout)`n$($nodeRes.Stderr)"
                }

                $wJson = $nodeRes.Stdout | ConvertFrom-Json
                if (-not [bool](Get-ObjectProp $wJson "ok")) {
                    throw "Wasm runner returned ok=false: $($nodeRes.Stdout)"
                }

                $expVal = Get-ObjectProp $inv "expect_value"
                if ($null -ne $expVal) {
                    $actualVal = Get-ObjectProp $wJson "value"
                    if ([string]$actualVal -ne [string]$expVal) {
                        throw "Wasm function '$fnName' expected value $expVal, got $actualVal"
                    }
                }
                $expNonZeroVal = [bool](Get-ObjectProp $inv "expect_nonzero")
                if ($expNonZeroVal) {
                    $actualVal = Get-ObjectProp $wJson "value"
                    if ([string]$actualVal -eq "0" -or $null -eq $actualVal) {
                        throw "Wasm function '$fnName' expected non-zero value, got $actualVal"
                    }
                }

                $expImports = Get-ObjectProp $inv "expect_imports"
                if ($null -ne $expImports) {
                    $actualImports = [int](Get-ObjectProp $wJson "imports")
                    if ($actualImports -ne [int]$expImports) {
                        throw "Expected $expImports Wasm imports, got $actualImports"
                    }
                }

                $outContains = Get-ObjectProp $inv "output_contains"
                if ($outContains) {
                    $outStr = [string](Get-ObjectProp $wJson "output")
                    foreach ($needle in $outContains) {
                        if ($outStr.IndexOf([string]$needle, [System.StringComparison]::Ordinal) -lt 0) {
                            throw "Pandora output missing '$needle'. Output: $outStr"
                        }
                    }
                }

                $expectOutputJson = [bool](Get-ObjectProp $inv "expect_output_json")
                if ($expectOutputJson) {
                    $outStr = [string](Get-ObjectProp $wJson "output")
                    try { $null = $outStr | ConvertFrom-Json } catch {
                        throw "Pandora output is not valid JSON: $outStr"
                    }
                }

                $memContains = Get-ObjectProp $inv "memory_contains"
                if ($memContains) {
                    $memStrings = @((Get-ObjectProp $wJson "memory_strings")) -join "`n"
                    foreach ($needle in $memContains) {
                        if ($memStrings.IndexOf([string]$needle, [System.StringComparison]::Ordinal) -lt 0) {
                            throw "Wasm memory missing string '$needle'. Memory strings:`n$memStrings"
                        }
                    }
                }
            }
        }
        "native_nox" {
            $obsExe = Join-Path $BinDir "obs.exe"
            $copyDirRel = Get-ObjectProp $TestCase "copy_dir"
            $fixtureRel = [string](Get-ObjectProp $TestCase "fixture")
            if ($fixtureRel.Contains("{TMP}")) {
                $fixtureAbs = $fixtureRel.Replace("{TMP}", $TmpDir) -replace '/', '\'
            } else {
                $fixtureAbs = Join-Path $RepoRoot ($fixtureRel -replace '/', '\')
            }
            if ($copyDirRel) {
                $srcDir = Join-Path $RepoRoot ($copyDirRel -replace '/', '\')
                Copy-Item -Path (Join-Path $srcDir "*") -Destination $TmpDir -Recurse -Force
                $fixtureAbs = Join-Path $TmpDir (Split-Path -Leaf $fixtureAbs)
            }

            $outNox = Join-Path $TmpDir "out.nox"
            $buildRes = Invoke-ProcessExact -FilePath $obsExe -Arguments @("build", $fixtureAbs, "-o", $outNox) -WorkingDirectory $TmpDir -TimeoutMs 15000
            $expectBuildFail = [bool](Get-ObjectProp $TestCase "expect_build_fail")
            if ($expectBuildFail) {
                if ($buildRes.ExitCode -eq 0) {
                    throw "Expected obs build .nox to fail, but exited 0"
                }
                return
            }
            if ($buildRes.ExitCode -ne 0) {
                throw "obs build .nox failed (exit $($buildRes.ExitCode)):`n$($buildRes.Stderr)`n$($buildRes.Stdout)"
            }

            $peChk = Test-PE32PlusHeader -FilePath $outNox
            if (-not $peChk.Ok) { throw $peChk.Reason }

            $runRes = Invoke-ProcessExact -FilePath $outNox -Arguments @() -WorkingDirectory $TmpDir -TimeoutMs 10000
            if ($runRes.TimedOut) {
                throw "Native .nox execution timed out"
            }

            $expExit = Get-ObjectProp $TestCase "expect_exit"
            $expExitNonZero = [bool](Get-ObjectProp $TestCase "expect_exit_nonzero")
            if ($expExitNonZero) {
                if ($runRes.ExitCode -eq 0) {
                    throw "Native .nox expected non-zero exit code, got 0. Stdout:`n$($runRes.Stdout)"
                }
            } elseif ($null -ne $expExit -and $runRes.ExitCode -ne [int]$expExit) {
                throw "Native .nox expected exit code $expExit, got $($runRes.ExitCode). Stdout:`n$($runRes.Stdout)"
            }

            Assert-TextConditions -Text $runRes.Stdout -StreamLabel "nox_stdout" `
                -ContainsList (Get-ObjectProp $TestCase "stdout_contains") `
                -NotContainsList (Get-ObjectProp $TestCase "stdout_not_contains") `
                -RegexList (Get-ObjectProp $TestCase "stdout_regex") `
                -OrderList (Get-ObjectProp $TestCase "stdout_order")

            $minOutLen = Get-ObjectProp $TestCase "stdout_min_length"
            if ($null -ne $minOutLen -and $runRes.Stdout.Length -lt [int]$minOutLen) {
                throw "Native .nox stdout length $($runRes.Stdout.Length) < expected $minOutLen"
            }
        }
        "lsp" {
            $corkExe = Join-Path $BinDir "cork.exe"
            $copyDirRel = Get-ObjectProp $TestCase "copy_dir"
            if ($copyDirRel) {
                $srcDir = Join-Path $RepoRoot ($copyDirRel -replace '/', '\')
                Copy-Item -Path (Join-Path $srcDir "*") -Destination $TmpDir -Recurse -Force
            }
            $scriptRel = [string](Get-ObjectProp $TestCase "script")
            if ($scriptRel.Contains("{TMP}")) {
                $scriptAbs = $scriptRel.Replace("{TMP}", $TmpDir) -replace '/', '\'
            } else {
                $scriptAbs = Join-Path $RepoRoot ($scriptRel -replace '/', '\')
            }
            $clientJs = Join-Path $RepoRoot "e2e\helpers\lsp_client.js"

            $lspRes = Invoke-ProcessExact -FilePath "node" -Arguments @($clientJs, "--bin", $corkExe, "--workdir", $TmpDir, $scriptAbs) -WorkingDirectory $TmpDir -TimeoutMs 20000
            if ($lspRes.ExitCode -ne 0) {
                throw "lsp_client.js failed (exit $($lspRes.ExitCode)):`n$($lspRes.Stdout)`n$($lspRes.Stderr)"
            }
        }
        "live" {
            $corkExe = Join-Path $BinDir "cork.exe"
            $stdinLines = Get-ObjectProp $TestCase "stdin_lines"
            $stdinText = ""
            if ($stdinLines) {
                $stdinText = ($stdinLines -join "`n") + "`n"
            } else {
                $stdinText = [string](Get-ObjectProp $TestCase "stdin")
            }

            $liveArgs = @("--live")
            $customArgs = Get-ObjectProp $TestCase "args"
            if ($customArgs) { $liveArgs = @($customArgs) }

            $res = Invoke-ProcessExact -FilePath $corkExe -Arguments $liveArgs -WorkingDirectory $TmpDir -StdinText $stdinText -TimeoutMs 15000
            $expectExit = Get-ObjectProp $TestCase "expect_exit"
            if ($null -eq $expectExit) { $expectExit = 0 }
            if ($res.ExitCode -ne [int]$expectExit) {
                throw "L.I.V.E. session expected exit $expectExit, got $($res.ExitCode).`nStdout:`n$($res.Stdout)`nStderr:`n$($res.Stderr)"
            }

            $cleanOut = Strip-AnsiCodes -Text ($res.Stdout + "`n" + $res.Stderr)
            Assert-TextConditions -Text $cleanOut -StreamLabel "live_output" `
                -ContainsList (Get-ObjectProp $TestCase "stdout_contains") `
                -NotContainsList (Get-ObjectProp $TestCase "stdout_not_contains") `
                -RegexList (Get-ObjectProp $TestCase "stdout_regex") `
                -OrderList (Get-ObjectProp $TestCase "stdout_order")
        }
        "tcp_localhost" {
            Invoke-TcpLocalhostTest -TestCase $TestCase -RepoRoot $RepoRoot -BinDir $BinDir -TmpDir $TmpDir
        }
        "ps_check" {
            Invoke-PsCheck -TestCase $TestCase -RepoRoot $RepoRoot -BinDir $BinDir -TmpDir $TmpDir
        }
        "multi" {
            $copyDirRel = Get-ObjectProp $TestCase "copy_dir"
            if ($copyDirRel) {
                $srcDir = Join-Path $RepoRoot ($copyDirRel -replace '/', '\')
                Copy-Item -Path (Join-Path $srcDir "*") -Destination $TmpDir -Recurse -Force
            }
            $steps = Get-ObjectProp $TestCase "steps"
            foreach ($s in $steps) {
                Invoke-RunnerStep -TestCase $s -RepoRoot $RepoRoot -BinDir $BinDir -TmpDir $TmpDir
            }
        }
        default {
            throw "Unknown runner '$runner'"
        }
    }
}

function Invoke-E2ETestCase {
    param(
        $TestCase,
        [string]$RepoRoot,
        [string]$BinDir,
        [switch]$KeepTmp
    )

    $testId = [string](Get-ObjectProp $TestCase "id")
    $tmpDir = New-E2EScratchDir -RepoRoot $RepoRoot -TestId $testId
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $passed = $false
    $errorMsg = ""

    try {
        Invoke-RunnerStep -TestCase $TestCase -RepoRoot $RepoRoot -BinDir $BinDir -TmpDir $tmpDir
        $passed = $true
    } catch {
        $passed = $false
        $errorMsg = $_.Exception.Message
    } finally {
        $sw.Stop()
        if (-not $KeepTmp) {
            Remove-E2EScratchDir -Dir $tmpDir
        }
    }

    return [PSCustomObject]@{
        id         = $testId
        tier       = [int](Get-ObjectProp $TestCase "tier")
        feature    = [string](Get-ObjectProp $TestCase "feature")
        min_stage  = [string](Get-ObjectProp $TestCase "min_stage")
        name       = [string](Get-ObjectProp $TestCase "name")
        status     = if ($passed) { "PASS" } else { "FAIL" }
        duration_ms = [int]$sw.ElapsedMilliseconds
        error      = $errorMsg
    }
}
