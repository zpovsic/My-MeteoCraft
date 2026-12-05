param(
    [switch]$Debug
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path "$PSScriptRoot\.."

if (-not $env:ANDROID_NDK_HOME) {
    $ndkRoot = Join-Path $env:LOCALAPPDATA "Android\Sdk\ndk"
    if (Test-Path $ndkRoot) {
        $latest = Get-ChildItem $ndkRoot -Directory | Sort-Object Name -Descending | Select-Object -First 1
        if ($latest) {
            $env:ANDROID_NDK_HOME = $latest.FullName
        }
    }
}

if (-not $env:ANDROID_NDK_HOME) {
    throw "ANDROID_NDK_HOME is not set and no NDK was found under $env:LOCALAPPDATA\Android\Sdk\ndk"
}

Write-Host "Using NDK: $env:ANDROID_NDK_HOME"
Push-Location $RepoRoot
try {
    $argsList = @(
        "ndk",
        "-t", "arm64-v8a",
        "-t", "x86_64",
        "-o", "android\app\src\main\jniLibs",
        "build",
        "-p", "meteocraft-android"
    )
    if (-not $Debug) {
        $argsList += "--release"
    }
    & cargo @argsList
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    Pop-Location
}
