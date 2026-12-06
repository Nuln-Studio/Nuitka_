# CI 里对「打好的 exe」做黑盒检查：用参数驱动，断言输出和退出码。
# 本地也能跑：powershell -File ci/cli-e2e.ps1
param(
    [string]$ExeDir = "nuitka-rs\target\release"
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$exe = Join-Path $ExeDir "nuitka-rs.exe"
if (-not (Test-Path $exe)) { throw "找不到 $exe，先把项目构建出来" }

$tempRoot = $env:RUNNER_TEMP
if (-not $tempRoot) { $tempRoot = [System.IO.Path]::GetTempPath() }
$workspace = Join-Path $tempRoot "nuitka-cli-e2e"
Remove-Item $workspace -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $workspace | Out-Null

function Write-Step([string]$text) {
    Write-Host ""
    Write-Host "== $text ==" -ForegroundColor Cyan
}

Write-Step "version"
$version = & $exe --version
if ($LASTEXITCODE -ne 0) { throw "--version 退出码 $LASTEXITCODE" }
if (-not (($version | Out-String).Contains("Nuitka++"))) { throw "--version 输出不对：$version" }
Write-Host (($version | Out-String).Trim())

Write-Step "scan --json"
$raw = & $exe --scan --json
if ($LASTEXITCODE -ne 0) { throw "--scan 退出码 $LASTEXITCODE" }
$scan = ($raw -join "`n") | ConvertFrom-Json
if ($scan.schema -ne 1) { throw "schema 不是 1：$($scan.schema)" }
if (-not $scan.status) { throw "缺少 status 字段" }
if (-not $scan.report) { throw "缺少 report 字段" }

Write-Step "check（允许缺环境）"
& $exe --check
$code = $LASTEXITCODE
if ($code -notin @(0, 10, 11, 12, 14)) { throw "--check 退出码 Unexpected：$code" }
Write-Host "check exit=$code"

Write-Step "参数错误"
$errFile = Join-Path $workspace "unknown-flag.err"
$bad = Start-Process -FilePath $exe -ArgumentList "--definitely-not-a-flag" -Wait -PassThru -RedirectStandardError $errFile
if ($bad.ExitCode -ne 2) { throw "未知参数应返回 2，实际 $($bad.ExitCode)" }

Write-Step "构建配置：保存 / 读取 / 预览"
$script = Join-Path $workspace "hello.py"
"print('hello')" | Set-Content -Path $script -Encoding utf8

& $exe --build $script --onefile --windowed --out $workspace --preview
if ($LASTEXITCODE -ne 0) { throw "preview 退出码 $LASTEXITCODE" }

& $exe --build $script --onefile --windowed --out $workspace --saveConfig $workspace --preview
if ($LASTEXITCODE -ne 0) { throw "saveConfig 退出码 $LASTEXITCODE" }
$config = Join-Path $workspace "hello-配置.json"
if (-not (Test-Path $config)) { throw "没有生成 $config" }

$loaded = & $exe --useConfig $workspace --preview
if ($LASTEXITCODE -ne 0) { throw "useConfig 退出码 $LASTEXITCODE" }
$loadedText = ($loaded -join "`n") -replace '"', ''
foreach ($needle in @("--onefile", "--windows-console-mode=disable", "--output-dir=$workspace")) {
    if (-not $loadedText.Contains($needle.Trim())) { throw "来自配置的命令行缺少 $needle：`n$loadedText" }
}

$summary = & $exe --useConfig $workspace --json
if ($LASTEXITCODE -ne 0) { throw "useConfig --json 退出码 $LASTEXITCODE" }
$effective = ($summary -join "`n") | ConvertFrom-Json
if ($effective.form.mode -ne "onefile") { throw "配置模式不对：$($effective.form.mode)" }

Write-Step "预设"
& $exe --listPresets
if ($LASTEXITCODE -ne 0) { throw "--listPresets 退出码 $LASTEXITCODE" }
$presetRaw = & $exe --listPresets --json
if ($LASTEXITCODE -ne 0) { throw "--listPresets --json 退出码 $LASTEXITCODE" }
$presets = ($presetRaw -join "`n") | ConvertFrom-Json
if (-not $presets.presets) { throw "--listPresets --json 里没有 presets 数组" }
if (-not ($presets.presets | Where-Object { $_.name -eq "console-tool" -and $_.valid })) {
    throw "缺少可用的 console-tool 预设"
}
$presetPreview = & $exe --preset gui-pyside6 --build $script --preview
if ($LASTEXITCODE -ne 0) { throw "--preset 退出码 $LASTEXITCODE" }
if (-not (($presetPreview -join " ").Contains("--enable-plugin=pyside6"))) {
    throw "预设参数没生效：$presetPreview"
}

Write-Step "输出文件"
$outFile = Join-Path $workspace "out.txt"
& $exe --version --out-file $outFile
if ($LASTEXITCODE -ne 0) { throw "--out-file 退出码 $LASTEXITCODE" }
if (-not ((Get-Content $outFile -Raw).Contains("Nuitka++"))) { throw "--out-file 内容不对" }

Write-Step "通过"
Write-Host "CLI e2e 全部通过" -ForegroundColor Green
