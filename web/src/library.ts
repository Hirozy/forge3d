import { computed, ref, shallowRef } from 'vue'
import { locale, t } from './i18n'
import { recall, remember } from './preferences'

export type Group = 'original' | 'working' | 'other' | 'image' | 'video' | 'asset'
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
  notes?: string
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

export const project = (file: Entry) => ['original', 'working', 'other'].includes(file.group)
export const coverCandidate = (file: Entry) => file.group === 'image' || project(file)
export const base = (path: string) => path.split('/').pop()!
export const stem = (name: string) => base(name).replace(/\.3mf$/i, '')
export const count = (m: Model, group: Group) => m.files.filter((f) => f.group === group).length
export const latest = (m: Model) => Math.max(0, ...m.files.filter(project).map((f) => Date.parse(f.modified)))
export const endpoint = (m: Model) => '/models/' + encodeURIComponent(m.number)
export const download = (m: Model, f: Entry) =>
  '/api/v1' + endpoint(m) + '/download?' + new URLSearchParams({ path: f.path })
export function size(bytes: number) {
  if (bytes >= 2 ** 30) return (bytes / 2 ** 30).toFixed(2) + ' GiB'
  return bytes >= 1048576 ? (bytes / 1048576).toFixed(2) + ' MB' : Math.ceil(bytes / 1024) + ' KB'
}
const formatter = computed(
  () =>
    new Intl.DateTimeFormat(locale.value, {
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      hour12: false,
    }),
)
export const date = (iso: string) => formatter.value.format(new Date(iso))
export function source(url: string) {
  try {
    const u = new URL(url)
    if (['https:', 'http:'].includes(u.protocol)) return u.hostname.replace(/^www\./, '')
  } catch {}
  return ''
}
export function cover(m: Model) {
  return (
    m.files.find((f) => f.path === m.cover && coverCandidate(f)) ??
    m.files.find((f) => f.group === 'original' && f.has_cover) ??
    m.files.find((f) => project(f) && f.has_cover) ??
    m.files.find((f) => project(f) && f.plates?.length)
  )
}
export function media(m: Model, f?: Entry, kind = 'cover', n = 0) {
  if (!f || f.group === 'asset') return ''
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
const apiHeaders = () => ({ 'X-Forge3D': '1', 'Accept-Language': locale.value })
const responseError = (result?: { message?: string; code?: string; suggestion?: string }) =>
  new ApiError(result?.message || t('failed'), result?.code || 'IO_ERROR', result?.suggestion)

export async function api<T>(path: string, data?: object, method = data ? 'POST' : 'GET'): Promise<T> {
  const form = data instanceof FormData
  const resp = await fetch('/api/v1' + path, {
    method,
    headers: {
      ...apiHeaders(),
      ...(!data || form ? {} : { 'Content-Type': 'application/json' }),
    },
    body: form ? data : JSON.stringify(data),
  })
  const result = await resp.json()
  if (!resp.ok) throw responseError(result)
  return result as T
}

export type UploadKind = 'assets' | 'originals'

// XMLHttpRequest exposes upload progress for large files without buffering
// the file in JS. A completed transfer still needs the server's confirmation.
export function uploadFile(
  m: Model,
  kind: UploadKind,
  file: File,
  name: string,
  progress: (percent: number) => void,
): Promise<Model> {
  return new Promise((resolve, reject) => {
    const req = new XMLHttpRequest()
    req.open('POST', '/api/v1' + endpoint(m) + '/' + kind)
    req.responseType = 'json'
    for (const [key, value] of Object.entries(apiHeaders())) req.setRequestHeader(key, value)
    req.upload.onprogress = (event) => {
      if (event.lengthComputable && event.total) progress(Math.floor((event.loaded / event.total) * 100))
    }
    req.onload = () => {
      if (req.status >= 200 && req.status < 300 && req.response) resolve(req.response)
      else reject(responseError(req.response))
    }
    req.onerror = req.onabort = req.ontimeout = () => reject(new ApiError(t('interrupted'), 'IO_ERROR'))
    const data = new FormData()
    data.append('file', file, name)
    req.send(data)
  })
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
        notify(t('moved'))
      } else if (updated.modified !== file.value.modified && !updated.warning) {
        subject.value = selected
        file.value = updated
      }
    }
  } catch (e) {
    if (current !== serial) return
    connection.value = e instanceof ApiError ? e.message : t('disconnected')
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
    error.value = e instanceof ApiError ? e.message : t('interrupted')
  } finally {
    busy.value = false
  }
}

export type Panel =
  | 'index'
  | 'settings'
  | 'agent'
  | 'spool'
  | 'edit'
  | 'import'
  | UploadKind
  | 'fork'
  | 'created'
  | 'view'
  | 'info'
  | 'file-notes'
  | 'trash'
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
    notify(t('readOnly'))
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
  if (!library.value.indexed) throw new ApiError(t('incomplete'), 'INCOMPLETE')
  const next = pending
  close()
  notify(t('indexed'))
  if (next) window.setTimeout(next, 0)
}

export async function patch(m: Model, changes: Partial<Model>) {
  const result = await api<Model>(endpoint(m), { revision: m.revision, ...changes }, 'PATCH')
  close()
  await refresh()
  notify(result.warnings?.join(' · ') || t('saved'))
}
export function favorite(m: Model) {
  writable(() => run(() => patch(m, { favorite: !m.favorite })), m)
}
export function preferred(m: Model) {
  return m.files.find((f) => f.path === m.preferred && f.group === 'working')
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
export const slicers = { bambu: 'Bambu Studio', orca: 'OrcaSlicer' } as const
export type Slicer = keyof typeof slicers
export const slicerOptions = (slicer: Slicer) => (slicer === 'orca' ? { slicer } : {})

export function launch(m: Model, action: 'open' | 'reveal', path = '', slicer: Slicer = 'bambu') {
  run(async () => {
    await api(endpoint(m) + '/' + action, action === 'open' ? { path, ...slicerOptions(slicer) } : { path })
    if (action === 'open') opened(m)
    notify(action === 'open' ? t('opened', { slicer: slicers[slicer] }) : t('revealed'))
    close()
  })
}
