import { controllerGroups, keybindGroups, neuralRenderingFields, settingsTabs } from '../../controls'
import type { Definition, SettingsTab } from '../../types'

export type Section = { id: SettingsTab; label: string; keys: string[] }

export const parents: Partial<Record<SettingsTab, SettingsTab>> = {
  keybinds: 'controls', buttons: 'controls', experimental: 'advanced', version: 'launcher', achievements_history: 'display',
}

export type Group = [string, string[]]
export const groups: Partial<Record<SettingsTab, Group[]>> = {
  graphics: [
    ['Preset', ['preset', 'console']],
    ['Image quality', ['upscaler', 'upscaler_mode', 'upscaler_sharpener', 'upscaler_sharpening', 'ray_reconstruction', 'rr_mode', 'raw_reflections', 'rrPreset', 'dlssPreset']],
    ['Frame generation', ['frame_generation', 'frame_generator', 'fg_camera', 'useMfgUnlocker']],
    ['Input delay', ['reflex', 'antilag2', 'frame_warp']],
    ['Detail', ['texture_detail', 'dynamic_vram', 'texture_sharpness', 'texture_bias', 'anisotropic_filtering', 'full_reflections', 'rt_gi_ultra', 'rt_ultra', 'rr_full_rate', 'draw_scale', 'crowd_density', 'traffic_density']],
    ['Effects', ['motion_blur', 'depth_of_field', 'color_filter', 'vignette', 'aim_vignette', 'dark_edges', 'heat_haze']],
    ['Experimental', neuralRenderingFields],
  ],
  display: [
    ['Screen', ['display_mode', 'gameDisplay', 'aspectRatio', 'resolution', 'ultrawide', 'noLetterbox', 'vsync', 'frame_rate', 'frame_pacing', 'shown_frame_cap', 'background_frame_cap', 'hud_placement', 'hud_scale', 'experimental_virtual_hud', 'independent_output', 'stretch', 'window_filter', 'dark_title']],
    ['Brightness and HDR', ['hdr_auto', 'gamma', 'exposure', 'sun_shadow_sharpness', 'hdr', 'hdr_peak_brightness', 'hdr_paper_white', 'hdr_black_level', 'hdr_brightness', 'hdr_tonemap', 'hdr_game_nits', 'hdr_peak_nits', 'hdr_contrast', 'hdr_highlights', 'hdr_shadows', 'hdr_black_floor', 'hdr_saturation', 'hdr_scene_gain', 'hdr_exposure', 'hdr_highlight_saturation', 'hdr_blowout', 'hdr_hue_correction', 'hdr_grade_strength', 'hdr_vignette']],
    ['Overlays', ['perf_overlay', 'panel_scale', 'panel_position', 'panel_color', 'panel_small_detail', 'overlay_opacity', 'menu_scale', 'panel_key', 'f11_screenshot', 'perf_alerts', 'achievements', 'achievements_toasts', 'achievements_progress', 'achievements_position', 'achievements_sound', 'achievements_history', 'shader_toast', 'menu_key', 'first_person_key', 'hidePipelineBanner']],
  ],
  controls: [
    ['General', ['enabled']],
    ['Mouse', ['nativeAim', 'aimSensitivity', 'sensitivity', 'stickDragRange', 'invertY', 'menuMouse', 'wheelWeaponSwitch', 'wheelInvert']],
    ['Keyboard', ['prompt_handbrake', 'ime_detach', 'keybinds', 'prompts', 'nativeActions', 'aircraftBumperYaw', 'aircraftTenkeyless', 'autoPadLayout', 'keyboardDriving', 'vehicleAutoCenter', 'gasRiseMs', 'sprintMode']],
    ['DualSense', ['controller_connection', 'controller_vibration_strength', 'controller_haptics_boost', 'controller_trigger_strength', 'controller_trigger_aim', 'controller_trigger_shoot', 'controller_trigger_brake', 'controller_trigger_gas', 'controller_trigger_stiffness']],
    ['Sound and light', ['controller_speaker', 'controller_speaker_volume', 'controller_mute_button', 'controller_speaker_phone', 'controller_cop_scanner', 'controller_light_bar', 'controller_light_bar_color', 'controller_light_bar_jason', 'controller_light_bar_lucia', 'controller_wanted_stars']],
    ['Touchpad', ['controller_touchpad', 'controller_touchpad_sensitivity', 'controller_touchpad_invert', 'controller_swipe_up', 'controller_swipe_up_hold', 'controller_swipe_down', 'controller_swipe_down_hold', 'controller_swipe_left', 'controller_swipe_left_hold', 'controller_swipe_right', 'controller_swipe_right_hold']],
    ['Controller', ['pad_first_person', 'pad_partial_trigger', 'buttons', 'dsInput', 'dsTriggers', 'dsTriggerStrength', 'dsHaptics', 'dsLightbar', 'left_stick_sensitivity', 'left_stick_curve', 'right_stick_sensitivity', 'right_stick_curve']],
  ],
  buttons: controllerGroups.map(({ label, keys }): Group => [label, keys]),
  game: [
    ['General', ['gameLanguage', 'skipIntro']],
    ['Camera', ['first_person', 'first_person_fov']],
    ['Fixes', ['audio_lock', 'audio_device_ms', 'audio_pacer_hires', 'exit_game', 'audio_51_remap', 'steadierSound', 'weatherFix', 'variedWeather', 'rainFix', 'rain_fix']],
    ['Owned content', ['ultimateEdition', 'viceCityPack']],
  ],
  launcher: [
    ['Appearance', ['language', 'uiScale', 'theme', 'palette']],
    ['Behavior', ['autoMinimize', 'autoRuntimes', 'rememberWindowState', 'playtime', 'desktopShortcut', 'version']],
    ['Folders', ['gameDir', 'larpExe', 'dataDir', 'cacheDir', 'bindings']],
  ],
  advanced: [
    ['Rendering', ['allow_tree_tessellation', 'trees_above_retail', 'thin_light_above_retail', 'tree_distance_fix', 'amd_leave_out', 'fsr_auto_exposure', 'dlss_jitter_32', 'dlss_jitter_seq', 'gather_barriers', 'fsr_pre_exposure', 'rt_hold_frames', 'rr_raw_glass_albedo', 'rt_paint_bounded', 'dlssInt8', 'frame_warp_reach', 'scaling_mode', 'taa', 'motion_blur_scale', 'motion_blur_limit']],
    ['Performance', ['patch_waits', 'pipeline_wait_ms', 'buffer_ahead', 'join_wake', 'menu_fg_pause', 'reflex_min_queue', 'shadow_wait', 'constants_once', 'job_futex', 'asyncCompute', 'subrenderWorkers', 'prepareMode', 'lazyPipelines', 'gpuCrashDiagnostics', 'gpuCrashAuto']],
    ['Memory', ['largePages', 'opt_feed_keep_upload', 'allocator_trim', 'xmem_lazy_commit', 'card_pool', 'kept_again', 'commit_give_back', 'rt_spare_slabs', 'card_budget_percent', 'kept_mip_ttl_s', 'tex_upload_bound_mb', 'wc_keep', 'vram_trim', 'dstorage_low_io_prio', 'dstorage_status_wait', 'dstorage_cache_two_hit', 'cvv', 'gpu_record_pool', 'cardBudget', 'streamBudget', 'keptMipsMb', 'mipBias', 'dstorageCacheGb']],
    ['Presentation', ['present_interval', 'allowTearing', 'sync_interval']],
    ['Overrides', ['experimental', 'mfgUnlocker', 'shaderReplace', 'driverProfile']],
  ],
}

export function settingsSections(definitions: Iterable<Definition>, overrides: readonly string[] = []): Section[] {
  const sections = settingsTabs.map(tab => {
    const keys = groups[tab.id]!.flatMap(([, keys]) => keys)
    if (tab.id === 'launcher') keys.push(...overrides.map(id => 'runner-' + id))
    return { ...tab, keys }
  })
  return [...sections,
    { id: 'keybinds', label: 'Key bindings', keys: keybindGroups.flatMap(group => group.actions.map(action => action.key)) },
    { id: 'buttons', label: 'Controller buttons', keys: controllerGroups.flatMap(group => group.keys) },
    { id: 'experimental', label: 'Engine overrides', keys: [...definitions].filter(def => def.advanced).map(def => def.key) },
    { id: 'version', label: 'Version', keys: [] },
    { id: 'achievements_history', label: 'Offline achievement history', keys: [] },
  ]
}

// Only When::Start settings must wait for another launch. When::Reset
// settings can also take effect when the game recreates its renderer.
export const startOnly = new Set([
  'opt_feed_keep_upload', 'allocator_trim', 'xmem_lazy_commit', 'card_pool',
  'kept_again', 'audio_lock', 'allow_tree_tessellation', 'trees_above_retail', 'thin_light_above_retail',
  'achievements', 'achievements_toasts', 'achievements_progress', 'achievements_position', 'achievements_sound', 'shader_toast', 'stretch', 'independent_output', 'experimental_virtual_hud', 'tree_distance_fix', 'patch_waits', 'commit_give_back', 'amd_leave_out',
  'fsr_auto_exposure', 'present_interval', 'dlss_jitter_32', 'dlss_jitter_seq',
  'gather_barriers', 'fsr_pre_exposure', 'pipeline_wait_ms', 'rt_hold_frames',
  'rt_spare_slabs', 'card_budget_percent', 'kept_mip_ttl_s', 'buffer_ahead',
  'tex_upload_bound_mb', 'wc_keep', 'join_wake', 'audio_device_ms',
  'pad_first_person', 'pad_partial_trigger',
  'resolution', 'hdr', 'depth_of_field', 'vignette', 'aim_vignette', 'dark_edges',
  'tessellation', 'texture_quality', 'async_compute_enabled',
  'hair_gpu_memory_budget', 'rt_directional_shadows', 'rt_lod_light_shadows',
  'rt_dynamic_shadows', 'transfer_queues_enabled', 'tree_tessellation_enabled',
  'water_tessellation_quality', 'map_msaa', 'vrs_enabled',
  'heat_haze', 'reflection_quality', 'rt_local_shadows', 'enabled', 'prompts', 'texture_sharpness', 'texture_bias',
  'anisotropic_filtering', 'full_reflections', 'raw_reflections',
  'hdr_auto', 'rt_gi_ultra', 'fg_camera', 'menu_fg_pause', 'reflex_min_queue', 'shadow_wait',
  'vram_trim', 'constants_once', 'dstorage_low_io_prio', 'dstorage_status_wait',
  'dstorage_cache_two_hit', 'job_futex', 'cvv', 'gpu_record_pool', 'audio_pacer_hires',
  'prompt_handbrake', 'exit_game', 'ime_detach', 'audio_51_remap',
  'rr_raw_glass_albedo', 'rt_paint_bounded', 'dark_title',
])
