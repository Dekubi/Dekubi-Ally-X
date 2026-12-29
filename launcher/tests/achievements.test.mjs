import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'

function load(path, imports) {
  const source = readFileSync(new URL(path, import.meta.url), 'utf8')
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  })
  const exports = {}
  runInNewContext(outputText, { exports, require: name => imports[name] })
  return exports
}

function fixture() {
  const state = { config: { paths: { dataDir: 'A' } } }
  const requests = []
  const host = {}
  const i18n = { t: text => text }
  const ui = load('../src/ui.ts', { './i18n': i18n })
  const view = load('../src/pages/settings/achievements.ts', {
    '../../i18n': i18n, '../../ui': ui, '../../state': { state },
    '../../render': { el: () => host, tx: ui.esc },
    '@tauri-apps/api/core': { invoke(command, { dataDir }) {
      assert.equal(command, 'load_achievements')
      return new Promise(resolve => requests.push({ dataDir, resolve }))
    } },
  })
  return { state, requests, host, view }
}

function snapshot(title) {
  return {
    hasProgressFile: true, unlocked: 0, baseTotal: 54, gamerscore: 0, maxGamerscore: 1000,
    items: [{ title, description: '<script>', tier: 'Gold', percent: 40, gamerscore: 10,
      maxValue: 5, currentValue: 2, masked: false, unlocked: false }],
  }
}

test('achievement history escapes custom metadata, masks secrets and displays counts', async () => {
  const { requests, host, view } = fixture()
  const pending = view.refreshAchievements()
  const data = snapshot('<b>Story</b>')
  data.items.push({ ...data.items[0], title: 'spoiler', masked: true })
  requests[0].resolve(data)
  await pending
  assert.match(host.innerHTML, /&lt;b&gt;Story&lt;\/b&gt;/)
  assert.match(host.innerHTML, /&lt;script&gt;/)
  assert.match(host.innerHTML, /2\/5 · 40%/)
  assert.doesNotMatch(host.innerHTML, /spoiler|<script>/)
})

test('a stale history response cannot cross a data directory change or clear', async () => {
  const { requests, host, view, state } = fixture()
  const old = view.refreshAchievements()
  state.config.paths.dataDir = 'B'
  const current = view.refreshAchievements()
  assert.deepEqual(requests.map(r => r.dataDir), ['A', 'B'])
  requests[1].resolve(snapshot('new label'))
  await current
  requests[0].resolve(snapshot('old label'))
  await old
  assert.match(host.innerHTML, /new label/)
  assert.doesNotMatch(host.innerHTML, /old label/)
  const refresh = view.refreshAchievements(true)
  state.config.paths.dataDir = ''
  await view.refreshAchievements()
  requests[2].resolve(snapshot('stale label'))
  await refresh
  assert.doesNotMatch(host.innerHTML, /stale label|new label|Loading/)
})
