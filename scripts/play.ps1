# Starts the title with the settings this fork is played with (README.md, "How to run it").
# It runs as the Series S, at 1280x720.
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Safe         without the newer, faster ways (the first thing to try when something is wrong)
# -RayTracing   the title's own ray-traced indirect light: lit interiors, about a third slower
# -Build        target\diag (the default, the build all measurements are of) or target\release
# -More         other settings: -More @{DEKUBI_PANEL='1'}
# Device-removed data keeps page faults only (DEKUBI_D3D12_DRED=faults): the runtime's breadcrumbs
# after every command (=light) cost an RTX 2080 Ti about 37 ms of card time a frame. For a device
# loss: -More @{DEKUBI_D3D12_DRED='light'}
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
# These are the settings docs\findings.md was measured with. scripts\play-foxhound.ps1 and victory.exe play set
# more since (the heaps' records at the submit, write-combined copies left on the card, the texture pool's): to
# compare with those, pass them with -More.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$Safe,
    [switch]$RayTracing,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{}
)
$settings = @{
    DEKUBI_TEXTURE_NO_WAIT = '1'; DEKUBI_RELAY = '2'; DEKUBI_WIDE_BACK = '1'; DEKUBI_CARD_REHASH_RUNS = '1'
    DEKUBI_JOIN_COPIES = '1'; DEKUBI_INDIRECT_WINDOW = '1'; DEKUBI_RELAY_COPY = '1'; DEKUBI_CARD_STEPS = '2'
    DEKUBI_INDIRECT_BATCH = '2'; DEKUBI_MAP_THREADS = '1'; DEKUBI_TITLE_PRIORITIES = '0'; DEKUBI_CARD_AWAKE = '0'
    DEKUBI_SHOW_AFTER = '1'; DEKUBI_AMBIENT = '0.8'; DEKUBI_D3D12_DRED = 'faults'; DEKUBI_SKIP_PIPELINES = 'none'
    DEKUBI_DISPLAY_MODE = '1280x720'
}
if ($Safe) {
    $settings.DEKUBI_UNDER_WIDE = '0'; $settings.DEKUBI_LAND_ECHO = '0'
} else {
    $settings.DEKUBI_THIN = '1'; $settings.DEKUBI_JOIN_PARTS = '8'; $settings.DEKUBI_UPLOAD_AHEAD = '1'
}
if ($RayTracing) { $settings.DEKUBI_BVH_BUILDER = '1' }
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }

$victory = Join-Path $PSScriptRoot "..\target\$Build\victory.exe"
if (-not (Test-Path $victory)) { Write-Host "No $victory. Build it first (README.md)."; exit 1 }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; exit 1 }
# (Other settings left over in this window go; where your files are, and which card, stay: the launcher's KEPT,
# apps\dekubi-ally\src\play.rs. Without DEKUBI_HOME here the files went to %LOCALAPPDATA%, #751.)
$paths = 'DEKUBI_MENU_PAD', 'DEKUBI_HOME', 'DEKUBI_ADAPTER', 'DEKUBI_CONFIG', 'DEKUBI_GAME_DIR', 'DEKUBI_CACHE_DIR', 'DEKUBI_DATA_DIR', 'DEKUBI_STREAMLINE_DIR', 'DEKUBI_FIDELITYFX_DIR', 'DEKUBI_LOG'
Get-ChildItem Env:DEKUBI_* | Where-Object { $_.Name -notin $paths } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$Exe = (Resolve-Path $Exe).Path
Push-Location (Join-Path $PSScriptRoot '..')   # victory.toml is looked for here
try { & $victory run $Exe --console series-s --execute } finally { Pop-Location }
exit $LASTEXITCODE
