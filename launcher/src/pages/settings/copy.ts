// English copy and relative costs are presentation metadata. Values, ranges,
// hardware gates and defaults always come from the native definitions.
export interface SettingCopy {
  label: string
  description?: string
  impact?: Partial<Record<'GPU' | 'VRAM' | 'CPU' | 'Latency', number>>
  tag?: string
}

const waitHelp = 'Experimental. The game may omit draws when this time runs out. Restart to apply.'
const treeHelp = 'Above the original quality, trees may disappear. Restart to apply.'
const thinHelp = 'Above the original quality, colored noise may appear on faces. Restart to apply.'
const rtHelp = 'Experimental. Ray tracing is skipped for this many frames when a world loads. Restart to apply.'
const startupHelp = 'Experimental. Restart the game to apply. Choose Default to restore the original behavior.'

export const settingCopy: Record<string, SettingCopy> = {
  preset: {
    label: 'Quality preset',
    description:
      'Sets upscaling, frame generation, texture quality, draw distance, and crowd and traffic density. Resets LOD. Changing any of these except frame generation shows Custom.',
  },
  console: {
    label: 'Console quality',
    description: 'The console version the game’s graphics start from. Series X adds detail over Series S.',
    impact: { GPU: 2, VRAM: 3 },
  },
  upscaler: {
    label: 'Upscaling',
    description:
      'Renders below your display resolution and rebuilds a sharp image from it. Auto picks the best method for your GPU. TAAU is the game’s own upscaler.',
    impact: { GPU: 2 },
  },
  upscaler_mode: {
    label: 'Upscaling mode',
    description:
      'Lower modes render fewer pixels for higher frame rates. DLAA renders at full resolution for the sharpest image.',
    impact: { GPU: 3, VRAM: 1 },
  },
  rr_mode: { label: 'Ray Reconstruction mode', description: 'Choose a render scale for DLSS Ray Reconstruction. Default follows Upscaling mode.', impact: { GPU: 3, VRAM: 1 } },
  upscaler_sharpening: {
    label: 'Sharpness',
    description: 'Raise for crisper detail. Too high adds bright halos around edges.',
  },
  ray_reconstruction: {
    label: 'Ray Reconstruction',
    description:
      'Replaces the game’s denoisers with an AI model, giving cleaner and more stable ray-traced reflections and shadows.',
    impact: { GPU: 2, VRAM: 2 },
    tag: 'Beta',
  },
  raw_reflections: {
    label: 'Raw reflections',
    description:
      'Sharper, fuller reflections, especially on water. Costs some FPS. Needs DLSS with Ray Reconstruction, and both stay on while raw reflections run. If a fault ends them early, most of the FPS cost stays until you restart the game. Restart required.',
    impact: { GPU: 2, VRAM: 1 },
    tag: 'Beta',
  },
  frame_generation: {
    label: 'Frame generation',
    description:
      'Inserts generated frames between rendered ones for smoother motion. It adds some input latency, so turn it on only when the game already runs at 40 FPS or more.',
    impact: { GPU: 1, VRAM: 2, Latency: 2 },
  },
  frame_generator: {
    label: 'Frame generation type',
    description:
      'Which technology generates the frames. DLSS needs an RTX GPU. FSR and XeSS run on most GPUs.',
  },
  fg_camera: {
    label: 'Frame generation camera',
    description: 'Real uses the game camera. Projection ignores camera motion. Synced requires matching GPU data. Restart to apply.',
  },
  rt_ultra: {
    label: 'RT denoiser preset',
    description: 'Enable at startup to change presets live. Auto uses Crisp. Raw disables reflection filtering. Off restores the original values.',
  },
  rr_full_rate: {
    label: 'Opaque reflection rate',
    description: 'Enable at startup. Grid uses full resolution. Full also disables culling. Auto follows Ray Reconstruction. Changes require a renderer reset.',
  },
  rt_gi_ultra: {
    label: 'Ultra ray-traced GI',
    description: 'Request Ultra global illumination on a verified game build. Lower manual levels take priority. Restart to apply.',
  },
  useMfgUnlocker: {
    label: 'Unlock frame generation',
    description:
      'Enables DLSS Frame Generation on RTX 20/30 when DLSS INT8 is off and unlocks 3×/4× Multi Frame Generation on RTX 40. RTX 40 at 2× and all RTX 50 modes work without it.',
  },
  reflex: {
    label: 'NVIDIA Reflex',
    description:
      'Reduces input latency by keeping the CPU from queuing frames ahead of the GPU. Boost also holds GPU clocks high, at the cost of more power.',
    impact: { Latency: 3 },
  },
  antilag2: {
    label: 'AMD Anti-Lag 2',
    description: 'Reduces input latency on AMD cards. Off while frame generation runs.',
    impact: { Latency: 3 },
  },
  frame_warp: {
    label: 'Reflex Frame Warp',
    description:
      'Shifts each frame to your latest mouse movement just before it reaches the screen, so the camera responds faster. The edges of the screen may stretch.',
    impact: { Latency: 3 },
    tag: 'Beta',
  },
  texture_detail: {
    label: 'Texture quality',
    description: 'Lower this if you run out of VRAM. Each step halves texture resolution.',
    impact: { VRAM: 3 },
  },
  dynamic_vram: {
    label: 'Dynamic VRAM',
    description: 'Lowers texture quality for a while when video memory is nearly full. Your own texture quality always wins.',
    impact: { VRAM: 2 },
  },
  texture_bias: { label: 'Texture bias curve', description: 'Adjust mip detail with render scale. Use Sharp without a manual bias. Title keeps the original behavior. Restart required.' },
  texture_sharpness: {
    label: 'Texture sharpness',
    description: 'Sharp keeps fine detail when upscaling. Choose Soft if metal grating or fabric shimmers. Off looks blurrier.',
  },
  anisotropic_filtering: {
    label: '16x anisotropic filtering',
    description: 'Keeps roads, floors and walls sharp when seen at a low angle. Off uses the game’s own, lower levels. After a change, the next start prepares some shaders again.',
  },
  full_reflections: {
    label: 'Full-detail reflections',
    description: 'Reflections in water and glass look sharper. Costs some FPS.',
    impact: { GPU: 2 },
  },
  draw_scale: {
    label: 'Draw distance',
    description:
      'How far away the game draws detailed objects. Lowering it raises the frame rate, most in the city.',
    impact: { CPU: 3, GPU: 2 },
  },
  crowd_density: {
    label: 'Pedestrian density',
    description: 'Fewer pedestrians reduce CPU load in busy areas.',
    impact: { CPU: 2 },
  },
  traffic_density: {
    label: 'Traffic density',
    description: 'Fewer vehicles reduce CPU load in busy areas.',
    impact: { CPU: 2 },
  },
  motion_blur: { label: 'Motion blur', impact: { GPU: 1 } },
  depth_of_field: {
    label: 'Depth of field',
    description: 'Blurs whatever is outside the camera’s focus, mostly in cutscenes.',
    impact: { GPU: 1 },
  },
  vignette: { label: 'Vignette', description: 'Darkens the corners of the screen.' },
  aim_vignette: {
    label: 'Aim and speed vignette',
    description: 'Darkens the corners while you aim or drive fast.',
  },
  dark_edges: {
    label: 'Dark screen edges',
    description: 'Darkens the borders of the image. If the edges look blocky with this off, turn it back on.',
  },
  heat_haze: { label: 'Heat haze', description: 'Shimmer above hot roads and engines.', impact: { GPU: 1 } },
  neural_rendering: {
    label: 'Neural Rendering',
    description: 'AI-enhanced lighting for RTX GPUs. Uses a lot of performance and VRAM.',
    impact: { GPU: 3, VRAM: 3 },
    tag: 'DLSS 5',
  },
  neural_rendering_scale: {
    label: 'Neural Rendering resolution',
    description: 'Lower values raise the frame rate, with softer lighting detail.',
  },
  neural_rendering_passes: { label: 'Neural Rendering passes', impact: { GPU: 3, VRAM: 3 } },
  neural_rendering_style: { label: 'Neural Rendering style' },
  neural_rendering_strength: { label: 'Neural Rendering strength' },
  neural_rendering_detail: { label: 'Neural Rendering detail' },
  neural_rendering_local_tone: { label: 'Neural Rendering local tone' },
  neural_rendering_skin_detail: { label: 'Neural Rendering skin detail' },
  neural_rendering_auto_mask: { label: 'Neural Rendering auto mask' },
  neural_rendering_preset: { label: 'Neural Rendering preset' },
  display_mode: { label: 'Display mode', description: 'Alt+Enter switches between them in game.' },
  gameDisplay: {
    label: 'Game display',
    description: 'If the chosen display is disconnected, the game opens on the primary display.',
  },
  aspectRatio: { label: 'Aspect ratio' },
  resolution: { label: 'Resolution', impact: { GPU: 3, VRAM: 2 } },
  ultrawide: {
    label: 'Ultrawide options (uw-options.ini)',
    description: 'Native display size with FOV/HUD options from uw-options.ini. Applies with Resolution set to Auto.',
  },
  noLetterbox: {
    label: 'Remove letterboxing',
    description: 'Removes the black bars at the top and bottom of cutscenes and the idle camera.',
  },
  vsync: {
    label: 'VSync',
    description: 'Matches frames to the display’s refresh rate to prevent tearing. Adds input latency.',
    impact: { Latency: 2 },
  },
  frame_rate: {
    label: 'Frame rate limit',
    description: 'A steady lower limit feels smoother than an unstable higher frame rate. 120 adds CPU load.',
    impact: { CPU: 2 },
  },
  frame_pacing: {
    label: 'Smooth frame pacing',
    description: 'Keeps frames evenly spaced when the game runs below the frame rate limit. May add a little input delay.',
    impact: { Latency: 1 },
  },
  window_filter: {
    label: 'Picture filter',
    description: 'Sharpens or softens the finished picture. RCAS, CAS, FSR 1 and Dekubi Spatial sharpen it.',
  },
  gamma: { label: 'Gamma', description: 'Adjusts mid-tone brightness in SDR. Higher values look darker.' },
  hdr: { label: 'HDR', description: 'Turn on HDR in Windows display settings first.' },
  hdr_peak_brightness: {
    label: 'Peak brightness',
    description: 'Set to your display’s maximum brightness. Too high clips highlights to white.',
  },
  hdr_paper_white: { label: 'HUD brightness', description: 'Brightness of the HUD, menus and subtitles.' },
  hdr_black_level: {
    label: 'Black level',
    description: 'Lower for deeper blacks. Raise if dark areas lose detail.',
  },
  hdr_brightness: { label: 'Picture brightness', description: 'Overall picture brightness in HDR.' },
  perf_overlay: { label: 'Performance overlay' },
  panel_scale: { label: 'Performance overlay size' },
  panel_position: {
    label: 'Performance overlay position',
    description: 'Choose which corner of the screen shows the performance overlay.',
  },
  menu_scale: {
    label: 'Settings menu size',
    description: 'Resize the settings menu and its text. The menu stays centered.',
  },
  overlay_opacity: {
    label: 'Overlay opacity',
    description: 'Lower values show more of the game behind the performance overlay, settings and notices. Text stays solid.',
  },
  panel_color: {
    label: 'Overlay background',
    description: 'Tint the performance panel without changing the menu or accent color.',
  },
  panel_small_detail: {
    label: 'Simple overlay details',
    description: 'Show frame time and the 1% low in the simple performance overlay.',
  },
  menu_key: { label: 'Settings menu key' },
  first_person_key: { label: 'First-person key' },
  panel_key: { label: 'Performance overlay key' },
  perf_alerts: { label: 'Performance alerts' },
  hidePipelineBanner: {
    label: 'Shader progress bar',
    description: 'Shows progress while the game compiles shaders in the background.',
  },
  enabled: {
    label: 'Keyboard and mouse',
    description: 'Turn this off for controller-only play. After you restart the game, it ignores keyboard and mouse input and leaves the cursor free for other apps.',
  },
  nativeAim: {
    label: 'Raw mouse aim',
    description: 'Aims with direct mouse input, without controller-style acceleration.',
  },
  aimSensitivity: { label: 'Aim sensitivity' },
  sensitivity: {
    label: 'Weapon wheel sensitivity',
    description: 'Camera speed in menus and the weapon wheel, and when raw mouse aim is off.',
  },
  invertY: { label: 'Invert Y axis' },
  menuMouse: { label: 'Mouse cursor in menus', description: 'Click menus and drag the map with the mouse.' },
  stickDragRange: { label: 'Puzzle drag range' },
  wheelInvert: { label: 'Reverse gameplay scrolling' },
  wheelWeaponSwitch: { label: 'Scroll wheel switches weapons' },
  keybinds: { label: 'Key bindings' },
  buttons: { label: 'Controller buttons' },
  prompts: { label: 'Button icons', description: 'Which button icons the game shows.' },
  nativeActions: { label: 'Extra PC keys' },
  autoPadLayout: {
    label: 'Match controller layout',
    description: 'Keeps keyboard keys in step with the controller layout chosen in game.',
  },
  keyboardDriving: {
    label: 'Keyboard vehicle controls',
    description: 'PC-style controls for driving and flying. F5 toggles them in game.',
  },
  vehicleAutoCenter: {
    label: 'Vehicle camera auto-center',
    description:
      'Recenters the vehicle camera after you stop moving the mouse. Console uses the original timing. F8 toggles it in game.',
  },
  sprintMode: {
    label: 'Sprint input',
    description:
      'How the Sprint key is sent to the game. Match your in-game controller layout.',
  },
  dsInput: {
    label: 'PlayStation controller input',
    description: 'Auto works for most controllers. Choose SDL if yours isn’t detected.',
  },
  dsTriggers: {
    label: 'Adaptive triggers',
    description: 'DualSense trigger resistance. Strong matches the PS5 version.',
  },
  dsHaptics: {
    label: 'Haptic feedback',
    description: 'Detailed DualSense vibration. Requires a USB connection.',
  },
  dsLightbar: { label: 'Light bar', description: 'Game changes the color with what happens on screen.' },
  left_stick_sensitivity: {
    label: 'Left stick sensitivity',
    description: 'Below 100% also lowers the top movement speed.',
  },
  left_stick_curve: {
    label: 'Left stick response',
    description: 'Quadratic gives finer control near the center of the stick.',
  },
  right_stick_sensitivity: {
    label: 'Right stick sensitivity',
    description: 'Below 100% also lowers the top turn speed.',
  },
  right_stick_curve: {
    label: 'Right stick response',
    description: 'Quadratic gives finer control near the center of the stick.',
  },
  gameLanguage: { label: 'Game language' },
  skipIntro: { label: 'Skip intro videos' },
  first_person: {
    label: 'First-person view',
    description: 'Plays on foot and in vehicles from first person. F7 switches views in game.',
  },
  first_person_fov: { label: 'First-person field of view' },
  steadierSound: {
    label: 'Steadier sound',
    description: 'Decodes sound up to 150 ms ahead and uses Windows audio scheduling to reduce crackling. Custom settings take priority.',
  },
  variedWeather: {
    label: 'Varied weather',
    description: 'Changes how often weather shifts on build 1.0.2.1. While active, this replaces the dynamic weather fix. Turn both off for the hurricane mission.',
    tag: 'Beta',
  },
  weatherFix: {
    label: 'Dynamic weather fix',
    description: 'Try this if the weather stops changing. Turn it off for the hurricane mission or the mission may stop progressing.',
    tag: 'Beta',
  },
  hdr_auto: { label: 'Windows HDR during play', description: startupHelp },
  menu_fg_pause: { label: 'Pause DLSS FG in menus', description: startupHelp },
  reflex_min_queue: { label: 'Minimum Reflex queue', description: startupHelp },
  shadow_wait: { label: 'Wait for shadow pipelines', description: startupHelp },
  vram_trim: { label: 'Evict idle textures early', description: startupHelp },
  constants_once: { label: 'Reuse constants per list', description: startupHelp },
  dstorage_low_io_prio: { label: 'Low priority texture reads', description: startupHelp },
  dstorage_status_wait: { label: 'Sleep during storage waits', description: startupHelp },
  dstorage_cache_two_hit: { label: 'Cache repeat reads only', description: startupHelp },
  job_futex: { label: 'Sleep idle job workers', description: startupHelp },
  cvv: { label: 'NVIDIA CPU-visible VRAM (experimental)', description: startupHelp },
  gpu_record_pool: { label: 'Double GPU record capacity', description: startupHelp },
  audio_pacer_hires: { label: 'Precise audio timer', description: startupHelp },
  prompt_handbrake: { label: 'Handbrake answers prompts', description: startupHelp },
  exit_game: { label: 'Exit Game in pause menu', description: startupHelp },
  ime_detach: { label: 'Detach IME during play', description: startupHelp },
  audio_51_remap: { label: '5.1 side to rear speakers', description: startupHelp },
  rr_raw_glass_albedo: { label: 'RR glass albedo correction', description: startupHelp },
  rt_paint_bounded: { label: 'Bound RT paint reads', description: startupHelp },
  opt_feed_keep_upload: { label: 'Keep upload buffers', description: startupHelp },
  allocator_trim: { label: 'Trim idle allocators', description: startupHelp },
  xmem_lazy_commit: { label: 'Commit memory on demand', description: startupHelp },
  card_pool: { label: 'Pool small GPU buffers', description: startupHelp },
  kept_again: { label: 'Protect reused textures', description: startupHelp },
  audio_lock: { label: 'Pin audio buffers', description: startupHelp },
  allow_tree_tessellation: { label: 'Allow tree tessellation', description: 'Tree tessellation requires both switches and a restart. Foliage may flicker.' },
  tree_tessellation_enabled: { label: 'Tree tessellation', description: 'Tree tessellation requires both switches and a restart. Foliage may flicker.' },
  trees_above_retail: { label: 'Allow higher tree detail', description: treeHelp },
  thin_light_above_retail: { label: 'Allow higher thin lighting', description: thinHelp },
  tree_distance_fix: { label: 'Correct tree distances', description: startupHelp },
  patch_waits: { label: 'Replace unsupported CPU waits', description: startupHelp },
  commit_give_back: { label: 'Retry after freeing memory', description: startupHelp },
  amd_leave_out: { label: 'AMD explosion crash guard', description: startupHelp },
  fsr_auto_exposure: { label: 'Allow FSR auto exposure', description: startupHelp },
  present_interval: { label: 'Present interval', description: startupHelp },
  dlss_jitter_32: { label: 'Minimum DLSS jitter phases', description: startupHelp },
  dlss_jitter_seq: { label: 'DLSS jitter sequence', description: startupHelp },
  gather_barriers: { label: 'Far lighting barriers', description: startupHelp },
  fsr_pre_exposure: { label: 'FSR pre-exposure', description: startupHelp },
  pipeline_wait_ms: { label: 'Draw wait budget (ms)', description: waitHelp },
  rt_hold_frames: { label: 'Skip initial RT frames', description: rtHelp },
  rt_spare_slabs: { label: 'Spare RT buffers', description: startupHelp },
  card_budget_percent: { label: 'VRAM limit (%)', description: startupHelp },
  kept_mip_ttl_s: { label: 'Idle texture lifetime (s)', description: startupHelp },
  buffer_ahead: { label: 'Prepare buffers early', description: startupHelp },
  tex_upload_bound_mb: { label: 'Texture upload limit (MiB)', description: startupHelp },
  wc_keep: { label: 'Retain upload pages (MiB)', description: startupHelp },
  join_wake: { label: 'Wake workers on join', description: startupHelp },
  audio_device_ms: { label: 'Audio buffer minimum (ms)', description: startupHelp },
  pad_first_person: { label: 'First-person shortcut', description: startupHelp },
  pad_partial_trigger: { label: 'Partial trigger pressure', description: startupHelp },
  f11_screenshot: { label: 'F11 screenshot', description: 'Save a screenshot with F11. The key still dismisses performance alerts.' },
  dark_title: { label: 'Dark title bar', description: 'Auto follows the Windows theme. Off leaves the title bar unchanged.' },
  achievements: { label: 'Offline achievements', description: 'Save progress locally. Initial sync is silent. Restart required.' },
  achievements_position: { label: 'Achievement notice position', description: 'Choose a corner for achievements. Auto uses the usual notice area. Restart required.' },
  achievements_progress: { label: 'Achievement progress', description: 'Show silent notices at 25%, 50% and 75% when achievement notices are enabled. Restart required.' },
  achievements_toasts: { label: 'Achievement notices', description: 'Auto hides unlock notices when an external achievement mod is loaded. On always shows them. Off keeps tracking quietly. Restart required.' },
  achievements_sound: { label: 'Achievement sound', description: 'Play a local unlock chime at the chosen volume when an achievement unlocks. Optional achievement-sound.wav overrides it. Restart required.' },
  achievements_history: { label: 'Offline achievement history', description: 'View local offline achievement progress and custom catalog labels.' },
  shader_toast: { label: 'Shader alerts', description: 'Show shader compilation alerts during play. Startup progress stays visible. Restart required.' },
  stretch: { label: 'Stretch picture', description: 'On fills the window or borderless screen. Off fits the picture in a regular window when supported. Wine fills the borderless screen. Restart required.' },
  independent_output: {
    label: 'Independent output size',
    description: 'Experimental. Keep the chosen output size when the scene and UI use different resolutions. XeSS frame generation keeps the scene size. Restart required.',
  },
  experimental_virtual_hud: {
    label: 'Virtual HUD',
    description: 'Experimental. Choose a resolution. Try Centered at 100% for the standard HUD or Screen edges for a supported wide layout. Restart to resize the whole HUD.',
  },
  hud_placement: {
    label: 'Radar placement',
    description: 'Experimental. Move the radar toward the left edge on wide screens. Requires the standard 4K UI plane.',
  },
  hud_scale: {
    label: 'Radar size',
    description: 'Experimental. Resize the radar from its lower left corner. Requires the standard 4K UI plane.',
  },
  shown_frame_cap: {
    label: 'Shown frame-rate limit',
    description: "Limits the frames on screen, generated ones included. Auto stays just under the screen's refresh rate.",
  },
  background_frame_cap: {
    label: 'Background frame-rate limit',
    description: 'Limits the frame rate while another window is in front, so the PC stays free for other work.',
  },
  exposure: {
    label: 'Exposure (EV)',
    description: 'Makes the picture brighter or darker. 0 leaves it unchanged. The HUD stays the same.',
  },
  sun_shadow_sharpness: {
    label: 'Sun shadow sharpness (%)',
    description: 'Higher values sharpen sun shadows. 100 restores the original softness.',
  },
  rain_fix: {
    label: 'Rain fix override (F10)',
    description: 'The in-game F10 override is active. Reset it to use Rain fix above.',
  },
  rainFix: {
    label: 'Rain fix',
    description:
      'Restores missing rain in free roam. Mission weather is not changed. The F10 menu can change this in game.',
    tag: 'Beta',
  },
  ultimateEdition: { label: 'Ultimate Edition', description: 'Turn on if you own it.' },
  viceCityPack: { label: 'Vice City Pack', description: 'Turn on if you own it.' },
  language: { label: 'Language' },
  uiScale: { label: 'Interface size' },
  theme: { label: 'Theme' },
  autoMinimize: { label: 'While playing', description: 'The launcher comes back when you quit the game.' },
  rememberWindowState: { label: 'Remember window size' },
  playtime: {
    label: 'Total playtime',
    description: 'Counts time in games started here, including menus and pauses.',
  },
  desktopShortcut: {
    label: 'Desktop shortcut',
    description: 'Starts the game directly, without opening the launcher.',
  },
  version: { label: 'Version', description: 'Check for updates, or install an earlier version.' },
  gameDir: { label: 'Game', description: 'The folder with game_scarlett_master.exe.' },
  larpExe: { label: 'Dekubi X core' },
  dataDir: { label: 'Saves and settings' },
  cacheDir: { label: 'Shader cache', description: 'Compiled shaders. Keep it on a fast SSD.' },
  bindings: {
    label: 'Key bindings file',
    description: 'Optional. Leave empty to use the bindings set in Controls.',
  },
  dlssPreset: {
    label: 'DLSS SR preset',
    description: 'Selects the DLSS AI model. Each preset trades sharpness against stability differently.',
  },
  dlssInt8: {
    label: 'DLSS INT8 acceleration',
    description:
      'Runs DLSS faster on RTX 20 and 30 series, and enables DLSS Frame Generation there without the unlocker. Performance gains more speed, with a small loss in image quality.',
    impact: { GPU: 2 },
  },
  upscaler_sharpener: {
    label: 'Sharpening filter',
    description: 'RCAS looks most natural. CAS brings out fine detail. NIS sharpens edges hardest.',
  },
  frame_warp_reach: {
    label: 'Frame Warp reach',
    description: 'The most the camera can shift in one frame. Above 1.9° the screen edges can blur.',
  },
  scaling_mode: { label: 'Render scale', description: 'Render resolution when upscaling is TAAU.' },
  taa: { label: 'Temporal anti-aliasing', description: 'Smooths jagged edges by blending several frames.' },
  motion_blur_scale: { label: 'Motion blur strength' },
  asyncCompute: {
    label: 'Async compute',
    description:
      'Runs some GPU work in parallel for a higher frame rate. Turn off if the graphics driver crashes.',
    impact: { GPU: 2 },
  },
  subrenderWorkers: {
    label: 'Rendering threads',
    description: 'How many CPU threads prepare frames for the GPU.',
    impact: { CPU: 3 },
  },
  prepareMode: {
    label: 'Shader preparation',
    description:
      'How many shaders Dekubi X compiles before the game starts. Full prevents the most stutter. Fast starts sooner but stutters more.',
  },
  lazyPipelines: {
    label: 'Compile shaders on demand',
    description: 'Starts faster, but each new area stutters the first time you see it.',
  },
  gpuCrashDiagnostics: {
    label: 'GPU crash diagnostics',
    description: 'Records extra detail for crash reports. Slightly lowers the frame rate.',
  },
  gpuCrashAuto: {
    label: 'Crash details after a graphics failure',
    description: 'After a graphics failure, the next runs record light crash details. This stops after three clean runs.',
  },
  cardBudget: { label: 'VRAM limit', description: 'VRAM budget cap in MB (minimum 512, e.g. 8192 for 8 GB). Leave blank for Default.' },
  streamBudget: {
    label: 'Texture streaming budget',
    description: 'Caps texture streaming memory in MB (minimum 512, e.g. 4096 for 4 GB). Leave blank for best quality.',
  },
  keptMipsMb: { label: 'Texture cache', description: 'Extra VRAM reserved for textures.' },
  mipBias: {
    label: 'Texture LOD bias',
    description: 'Negative values sharpen distant textures. Too low causes shimmering.',
  },
  dstorageCacheGb: {
    label: 'DirectStorage cache size',
    description: 'Disk space for decompressed game data, which speeds up loading.',
  },
  allowTearing: {
    label: 'Allow tearing',
    description:
      'With VSync off, shows frames as soon as they’re ready for the lowest latency. Needed for G-SYNC and FreeSync.',
  },
  sync_interval: {
    label: 'Sync interval',
    description: 'With VSync on, 2 shows a new frame every second refresh. This only sets the frame rate when the limit is off.',
  },
  directional_shadow_quality: { label: 'Sun shadows' },
  global_illumination_quality: { label: 'Global illumination' },
  water_quality: { label: 'Water' },
  reflection_quality: { label: 'Reflections' },
  mirror_quality: { label: 'Mirrors' },
  particle_quality: { label: 'Particles' },
  tree_quality: { label: 'Trees', description: 'By default, the game caps tree detail, distant stand-ins and light through thin surfaces at its own quality levels.' },
  imposter_quality: { label: 'Imposter quality', description: 'By default, the game caps tree detail, distant stand-ins and light through thin surfaces at its own quality levels.' },
  alpha_transmission: { label: 'Light through thin surfaces', description: 'By default, the game caps tree detail, distant stand-ins and light through thin surfaces at its own quality levels.' },
  grass_lod: { label: 'Grass distance' },
  lod_scale: { label: 'Object distance' },
  tex_lod_scale_global: { label: 'Texture distance' },
  texture_quality: { label: 'Engine texture quality' },
  local_shadow_quality: { label: 'Local light shadows' },
  volumetrics_quality: { label: 'Fog and light shafts' },
  experimental: {
    label: 'Engine overrides',
    description: 'Console engine settings never tested on PC. They can cause rendering errors.',
  },
  mfgUnlocker: { label: 'Frame generation unlocker DLL' },
  shaderReplace: { label: 'Shader replacements folder' },
  driverProfile: {
    label: 'NVIDIA driver profile',
    description:
      'Writes Dekubi X’s recommended shader settings to the NVIDIA driver. Windows asks for administrator approval.',
  },
}
