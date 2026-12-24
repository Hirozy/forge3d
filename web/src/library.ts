import { computed, ref, shallowRef } from 'vue'

export type Group = 'original' | 'working' | 'other' | 'image' | 'video'
export interface Entry {
  path: string
  group: Group
  size: number
  modified: string
  plates?: number[]
  title?: string
  author?: string
  has_cover?: boolean
  pictures?: number
  forked_from?: string
  warning?: string
}
export interface Model {
  id: string
  number: string
  dir: string
  name: string
  author: string
  url: string
  category: string
  tags: string[]
  favorite: boolean
  notes: string
  cover: string
  preferred: string
  files: Entry[]
  revision: string
  warnings?: string[]
  read_only?: boolean
}
interface Library {
  root: string
  indexed: boolean
  models: Model[]
  warnings?: string[]
}

export const project = (file: Entry) => !['image', 'video'].includes(file.group)
export const base = (path: string) => path.split('/').pop()!
export const stem = (name: string) => base(name).replace(/\.3mf$/i, '')
export const count = (m: Model, group: Group) => m.files.filter((f) => f.group === group).length
export const latest = (m: Model) => Math.max(0, ...m.files.filter(project).map((f) => Date.parse(f.modified)))
export const endpoint = (m: Model) => '/models/' + encodeURIComponent(m.number)
export const size = (bytes: number) =>
  bytes >= 1048576 ? (bytes / 1048576).toFixed(2) + ' MB' : Math.ceil(bytes / 1024) + ' KB'
const formatter = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
})
export const date = (iso: string) => formatter.format(new Date(iso))
export function source(url: string) {
  try {
    const u = new URL(url)
    if (['https:', 'http:'].includes(u.protocol)) return u.hostname.replace(/^www\./, '')
  } catch {}
  return ''
}
export function cover(m: Model) {
  return (
    m.files.find((f) => f.path === m.cover && f.group !== 'video') ??
    m.files.find((f) => f.group === 'original' && f.has_cover) ??
    m.files.find((f) => f.has_cover) ??
    m.files.find((f) => f.plates?.length)
  )
}
export function media(m: Model, f?: Entry, kind = 'cover', n = 0) {
  if (!f) return ''
  const type = f.group === 'video' ? 'video' : 'image'
  if (f.group === 'image') kind = 'asset'
  const args = new URLSearchParams({ path: f.path, kind, plate: String(n), v: f.modified })
  return '/api/v1' + endpoint(m) + '/' + type + '?' + args
}

export class ApiError extends Error {
  constructor(
    message: string,
    public code: string,
    public suggestion?: string,
  ) {
    super(message)
  }
}
export async function api<T>(path: string, data?: object, method = data ? 'POST' : 'GET'): Promise<T> {
  const form = data instanceof FormData
  const resp = await fetch('/api/v1' + path, {
    method,
    headers: { 'X-Forge3D': '1', ...(!data || form ? {} : { 'Content-Type': 'application/json' }) },
    body: form ? data : JSON.stringify(data),
  })
  const result = await resp.json()
  if (!resp.ok) throw new ApiError(result.message || '操作失败', result.code, result.suggestion)
  return result as T
}

export const library = shallowRef<Library>({ root: '', indexed: false, models: [] })
export const connection = ref('')
export const busy = ref(false)
export const error = ref('')
export const toast = ref('')
export const projectCount = computed(() =>
  library.value.models.reduce((n, m) => n + m.files.filter(project).length, 0),
)
let toastTimer = 0
export function notify(message: string) {
  toast.value = message
  clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => (toast.value = ''), 3400)
}
let serial = 0
export async function refresh(scan?: 'build' | 'rebuild' | 'refresh') {
  const current = ++serial
  try {
    const l = scan
      ? await api<Library>('/scan', {
          dry_run: scan === 'refresh' && !library.value.indexed,
          rebuild: scan === 'rebuild',
        })
      : await api<Library>('/models')
    if (current !== serial) return
    connection.value = ''
    library.value = l
    if (panel.value === 'view' && subject.value && file.value) {
      const selected = l.models.find((m) => m.dir === subject.value?.dir)
      const updated = selected?.files.find((item) => item.path === file.value?.path)
      if (!selected || !updated) {
        close()
        notify('文件已移走，请重新选择')
      } else if (updated.modified !== file.value.modified && !updated.warning) {
        subject.value = selected
        file.value = updated
      }
    }
  } catch (e) {
    if (current !== serial) return
    connection.value = e instanceof ApiError ? e.message : '无法连接 Forge3D，请检查本机服务是否正在运行。'
    if (scan) throw e
  }
}
export async function run(work: () => Promise<void>) {
  if (busy.value) return
  error.value = ''
  busy.value = true
  try {
    await work()
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : '操作未完成，请检查连接并刷新确认。'
  } finally {
    busy.value = false
  }
}

export type Panel =
  | 'index'
  | 'settings'
  | 'org'
  | 'edit'
  | 'import'
  | 'fork'
  | 'created'
  | 'view'
  | 'info'
  | ''
export const panel = ref<Panel>('')
export const subject = shallowRef<Model>()
export const file = shallowRef<Entry>()
export const album = ref(false)
let pending: (() => void) | undefined
export function close() {
  panel.value = ''
  error.value = ''
  pending = undefined
}
export function show(p: Panel, m?: Model, f?: Entry, pictures = false) {
  error.value = ''
  subject.value = m
  file.value = f
  album.value = pictures
  panel.value = p
}
export function writable(fn: () => void, m?: Model) {
  if (m?.read_only) {
    notify('请先处理模型信息中的错误或编号冲突')
    return
  }
  if (library.value.indexed) {
    fn()
    return
  }
  pending = fn
  show('index')
}
export async function buildIndex() {
  await refresh('build')
  if (!library.value.indexed) throw new ApiError('扫描不完整，请检查模型库中的警告。', 'INCOMPLETE')
  const next = pending
  close()
  notify('已建立模型库索引')
  if (next) window.setTimeout(next, 0)
}

export async function patch(m: Model, changes: Partial<Model>) {
  const result = await api<Model>(endpoint(m), { revision: m.revision, ...changes }, 'PATCH')
  close()
  await refresh()
  notify(result.warnings?.join(' · ') || '已保存')
}
export function favorite(m: Model) {
  writable(() => run(() => patch(m, { favorite: !m.favorite })), m)
}
export function preferred(m: Model) {
  return m.files.find((f) => f.path === m.preferred && f.group === 'working')
}
export function recall(key: string, fallback = '') {
  try {
    return localStorage.getItem('forge3d.' + key) ?? fallback
  } catch {
    return fallback
  }
}
export function remember(key: string, value: string) {
  try {
    localStorage.setItem('forge3d.' + key, value)
  } catch {}
}
const recentKey = () => 'recent.' + library.value.root
export const recent = ref<string[]>([])
export function loadRecent() {
  try {
    const list = JSON.parse(recall(recentKey(), '[]'))
    if (Array.isArray(list)) recent.value = list.filter((n) => typeof n === 'string')
  } catch {}
}
export function opened(m: Model) {
  recent.value = [m.number, ...recent.value.filter((n) => n !== m.number)].slice(0, 100)
  remember(recentKey(), JSON.stringify(recent.value))
}
export function launch(m: Model, action: 'open' | 'reveal', path = '') {
  run(async () => {
    await api(endpoint(m) + '/' + action, { path })
    if (action === 'open') opened(m)
    notify(action === 'open' ? '已交给 Bambu Studio 打开' : '已在 Finder 中显示')
    close()
  })
}
