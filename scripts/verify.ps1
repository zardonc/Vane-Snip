param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path $PSScriptRoot
$taskOriginalPath = $env:PATH
$taskOriginalLocation = Get-Location
try {
    Set-Location -LiteralPath $taskRoot
    $taskCargo = rustup which cargo
    if ($LASTEXITCODE -ne 0) { throw 'Pinned Cargo is unavailable' }
    $env:PATH = (Split-Path $taskCargo) + ';' + $taskOriginalPath
    $taskEvidence = Join-Path $taskRoot 'target/implementation-evidence'
    New-Item -ItemType Directory -Force -Path $taskEvidence | Out-Null
    function Invoke-TaskCargo([string]$name, [string[]]$arguments) {
        & $taskCargo @arguments *> (Join-Path $taskEvidence "$name.log")
        if ($LASTEXITCODE -ne 0) {
            Get-Content -LiteralPath (Join-Path $taskEvidence "$name.log") -Tail 25
            throw "$name failed ($LASTEXITCODE)"
        }
        Write-Output "$name passed"
    }
    Invoke-TaskCargo 'format' @('fmt','--all','--','--check')
    Invoke-TaskCargo 'check' @('check','--locked','--workspace','--all-targets')
    Invoke-TaskCargo 'clippy' @('clippy','--locked','--workspace','--all-targets','--','-D','warnings')
    Invoke-TaskCargo 'licenses' @('run','--locked','-p','xtask','--','licenses')
    if (!$SkipTests) {
        & $taskCargo test --locked --workspace --no-run --message-format=json > (Join-Path $taskEvidence 'test-build.jsonl') 2> (Join-Path $taskEvidence 'test-build.log')
        if ($LASTEXITCODE -ne 0) { throw 'Test compilation failed; see test-build.log' }
        $taskArtifacts = @(Get-Content -LiteralPath (Join-Path $taskEvidence 'test-build.jsonl') | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable } | ForEach-Object { $_.executable } | Sort-Object -Unique)
        foreach ($taskExecutable in $taskArtifacts) {
            $taskName = [IO.Path]::GetFileNameWithoutExtension($taskExecutable)
            $taskProcess = Start-Process -FilePath $taskExecutable -ArgumentList '--test-threads=1' -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $taskEvidence "$taskName.stdout.log") -RedirectStandardError (Join-Path $taskEvidence "$taskName.stderr.log")
            if (!$taskProcess.WaitForExit(60000)) {
                Stop-Process -Id $taskProcess.Id
                throw "$taskName exceeded its 60-second execution limit"
            }
            if ($taskProcess.ExitCode -ne 0) { throw "$taskName failed; see its logs" }
            Write-Output "$taskName passed"
        }
        Invoke-TaskCargo 'doctests' @('test','--locked','--workspace','--doc')
    }
    git rev-parse HEAD > (Join-Path $taskEvidence 'source-revision.txt')
} finally {
    $env:PATH = $taskOriginalPath
    Set-Location -LiteralPath $taskOriginalLocation
}
