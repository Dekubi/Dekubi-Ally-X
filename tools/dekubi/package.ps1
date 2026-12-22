# Builds the portable Dekubi X folder and zip (Windows). Adapted from the manual 0.1.4x
# convention of Dekubi-Ally-X; output goes OUTSIDE the repository, next to it:
#   <repo>\..\dist\Dekubi-Larp-<version>\Dekubi X <version>\   and   ...\Dekubi-Larp-<version>-portable.zip
# Run: powershell -ExecutionPolicy Bypass -File tools\dekubi\package.ps1 [-Version 0.2.1] [-SkipBuild]
# Never commit what it writes (binaries, DLLs, zips).
param(
    [string]$Version = '0.2.1',
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
if ($Version -match '^\d+\.0(\.0)?$') { throw "Version $Version looks like N.0 / N.0.0; use a real release number." }
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$proj = Split-Path $root -Parent
$dist = Join-Path $proj "dist\Dekubi-Larp-$Version"
$dir = Join-Path $dist "Dekubi X $Version"
$zip = Join-Path $dist "Dekubi-Larp-$Version-portable.zip"

# A redistributable whose source folder is gone: the newest earlier package's copy.
function Find-Shipped([string]$Relative) {
    Get-ChildItem (Join-Path $proj 'dist\Dekubi-Larp-*\Dekubi X *') -Directory |
        Where-Object { $_.FullName -ne $dir -and (Test-Path (Join-Path $_.FullName $Relative)) } |
        Sort-Object { [version]($_.Name -replace '^Dekubi X ', '') } -Descending |
        Select-Object -First 1 | ForEach-Object { Join-Path $_.FullName $Relative }
}

Push-Location $root
try {
    if (-not $SkipBuild) {
        cargo build --release -p larp --locked
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $exe = Join-Path $target 'release\larp.exe'
    if (-not (Test-Path $exe)) { throw "No $exe; build first (cargo build --release -p larp)." }
    # The replacement shaders the build compiles; larp refuses to start without them ("no replacement shaders").
    $shaders = Join-Path $target 'shader-replace'
    if (-not (Get-ChildItem $shaders -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1)) {
        throw "No replacement shaders in $shaders (missing or empty); build first (cargo build --release -p larp)."
    }

    if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
    New-Item -ItemType Directory -Force $dir | Out-Null

    # One binary, two names: Dekubi X.exe for players, Larp.exe for SunshineMenu-Larp.
    Copy-Item $exe (Join-Path $dir 'Dekubi X.exe')
    Copy-Item $exe (Join-Path $dir 'Larp.exe')
    Copy-Item $shaders (Join-Path $dir 'shader-replace') -Recurse
    Copy-Item (Join-Path $root 'LICENSE') (Join-Path $dir 'LICENSE.txt')
    Copy-Item (Join-Path $root 'WHATS_NEW.md') $dir
    # RenoDX (MIT): its notice ships with the grading code built into the exe.
    $renodx = Join-Path $proj 'renodx\LICENSE'
    if (-not (Test-Path $renodx)) { $renodx = Find-Shipped 'licenses\renodx-LICENSE.txt' }
    if ($renodx -and (Test-Path $renodx)) {
        New-Item -ItemType Directory -Force (Join-Path $dir 'licenses') | Out-Null
        Copy-Item $renodx (Join-Path $dir 'licenses\renodx-LICENSE.txt')
    } else { Write-Warning "renodx\LICENSE not found at ${renodx}: RenoDX's MIT notice must ship with the package." }
    foreach ($n in 'vcruntime140.dll', 'vcruntime140_1.dll') { Copy-Item (Join-Path $env:SystemRoot "System32\$n") $dir }

    # Agility SDK 1.620.2 runtime (apps/larp/src/agility.rs expects D3D12\ beside the exe; redistributable).
    $d3d = Join-Path $proj 'D3D12'
    if (Test-Path (Join-Path $d3d 'D3D12Core.dll')) {
        Copy-Item $d3d $dir -Recurse
    } else { Write-Warning "D3D12\D3D12Core.dll not found at ${d3d}: Windows' own D3D12 runtime will be used." }

    # SDL3 (zlib license) beside the exe: DualSense / DualShock 4 natively, not through XInput (larp-hle gameinput/sdl.rs).
    $sdl = Join-Path $proj 'SDL3.dll'
    if (Test-Path $sdl) { Copy-Item $sdl $dir }
    else { Write-Warning "SDL3.dll not found at ${sdl}: PlayStation pads fall back to XInput." }

    # Intel XeSS frame generation (not in the repository).
    $xess = Join-Path $proj 'xess\libxess_fg.dll'
    if (Test-Path $xess) {
        New-Item -ItemType Directory -Force (Join-Path $dir 'xess') | Out-Null
        Copy-Item $xess (Join-Path $dir 'xess')
        # XeSS-FG needs Intel's XeLL beside it (crates/larp-gpu/src/xefg.rs load()).
        $xell = Join-Path $proj 'xess\libxell.dll'
        if (Test-Path $xell) { Copy-Item $xell (Join-Path $dir 'xess') }
        else { Write-Warning "xess\libxell.dll not found at ${xell}: XeSS-FG cannot start without it." }
        # Intel's XeSS license travels with its DLLs.
        $xlic = Join-Path $proj 'xess\LICENSE.txt'
        if (Test-Path $xlic) { Copy-Item $xlic (Join-Path $dir 'xess') }
        else { Write-Warning "xess\LICENSE.txt not found at ${xlic}: Intel's license must ship with the XeSS DLLs." }
    } else { Write-Warning "xess\libxess_fg.dll not found at ${xess}: XeSS-FG will be missing from the package." }

    # AMD FidelityFX SDK v2.4.0 signed DX12 DLLs (MIT license; ffx.rs looks in fsr\ beside the exe).
    $fsr = Join-Path $proj 'ReVIctory\bin\fidelityfx-2.4.0'
    $fsrDlls = 'amd_fidelityfx_loader_dx12.dll', 'amd_fidelityfx_upscaler_dx12.dll', 'amd_fidelityfx_framegeneration_dx12.dll'
    if (-not (Test-Path (Join-Path $fsr $fsrDlls[0]))) {
        $shipped = Find-Shipped "fsr\$($fsrDlls[0])"
        if ($shipped) { $fsr = Split-Path $shipped -Parent }
    }
    $signed = @($fsrDlls | Where-Object {
        $f = Join-Path $fsr $_
        (Test-Path $f) -and ($sig = Get-AuthenticodeSignature $f).Status -eq 'Valid' -and
            $sig.SignerCertificate.Subject -like 'CN=Advanced Micro Devices*'
    })
    if ($signed.Count -eq $fsrDlls.Count) {
        New-Item -ItemType Directory -Force (Join-Path $dir 'fsr') | Out-Null
        foreach ($d in $fsrDlls) {
            $src = Join-Path $fsr $d
            if (Test-Path $src) { Copy-Item $src (Join-Path $dir 'fsr') }
        }
        $flic = Join-Path $fsr 'LICENSE.txt'
        if (Test-Path $flic) {
            Copy-Item $flic (Join-Path $dir 'fsr\LICENSE.txt')
            New-Item -ItemType Directory -Force (Join-Path $dir 'licenses') | Out-Null
            Copy-Item $flic (Join-Path $dir 'licenses\amd-fidelityfx-LICENSE.txt')
        }
    } else { Write-Warning "AMD FidelityFX SDK 2.4.0 DLLs (all three, AMD-signed) not found at ${fsr}: FSR will be missing from the package." }

    # Intel XeSS 2.0.2 DX12 runtime (signed by Intel Corporation) + Intel license.
    $xessDll = Join-Path $proj 'OptiScaler\external\xess\bin\libxess.dll'
    if (Test-Path $xessDll) {
        Copy-Item $xessDll (Join-Path $dir 'libxess.dll')
        $xessLic = Join-Path $proj 'OptiScaler\external\xess\LICENSE.txt'
        if (Test-Path $xessLic) {
            $licDir = Join-Path $dir 'LICENSES'
            New-Item -ItemType Directory -Force $licDir | Out-Null
            Copy-Item $xessLic (Join-Path $licDir 'Intel-XeSS-LICENSE.txt')
        }
    } else { Write-Warning "Intel libxess.dll not found at ${xessDll}: XeSS will be missing from the package." }

    # NVIDIA Reflex 2 Frame Warp (owner's call, with NVIDIA's permission, 2026-12-15): the signed
    # nvngx_latewarp.dll from a local Steam game, in dlss\ beside the exe. Other NVIDIA DLLs stay out.
    $lw = @('Cyberpunk 2077\bin\x64', 'The Finals\Discovery\Binaries\Win64') |
        ForEach-Object { Join-Path ${env:ProgramFiles(x86)} "Steam\steamapps\common\$_\nvngx_latewarp.dll" } |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($lw -and (Get-AuthenticodeSignature $lw).SignerCertificate.Subject -like 'CN=NVIDIA Corporation*') {
        New-Item -ItemType Directory -Force (Join-Path $dir 'dlss') | Out-Null
        Copy-Item $lw (Join-Path $dir 'dlss\nvngx_latewarp.dll')
    } else { Write-Warning "nvngx_latewarp.dll (NVIDIA-signed) not found in Steam: Reflex 2 Frame Warp will be missing from the package." }

    # A clean SunshineMenu-Larp: never the personal menu.log or online.cfg.
    $menu = Join-Path $proj 'SunshineMenu-Larp\SunshineMenu-Larp'
    if (-not (Test-Path (Join-Path $menu 'storymenu.dll'))) { $menu = Join-Path $proj 'SunshineMenu-Larp' }
    if (Test-Path (Join-Path $menu 'storymenu.dll')) {
        $into = Join-Path $dir 'SunshineMenu-Larp'
        Copy-Item $menu $into -Recurse
        Get-ChildItem $into -Recurse -File | Where-Object { $_.Name -like 'menu.log*' -or $_.Name -like 'online.cfg*' -or $_.Name -like '*.bak*' } | Remove-Item -Force
    } else { Write-Warning "SunshineMenu-Larp (storymenu.dll) not found under ${proj}: left out." }

    Set-Content (Join-Path $dir 'Play Multiplayer.cmd') -Encoding ascii -Value @'
@echo off
cd /d "%~dp0"
if not exist "Larp.exe" copy /Y "Dekubi X.exe" "Larp.exe" >nul
start "" "Larp.exe"
'@
    Set-Content (Join-Path $dir 'MULTIPLAYER-README.txt') -Encoding ascii -Value @"
DEKUBI X $Version - CROSS-FORK MULTIPLAYER (SUNSHINEMENU)
=======================================================

1. Double-click 'Play Multiplayer.cmd' (runs Dekubi X as Larp.exe so SunshineMenu attaches).
2. Click 'Mod DLL...' -> pick SunshineMenu-Larp\storymenu.dll.
3. Click Play and load all the way into the game world.
4. Press the mod menu's key (see SunshineMenu-Larp\README.txt) and host or join a session.

Tip: Edit SunshineMenu-Larp\data\online.cfg to set your nick= and password= (UDP 40000).
"@

    # NVIDIA's DLSS / Streamline files are fetched by the person who plays, from NVIDIA (not shipped).
    $sdks = Join-Path $proj 'Dekubi-Ally-X-merge\scripts\get-nvidia-sdks.ps1'
    if (Test-Path $sdks) {
        Copy-Item $sdks (Join-Path $dir 'Get-NVIDIA-SDKs.ps1')
        # The script keeps them under <to>\Streamline\bin\x64; larp looks in dlss\ and streamline\ beside the exe.
        Set-Content (Join-Path $dir 'Get NVIDIA DLSS.cmd') -Encoding ascii -Value @'
@echo off
rem Downloads the NVIDIA files DLSS, Ray Reconstruction, and DLSS Frame Generation need (about 70 MB, from
rem NVIDIA's GitHub, under NVIDIA's licences), stages local Reflex 2 Frame Warp (nvngx_latewarp.dll) if found
rem in Steam (Cyberpunk 2077 / THE FINALS), and puts them in dlss\ and streamline\ beside this program.
rem RTX cards only. Run it once.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Get-NVIDIA-SDKs.ps1" -To "%~dp0nvidia-sdk"
if errorlevel 1 goto done
xcopy /Y /I /Q "%~dp0nvidia-sdk\Streamline\bin\x64\*" "%~dp0dlss\" >nul
xcopy /Y /I /Q "%~dp0nvidia-sdk\Streamline\bin\x64\*" "%~dp0streamline\" >nul
:done
echo.
pause
'@
    } else { Write-Warning "get-nvidia-sdks.ps1 not found at ${sdks}: 'Get NVIDIA DLSS.cmd' left out." }

    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path $dir -DestinationPath $zip
    # The launcher's "Update now" refuses a zip whose size or SHA-256 differs from this line (update.rs `expected`).
    $sums = Join-Path $dist 'SHA256SUMS.txt'
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    Set-Content $sums -Encoding ascii -Value "$hash $((Get-Item $zip).Length) $(Split-Path $zip -Leaf)"
    Write-Host "Sums:   $sums"
    Write-Host "Folder: $dir"
    Write-Host "Zip:    $zip"
} finally { Pop-Location }
