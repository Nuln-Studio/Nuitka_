# 逐个参数跑一遍：每个开关都走 --preview，断言它真的变成了对应的 Nuitka 参数。
# 本地：powershell -File ci/cli-flags.ps1 -ExeDir target\debug
param(
    [string]$ExeDir = "nuitka-rs\target\release"
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$exe = Join-Path $ExeDir "nuitka-rs.exe"
if (-not (Test-Path $exe)) { throw "找不到 $exe，先构建项目" }

$tempRoot = $env:RUNNER_TEMP
if (-not $tempRoot) { $tempRoot = [System.IO.Path]::GetTempPath() }
$work = Join-Path $tempRoot "nuitka-cli-flags"
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $work | Out-Null

$script = Join-Path $work "hello.py"
"print('hello')" | Set-Content -Path $script -Encoding utf8
$assets = Join-Path $work "assets"
New-Item -ItemType Directory -Force -Path $assets | Out-Null
"asset" | Set-Content -Path (Join-Path $assets "a.txt") -Encoding utf8

$failures = New-Object System.Collections.ArrayList
$passed = 0

function Check([string]$label, [string[]]$cliArgs, [string[]]$needles) {
    $output = & $exe --build $script --preview @cliArgs 2>&1
    $code = $LASTEXITCODE
    $text = ($output -join "`n")
    if ($code -ne 0) {
        [void]$failures.Add("$label：退出码 $code`n$text")
        return
    }
    foreach ($needle in $needles) {
        if (-not $text.Contains($needle)) {
            [void]$failures.Add("$label：缺少 $needle`n$text")
            return
        }
    }
    $script:passed += 1
    Write-Host ("  ok  " + $label)
}

function CheckAbsent([string]$label, [string[]]$cliArgs, [string]$needle) {
    $output = & $exe --build $script --preview @cliArgs 2>&1
    $code = $LASTEXITCODE
    $text = ($output -join "`n")
    if ($code -ne 0) {
        [void]$failures.Add("$label：退出码 $code`n$text")
        return
    }
    if ($text.Contains($needle)) {
        [void]$failures.Add("$label：不该出现 $needle`n$text")
        return
    }
    $script:passed += 1
    Write-Host ("  ok  " + $label)
}

function ExpectExit([string]$label, [int]$expect, [string[]]$cliArgs) {
    $outFile = Join-Path $work "out.txt"
    $errFile = Join-Path $work "err.txt"
    $process = Start-Process -FilePath $exe -ArgumentList $cliArgs -Wait -PassThru `
        -RedirectStandardOutput $outFile -RedirectStandardError $errFile
    if ($process.ExitCode -ne $expect) {
        [void]$failures.Add("$label：期望退出码 $expect，实际 $($process.ExitCode)")
        return
    }
    $script:passed += 1
    Write-Host ("  ok  " + $label)
}

Write-Host "== 基础选项 =="
Check "单文件" @("--onefile") @("--onefile")
Check "单目录" @("--standalone") @("--standalone")
Check "隐藏控制台" @("--windowed") @("--windows-console-mode=disable")
Check "显示控制台" @("--console") @("--windows-console-mode=force")
Check "输出目录" @("--out", $work) @("--output-dir=$work")
Check "产物名" @("--name", "demo") @("--output-filename=demo")
Check "图标" @("--icon", (Join-Path $work "app.ico")) @("--windows-icon-from-ico=")
Check "解释器" @("--python", "C:\py\python.exe") @("C:\py\python.exe")
Check "MSVC 版本" @("--compiler", "msvc:14.50") @("--msvc=14.50")
Check "gcc 后端" @("--compiler", "gcc") @("--mingw64")
Check "额外参数" @("--extra", "--follow-imports") @("--follow-imports")
CheckAbsent "关闭自动下载" @("--no-download") "--assume-yes-for-downloads"
Check "进度" @() @("--show-progress")

Write-Host "== 高级参数 =="
Check "插件" @("--plugin", "pyside6") @("--enable-plugin=pyside6")
Check "插件可重复" @("--plugin", "pyside6", "--plugin", "tk-inter") @("--enable-plugin=pyside6", "--enable-plugin=tk-inter")
Check "包含包" @("--include-package", "mypkg") @("--include-package=mypkg")
Check "包含模块" @("--include-module", "mypkg.extra") @("--include-module=mypkg.extra")
Check "数据目录" @("--include-data-dir", "$assets=assets") @("--include-data-dir=$assets=assets")
Check "数据文件" @("--include-data-file", "$($assets)\a.txt=docs/a.txt") @("--include-data-files=")
Check "管理员清单" @("--uac-admin") @("--windows-uac-admin")
Check "辅助功能权限" @("--uac-uiaccess") @("--windows-uac-uiaccess")
Check "公司名" @("--company", "示例公司") @("--company-name=", "示例公司")
Check "产品名" @("--product", "示例产品") @("--product-name=", "示例产品")
Check "文件版本" @("--file-version", "1.2.3.4") @("--file-version=1.2.3.4")
Check "产品版本" @("--product-version", "1.2.3.4") @("--product-version=1.2.3.4")
Check "版权" @("--copyright", "© 2026") @("--copyright=", "2026")
Check "并行数" @("--jobs", "6") @("--jobs=6")
Check "不压缩" @("--no-compression") @("--onefile-no-compression")
Check "LTO 开" @("--lto") @("--lto=yes")
Check "LTO 关" @("--no-lto") @("--lto=no")

Write-Host "== 配置文件往返 =="
$config = Join-Path $work "advanced.json"
& $exe --build $script --saveConfig $config --preview --plugin pyside6 --company "示例公司" --jobs 3 --include-data-dir "$assets=assets" | Out-Null
$roundTripOk = $true
if ($LASTEXITCODE -ne 0) {
    [void]$failures.Add("保存高级配置失败：退出码 $LASTEXITCODE")
    $roundTripOk = $false
} else {
    $loaded = & $exe --useConfig $config --preview 2>&1
    $text = ($loaded -join "`n")
    foreach ($needle in @("--enable-plugin=pyside6", "--company-name=", "--jobs=3", "--include-data-dir=$assets=assets")) {
        if (-not $text.Contains($needle)) {
            [void]$failures.Add("配置往返缺少 $needle`n$text")
            $roundTripOk = $false
        }
    }
    if ($roundTripOk) { $passed += 1; Write-Host "  ok  配置往返" }
}

Write-Host "== JSON 输出 =="
$jsonOut = & $exe --build $script --preview --json --plugin pyside6
if ($LASTEXITCODE -ne 0) {
    [void]$failures.Add("JSON preview 退出码 $LASTEXITCODE")
} else {
    $data = ($jsonOut -join "`n") | ConvertFrom-Json
    if (-not ($data.command -and $data.command.Contains("--enable-plugin=pyside6"))) {
        [void]$failures.Add("JSON preview 里没有插件参数：$($data.command)")
    } else {
        $passed += 1
        Write-Host "  ok  JSON preview"
    }
}

Write-Host "== 错误用法 =="
ExpectExit "未知参数" 2 @("--definitely-not-a-flag")
ExpectExit "缺值" 2 @("--plugin")
ExpectExit "jobs 为 0" 2 @("--jobs", "0")
ExpectExit "jobs 过大" 2 @("--jobs", "999")
ExpectExit "不存在的预设" 3 @("--preset", "no-such-preset")
ExpectExit "不存在的配置" 3 @("--useConfig", (Join-Path $work "missing.json"))

Write-Host ""
if ($failures.Count -gt 0) {
    Write-Host ("失败 " + $failures.Count + " 项，通过 " + $passed + " 项") -ForegroundColor Red
    foreach ($item in $failures) { Write-Host ("- " + $item) -ForegroundColor Red }
    exit 1
}
Write-Host ("参数检查全部通过（" + $passed + " 项）") -ForegroundColor Green
