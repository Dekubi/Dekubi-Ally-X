import { t } from './i18n'
import { flushSettingWrites, forkDefaultProfile, saveConfig } from './persistence'
import { dlssFgStackState, isNvidiaGpu, settingValue } from './render'
import { state } from './state'
import type { LaunchOptions, Values } from './types'
import { views } from './views'

export type GraphicsPreset = {
  launch: Partial<LaunchOptions>
  settings: Values
}

const profiles = [
  { id: 'max-fps', label: 'Max FPS', mode: 'performance', draw: '50%', density: '40%',
    hint: 'Highest FPS for 8 GB GPUs. Softer image.' },
  { id: 'performance', label: 'Performance', mode: 'balanced', draw: '70%', density: '50%',
    hint: 'Smooth FPS with clean visuals.' },
  { id: 'balanced', label: 'Balanced', mode: 'quality', draw: '80%', density: '75%',
    hint: 'Best mix of sharpness and FPS.' },
  { id: 'quality', label: 'Quality', mode: 'quality', draw: '100%', density: '100%',
    hint: 'Full draw distance, crowds, and sharp upscaling.' },
]

// Detail overrides adapted on 2026-12-17 from recompdev/tequila v0.3.0
// (49973e7, GPL-3.0) and larp-more-better v0.6.3 (GPL-3.0-or-later).
// Only the console selector owns these detail overrides.
const proDetail: Values = {
  bvh_quality: 'ultra',
  rt_directional_shadows: 'low',
  rt_lod_light_shadows: 'on',
  rt_dynamic_shadows: 'on',
  global_illumination_quality: 'high',
  reflection_quality: 'ultra',
  full_reflections: 'on',
  mirror_quality: 'high',
  directional_shadow_quality: 'high',
  local_shadow_quality: 'high',
  shadow_soft_shadows: 'high',
  directional_screen_space_shadow_quality: '2',
  lighting_quality: 'high',
  particle_quality: 'high',
  subsurface_scatter_quality: 'high',
  tessellation: 'high',
  texture_quality: 'high',
  volumetrics_quality: 'high',
  water_quality: 'high',
  async_compute_enabled: 'on',
  damage_models_enabled: 'on',
  decal_quality: 'high',
  decoration_resolution_shift: '0',
  deepsurface_quality: 'high',
  fur_display_quality: 'high',
  hair_gpu_memory_budget: 'high',
  hair_simulation_quality: 'high',
  texture_streaming_quality: 'high',
  max_tex_upgrades_per_frame: '20',
  ped_max_texture_quality: 'ultra',
  ped_prop_max_texture_quality: 'ultra',
  pom_quality: 'high',
  shadow_alpha_shadow_quality: 'high',
  shadow_alpha_tinted_shadows: 'on',
  shadow_grass_shadows: 'high',
  shadow_long_shadows: 'on',
  shadow_particle_shadows: 'on',
  tree_tessellation_enabled: 'off',
  vehicle_max_texture_quality: 'ultra',
  vehicle_hd_count: '2',
  volumetrics_lighting_quality: 'medium',
  volumetrics_raymarch_resolution_unclamped: 'on',
  water_lighting_quality: 'high',
  water_simulation_quality: 'high',
  water_surface_wave_sim_quality: 'high',
  weapon_max_texture_quality: 'high',
  map_msaa: 'on',
  vrs_enabled: 'off',
  timecycle_quality: 'medium',
}

// Larp More Better 0.9.0 HIGH_END_GAME (GPL-3.0-or-later). Our BVH field stops at Ultra.
const highEndChanges: Values = {
  lighting_quality: 'ultra',
  particle_quality: 'ultra',
  subsurface_scatter_quality: 'ultra',
  tessellation: 'ultra',
  texture_quality: 'ultra',
  volumetrics_quality: 'ultra',
  async_compute_enabled: 'off',
  decal_quality: 'ultra',
  fur_display_quality: 'ultra',
  hair_gpu_memory_budget: 'ultra',
  hair_simulation_quality: 'ultra',
  tex_lod_scale_global: '4',
  tex_lod_scale_mat_high: '1',
  tex_lod_scale_mat_med: '2',
  tex_lod_scale_mat_low: '2',
  tex_lod_scale_buildings: '2',
  tex_lod_scale_objects: '2',
  tex_lod_scale_hd: '4',
  tex_lod_scale_orphan_hd: '4',
  tex_lod_scale_lod: '8',
  tex_lod_scale_slod1: '16',
  tex_lod_scale_slod2: '32',
  tex_lod_scale_slod3: '64',
  tex_lod_scale_slod4: '128',
  small_cull_threshold: '4',
  max_tex_upgrades_per_frame: '40',
  texture_streaming_quality: 'ultra',
  pom_quality: 'ultra',
  shadow_grass_shadows: 'ultra',
  ssro_sample_count: '8',
  vehicle_hd_count: '8',
  volumetrics_lighting_quality: 'ultra',
  water_lighting_quality: 'ultra',
  water_simulation_quality: 'ultra',
  water_surface_wave_sim_quality: 'ultra',
  water_tessellation_quality: 'ultra',
  weapon_max_texture_quality: 'ultra',
  timecycle_quality: 'ultra',
  manual_mip_bias: '0',
  mirror_quality: 'ultra',
  directional_shadow_quality: 'ultra',
  local_shadow_quality: 'ultra',
  shadow_soft_shadows: 'ultra',
  directional_screen_space_shadow_quality: '3',
  vehicle_lod_bias: 'default',
}
const highEndDetail: Values = { ...proDetail, ...highEndChanges }

// Previous 0.9.0 Pro values so existing Pro profiles keep generation-specific
// ownership without flagging unchanged settings or clearing manual upgrades.
const legacyProDetail: Values = Object.fromEntries(
  Object.entries({
    ...proDetail,
    reflection_quality: 'high',
    volumetrics_quality: 'medium',
    texture_streaming_quality: 'medium',
    ped_max_texture_quality: 'high',
    ped_prop_max_texture_quality: 'high',
    weapon_max_texture_quality: 'medium',
    vrs_enabled: 'on',
  }).filter(([key]) => key !== 'full_reflections' && key !== 'max_tex_upgrades_per_frame'),
)

function currentProTracked(): boolean {
  return beforePro != null
    && beforePro.profile === state.config.activeProfile
    && beforePro.dataDir === state.config.paths?.dataDir
}

function proDetailScore(detail: Values): number {
  return Object.entries(detail).filter(([key, value]) => settingValue(key) === value).length
}

function activeProDetail(): Values | undefined {
  if (state.config.launch.console !== 'series-x') return undefined
  // Pro is stored as Series X plus overrides, with no separate profile ID.
  // A majority distinguishes a customized Pro from isolated Series X tweaks.
  if (proDetailScore(highEndChanges) > Object.keys(highEndChanges).length / 2) return highEndDetail
  const current = proDetailScore(proDetail)
  if (currentProTracked()) {
    return current > Object.keys(proDetail).length / 2 ? proDetail : undefined
  }
  const legacy = proDetailScore(legacyProDetail)
  if (legacy > current && legacy > Object.keys(legacyProDetail).length / 2) {
    return legacyProDetail
  }
  return current > Object.keys(proDetail).length / 2 ? proDetail : undefined
}

export function activeConsoleProfile() {
  if (state.config.launch.console !== 'series-x') return 'series-s'
  const detail = activeProDetail()
  return detail === highEndDetail ? 'high-end-pc' : detail ? 'ps5-pro' : 'series-x'
}

export function consoleProfileEdit(id: string): GraphicsPreset {
  const pro = id === 'ps5-pro' || id === 'high-end-pc'
  const current = activeProDetail()
  const owned = id === 'high-end-pc' ? highEndDetail : pro ? proDetail : current
  if (!owned) {
    return { launch: { console: id }, settings: {} }
  }
  const nvidia = isNvidiaGpu()
  const dlss = nvidia && ['default', 'dlss'].includes(settingValue('upscaler'))
  const settings: Values = {
    ...owned,
    ray_reconstruction: nvidia ? 'on' : 'default',
    reflex: nvidia ? 'boost' : 'default',
  }
  if (current === highEndDetail && id === 'ps5-pro') {
    for (const [key, value] of Object.entries(highEndChanges)) {
      if (!(key in settings) && settingValue(key) === value) {
        settings[key] = currentProTracked() ? beforePro?.settings[key] ?? 'default' : 'default'
      }
    }
  }
  if (!pro) {
    for (const [key, value] of Object.entries(settings)) {
      if (settingValue(key) !== value) delete settings[key]
      else settings[key] = key === 'reflex' && dlss ? 'on' : 'default'
    }
  }
  return { launch: { console: pro ? 'series-x' : id }, settings }
}

export function presetOverrides() {
  const pins = state.config.linux?.pins
  return (['upscaler', 'upscaler_mode', 'frame_generation'] as const).filter(key => pins?.[key])
}

export function smartFrameGeneration(enabled = true): GraphicsPreset {
  // Keep the saved unlocker preference for the next DLSS launch.
  if (!enabled) return { launch: {}, settings: { frame_generation: 'default' } }
  const multiplier = state.config.linux?.pins.frame_generation ?? '2x'
  const { provider, streamlineReady, mfgReady } = dlssFgStackState(multiplier, 'dlss')
  // Never trade away the player's neural rendering preference in an automatic preset.
  const unlock = provider === 'unlocker' && streamlineReady && mfgReady && settingValue('neural_rendering') !== 'on'
  const dlss = streamlineReady && (provider === 'native' || provider === 'int8' || unlock)
  return {
    launch: { useMfgUnlocker: unlock },
    settings: { frame_generator: dlss ? 'dlss' : 'fsr', frame_generation: '2x' },
  }
}

export function graphicsPresets() {
  const nvidia = isNvidiaGpu()
  const fg = smartFrameGeneration()
  const pins = presetOverrides()
  return profiles.map(profile => {
    const settings: Values = {
      ...fg.settings,
      upscaler: nvidia ? 'dlss' : 'fsr', upscaler_mode: profile.mode,
      texture_detail: profile.id === 'max-fps' ? '1 level down' : 'full',
      draw_scale: profile.draw, lod_scale: 'default',
      crowd_density: profile.density, traffic_density: profile.density,
    }
    for (const key of pins) delete settings[key]
    return { ...profile, launch: fg.launch, settings }
  })
}

// Frame generation is independently adjustable and runtime availability can change.
export function matchesPreset({ settings }: GraphicsPreset): boolean {
  return !state.hardwarePending &&
    Object.entries(settings).every(([key, value]) =>
      key === 'frame_generation' || key === 'frame_generator' || settingValue(key) === value)
}

export function needsMoreVram(id: string): boolean {
  const bytes = state.hardware?.vramBytes
  return (id === 'ps5-pro' || id === 'high-end-pc') && bytes != null && bytes > 0 && bytes < 11.5 * 2 ** 30
}

export function applyPreset({ launch, settings }: GraphicsPreset, label?: string): void {
  if (Object.keys(launch).length) {
    Object.assign(state.config.launch, launch)
    void saveConfig(Object.keys(settings).length ? undefined : label).catch(() => undefined) // saveConfig reports the error.
  }
  void applyPresetSettings(settings, label)
}

export function applyPresetSettings(settings: Values, label?: string): Promise<void> {
  if (!Object.keys(settings).length) return Promise.resolve()
  for (const [key, value] of Object.entries(settings)) {
    state.pendingSettingWrites[key] = value
    if (value === 'default') delete state.values[key]
    else state.values[key] = value
  }
  return flushSettingWrites(label)
}

let historyEntry: { profile: string; dataDir: string; id?: string; undo?: GraphicsPreset } | undefined

export function clearPresetHistory(): void {
  historyEntry = undefined
}

export function presetHistory(currentId?: string) {
  if (currentId && state.settingsLoaded) {
    const { activeProfile: profile, paths: { dataDir } } = state.config
    if (historyEntry?.profile !== profile || historyEntry?.dataDir !== dataDir) {
      historyEntry = { profile, dataDir, id: currentId }
    } else historyEntry.id = currentId
  }
  if (historyEntry?.profile === state.config.activeProfile && historyEntry?.dataDir === state.config.paths.dataDir) {
    return historyEntry
  }
}

// Capture only keys owned by that action, including missing INI overrides.
export function presetUndo(edit: GraphicsPreset): GraphicsPreset {
  const launch = state.config.launch
  return {
    launch: Object.fromEntries(Object.keys(edit.launch).map(key => [key, launch[key as keyof LaunchOptions]])),
    settings: Object.fromEntries(Object.keys(edit.settings).map(key => [key, settingValue(key, 'saved')])),
  }
}

// Keep the original custom mix across tier changes and launcher restarts.
// The immediate Undo action still belongs to the most recent edit.
const sessionMixes = new Map<string, string>()

function mixKey(): string {
  const { activeProfile, paths } = state.config
  return 'dekubi.custom-preset.v1:' + JSON.stringify([paths.dataDir, activeProfile])
}

function rememberCustom(undo: GraphicsPreset): void {
  const key = mixKey()
  const snapshot = JSON.stringify(undo)
  try {
    localStorage.setItem(key, snapshot)
    sessionMixes.delete(key)
  } catch {
    // Storage may be disabled. Keep restoration available during this session.
    sessionMixes.set(key, snapshot)
  }
}

export function customPreset(): GraphicsPreset | undefined {
  const key = mixKey()
  try {
    const saved = JSON.parse(sessionMixes.get(key) ?? localStorage.getItem(key) ?? 'null')
    if (typeof saved?.launch?.useMfgUnlocker !== 'boolean' || !saved.settings) return
    // Only restore keys still owned by a tier, excluding current Linux pins.
    const settings: Values = {}
    for (const name of Object.keys(graphicsPresets()[0].settings)) {
      if (!Object.hasOwn(saved.settings, name) && ['upscaler', 'upscaler_mode', 'frame_generation'].includes(name)) continue
      const value = saved.settings[name]
      if (typeof value !== 'string' || !value || /[\r\n\0]/.test(value)) return
      settings[name] = value
    }
    return { launch: { useMfgUnlocker: saved.launch.useMfgUnlocker }, settings }
  } catch {
    return undefined
  }
}

export function applyWithUndo(edit: GraphicsPreset, label: string, tier?: string): void {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const undo = presetUndo(edit)
  const id = tier ?? presetHistory()?.id ?? graphicsPresets().find(matchesPreset)?.id
  const leavingCustom = tier && !graphicsPresets().some(matchesPreset)
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  if (leavingCustom) rememberCustom(undo)
  historyEntry = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, id, undo }
  applyPreset(edit, label)
  views.refreshSettingsViewPreservingFocus()
}

// The saved values the console row's Pro replaced, given back once when the row leaves Pro.
// Only keys still at their Pro value use them.
let beforePro: { profile: string; dataDir: string; settings: Values } | undefined

export function applyConsoleProfile(id: string): void {
  const enhanced = id === 'ps5-pro' || id === 'high-end-pc'
  if (!enhanced && id !== 'series-s' && id !== 'series-x') return
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const edit = consoleProfileEdit(id)
  const replaced = enhanced ? {
    ...presetUndo(edit).settings,
    ...(currentProTracked() && activeProDetail() ? beforePro?.settings : {}),
  } : undefined
  const { activeProfile, paths: { dataDir } } = state.config
  if (!enhanced && beforePro?.profile === activeProfile && beforePro.dataDir === dataDir) {
    // Only keys still at their Pro value are in the edit; edits made under Pro stay.
    for (const key of Object.keys(edit.settings)) {
      const value = beforePro.settings[key]
      if (value && value !== 'default') edit.settings[key] = value
    }
    // Once: no control returns to Pro after the row leaves it, so later values would be stale.
    beforePro = undefined
  }
  applyWithUndo(edit, t('Console profile'))
  // After the edit, which may have forked the Default profile.
  if (replaced) beforePro = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, settings: replaced }
}

export function applyGraphicsPreset(id: string): void {
  if (id === 'high-end-pc') {
    applyConsoleProfile(id)
    return
  }
  if (id === 'custom') {
    const saved = customPreset()
    if (saved && graphicsPresets().some(matchesPreset)) applyWithUndo(saved, t('Custom'))
    return
  }
  const preset = graphicsPresets().find(item => item.id === id)
  if (preset) applyWithUndo(preset, t(preset.label), id)
}

export function undoGraphicsPreset(): void {
  const entry = presetHistory()
  if (!entry?.undo || state.editingProfile) return
  for (const key of presetOverrides()) delete entry.undo.settings[key]
  applyPreset(entry.undo, t('Undo'))
  entry.undo = undefined
  views.refreshSettingsViewPreservingFocus()
}

export function experimentalOverrides(): string[] {
  // A Pro profile can have extra overrides. Keep its curated detail intact.
  const owned = activeProDetail()
  return [...state.definitions.values()]
    .filter(({ advanced, key }) => advanced && settingValue(key) !== 'default' && settingValue(key) !== owned?.[key])
    .map(def => def.key)
}

export function resetExperimental(): void {
  const settings = Object.fromEntries(experimentalOverrides().map(key => [key, 'default']))
  applyPreset({ launch: {}, settings }, t('Reset'))
  views.refreshSettingsViewPreservingFocus()
}
