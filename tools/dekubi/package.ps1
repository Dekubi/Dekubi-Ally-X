# Builds the portable Dekubi X folder and zip (Windows). Adapted from the manual 0.1.4x
# convention of Dekubi-Ally-X; output goes OUTSIDE the repository, next to it:
#   <repo>\..\dist\Dekubi-Larp-<version>\Dekubi X <version>\   and   ...\Dekubi-Larp-<version>-portable.zip
# Run: powershell -ExecutionPolicy Bypass -File tools\dekubi\package.ps1 [-Version 0.2.1] [-SkipBuild]
# Never commit what it writes (binaries, DLLs, zips).
param(
    [string]$Version = '0.2.22',
    [switch]$SkipBuild,
    [switch]$Candidate,
    [switch]$BuildCandidate
)
$ErrorActionPreference = 'Stop'
if ($Version -match '^\d+\.0(\.0)?$') { throw "Version $Version looks like N.0 / N.0.0; use a real release number." }
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$proj = Split-Path $root -Parent
$dist = Join-Path $proj "dist\Dekubi-Larp-$Version"
if ($BuildCandidate) {
    if ($Candidate -or $env:DEKUBI_BUILD_ID -cnotmatch '^[0-9a-f]{12}-[0-9]{14}\z' -or !$env:DEKUBI_BUILD_ID) {
        throw 'BuildCandidate requires a build ID and cannot be combined with Candidate'
    }
    $dist = Join-Path $dist "candidate-$env:DEKUBI_BUILD_ID"
    if (Test-Path -LiteralPath $dist) { throw "Candidate output exists: $dist" }
} elseif ($Candidate) { $dist = Join-Path $dist 'candidate' }
$dir = Join-Path $dist "Dekubi X $Version"
$zip = Join-Path $dist "Dekubi-Larp-$Version-portable.zip"

Push-Location $root
try {
    if (-not $SkipBuild) {
        cargo build --release -p larp --locked -j 4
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

    if (Test-Path $dir) { throw "Release output exists: $dir" }
    New-Item -ItemType Directory -Force $dir | Out-Null

    # One binary, two names: Dekubi X.exe for players, Larp.exe for SunshineMenu-Larp.
    Copy-Item $exe (Join-Path $dir 'Dekubi X.exe')
    Copy-Item $exe (Join-Path $dir 'Larp.exe')
    Copy-Item (Join-Path $root 'launcher\src-tauri\target\release\larp-launcher.exe') $dir
    $pack = New-Item -ItemType Directory (Join-Path $dir 'shader-replace')
    $retired = Get-Content (Join-Path $root 'crates/larp-gpu/src/retired_shaders.rs') -Raw
    foreach ($source in Get-ChildItem (Join-Path $root 'shaders\replace') -File) {
        if ($source.Name -notmatch '^[0-9a-f]{16}\.[^.]+\.(hlsl|views|interface|cbvs|srvs|tsrvs|tuavs)$') { continue }
        if ($retired.Contains('"' + $source.BaseName + '"')) { continue }
        $name = $source.Name -replace '\.hlsl$','.dxil'
        Copy-Item -LiteralPath (Join-Path $shaders $name) -Destination $pack.FullName
    }
    $hdr = New-Item -ItemType Directory (Join-Path $pack.FullName 'hdr')
    foreach ($hash in '6c948c6e56430fb7','7c649c422f6208e4') {
        Copy-Item -LiteralPath (Join-Path $shaders "hdr\$hash.pixel.dxil") -Destination $hdr.FullName
    }
    $sidecar = Join-Path $shaders 'nvidia-od\191ecaed66eea3b1.compute.dxil'
    if (Test-Path $sidecar) { Copy-Item $sidecar (New-Item -ItemType Directory (Join-Path $pack.FullName 'nvidia-od')).FullName }
    $verify = Start-Process -FilePath (Join-Path $dir 'larp-launcher.exe') -WindowStyle Hidden -Wait -PassThru -ArgumentList @('--verify-shader-pack', ('"' + $pack.FullName + '"'))
    if ($verify.ExitCode -ne 0) { throw "Launcher rejected shader pack ($($verify.ExitCode)). Check shaders.sha256 against a clean build." }
    Copy-Item (Join-Path $root 'CREDITS.md') $dir
    $notices = New-Item -ItemType Directory (Join-Path $dir 'licenses')
    foreach ($notice in 'crates/larp-overlay/assets/OFL.txt','third-party/opus-1.5.2/COPYING','third-party/libdeflate-1.27/COPYING','crates/larp-gpu/d3d12ma/LICENSE.txt','crates/larp-gpu/d3d12ma/NOTICES.txt','crates/larp-gpu/src/nis/LICENSE.txt','crates/larp-ultrawide/CREDITS.txt') {
        Copy-Item (Join-Path $root $notice) (Join-Path $notices.FullName ($notice.Replace('/','-')+'.txt'))
    }
    Copy-Item (Join-Path $root 'LICENSE') (Join-Path $dir 'LICENSE.txt')
    Copy-Item (Join-Path $root 'WHATS_NEW.md') $dir
    # RenoDX (MIT): its notice ships with the grading code built into the exe.
    Get-Content (Join-Path $root 'crates/larp-gpu/src/renodx.rs') -First 23 | Set-Content (Join-Path $notices.FullName 'renodx-LICENSE.txt')
    foreach ($n in 'vcruntime140.dll', 'vcruntime140_1.dll') { Copy-Item (Join-Path $env:SystemRoot "System32\$n") $dir }

    # Agility SDK 1.620.2 runtime (apps/larp/src/agility.rs expects D3D12\ beside the exe; redistributable).
    $d3d = Join-Path $proj 'D3D12'
    if (Test-Path (Join-Path $d3d 'D3D12Core.dll')) {
        $runtime = New-Item -ItemType Directory (Join-Path $dir 'D3D12')
        $core = Join-Path $d3d 'D3D12Core.dll'
        if ((Get-FileHash $core).Hash -ne '70A6D47D335B4A15180544C01A35B84474522A369DC582D85FE057313A3AEAA0') { throw "Unexpected D3D12Core" }
        Copy-Item $core $runtime.FullName
        Copy-Item (Join-Path $d3d 'microsoft-d3d12-license.txt') $runtime.FullName
    } else { Write-Warning "D3D12\D3D12Core.dll not found at ${d3d}: Windows' own D3D12 runtime will be used." }

    # Signed FidelityFX 2.4 runtime and MIT notice from Dekubi X v0.2.18.
    $fsr = Join-Path $proj 'releases\runtime-inputs\fsr'
    $pins = @{
        'amd_fidelityfx_framegeneration_dx12.dll' = 'e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6'
        'amd_fidelityfx_loader_dx12.dll' = 'e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb'
        'amd_fidelityfx_upscaler_dx12.dll' = 'aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace'
        'LICENSE.txt' = '30ff9c2bbc8c30557785e9c4858eb445374ced643eaa6f7c9f49ef64a90ae689'
    }
    $runtimeDir = New-Item -ItemType Directory (Join-Path $dir 'fsr')
    foreach ($name in $pins.Keys) {
        $file = Join-Path $fsr $name
        if ((Get-FileHash $file).Hash -ne $pins[$name]) { throw "Unexpected FidelityFX input $name" }
        if ($name.EndsWith('.dll')) {
            $signature = Get-AuthenticodeSignature $file
            if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Advanced Micro Devices(,|$)') {
                throw "Invalid AMD signature on $name"
            }
        }
        Copy-Item -LiteralPath $file -Destination $runtimeDir.FullName
    }
    # Intel XeSS frame generation (not in the repository).
    $xessPins = [ordered]@{
        'libxess_fg.dll' = 'ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27'
        'libxell.dll'    = 'd2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7'
        'LICENSE.txt'    = '784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df'
    }
    $xessDir = Join-Path $proj 'xess'
    if (Test-Path (Join-Path $xessDir 'libxess_fg.dll')) {
        $xessOut = New-Item -ItemType Directory -Force (Join-Path $dir 'xess')
        foreach ($name in $xessPins.Keys) {
            $file = Join-Path $xessDir $name
            if (-not (Test-Path $file)) { throw "Missing Intel XeSS-FG input $name at $file" }
            if ((Get-FileHash $file).Hash -ne $xessPins[$name]) { throw "Unexpected Intel XeSS-FG input $name" }
            if ($name.EndsWith('.dll')) {
                $signature = Get-AuthenticodeSignature $file
                if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Intel Corporation(,|$)') {
                    throw "Invalid Intel signature on $name"
                }
            }
            Copy-Item -LiteralPath $file -Destination $xessOut.FullName
        }
    } else { Write-Warning "xess\libxess_fg.dll not found at ${xessDir}: XeSS-FG will be missing from the package." }

    # Intel XeSS 2.0.2 DX12 runtime (signed by Intel Corporation) + Intel license.
    $xessDll = Join-Path $proj 'OptiScaler\external\xess\bin\libxess.dll'
    if (Test-Path $xessDll) {
        if ((Get-FileHash $xessDll).Hash -ne '251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7') {
            throw "Unexpected Intel libxess.dll"
        }
        $signature = Get-AuthenticodeSignature $xessDll
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Intel Corporation(,|$)') {
            throw "Invalid Intel signature on libxess.dll"
        }
        Copy-Item -LiteralPath $xessDll -Destination (Join-Path $dir 'libxess.dll')
        $xessLic = Join-Path $proj 'OptiScaler\external\xess\LICENSE.txt'
        if (-not (Test-Path $xessLic)) { throw "Missing Intel XeSS LICENSE.txt at $xessLic" }
        if ((Get-FileHash $xessLic).Hash -ne '784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df') {
            throw "Unexpected Intel XeSS LICENSE.txt"
        }
        $licDir = Join-Path $dir 'licenses'
        New-Item -ItemType Directory -Force $licDir | Out-Null
        Copy-Item -LiteralPath $xessLic -Destination (Join-Path $licDir 'Intel-XeSS-LICENSE.txt')
    } else { Write-Warning "Intel libxess.dll not found at ${xessDll}: XeSS will be missing from the package." }

    # NVIDIA Reflex 2 Frame Warp (owner's call, with NVIDIA's permission, 2026-12-15): the signed
    # nvngx_latewarp.dll from a local Steam game, in dlss\ beside the exe. Other NVIDIA DLLs stay out.
    $lw = @('Cyberpunk 2077\bin\x64', 'The Finals\Discovery\Binaries\Win64') |
        ForEach-Object { Join-Path ${env:ProgramFiles(x86)} "Steam\steamapps\common\$_\nvngx_latewarp.dll" } |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($lw -and (Get-AuthenticodeSignature $lw).Status -eq "Valid" -and (Get-AuthenticodeSignature $lw).SignerCertificate.Subject -match '^CN=NVIDIA Corporation(,|$)') {
        New-Item -ItemType Directory -Force (Join-Path $dir 'dlss') | Out-Null
        Copy-Item $lw (Join-Path $dir 'dlss\nvngx_latewarp.dll')
    } else { Write-Warning "nvngx_latewarp.dll (NVIDIA-signed) not found in Steam: Reflex 2 Frame Warp will be missing from the package." }

    Set-Content (Join-Path $dir 'START-HERE.txt') -Encoding ascii -Value @"
Open Dekubi X.exe for settings, Mods, Get Runtimes and verified updates. Use "Dekubi X.exe" launcher for the native fallback.
Use Get Runtimes for optional SDL, NVIDIA and AMD components. Import only files you are licensed to use.
F10 opens settings. F5 opens Mods and Dekubi Online. F9 shows performance.
"@
    $channel = if ($BuildCandidate) { "candidate-$env:DEKUBI_BUILD_ID" } elseif ($Candidate) { 'candidate' } else { 'release' }
    python -I (Join-Path $PSScriptRoot 'zip_release.py') $Version $channel
    if ($LASTEXITCODE -ne 0) { throw "Archive failed" }
    Write-Host "Folder: $dir"
    Write-Host "Zip: $zip"
} finally { Pop-Location }
