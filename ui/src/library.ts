import { computed, onUnmounted, ref, shallowRef } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { AppError, dispatch, mediaUrl, type PickedFile, type PickKind, type UploadKind } from './desktop'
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
  return mediaUrl(type, { number: m.number, path: f.path, kind, plate: String(n), v: f.modified })
}

export function saveAs(m: Model, file: Entry) {
  run(async () => {
    await dispatch<boolean>({ op: 'save_as', number: m.number, path: file.path })
  })
}

export function openSource(url: string) {
  run(async () => {
    await dispatch({ op: 'open_url', url })
  })
}

export function chooseRoot() {
  run(async () => {
    if (await dispatch<boolean>({ op: 'choose_root' })) {
      // Discard any selections, forms and pending polls from the old library.
      location.replace('#library')
      location.reload()
    }
  })
}

// Only the active form receives native file drops. A cancelled picker leaves
// any existing queue and filename edits intact.
export function usePicker(kind: PickKind, choose: (files: PickedFile[]) => void) {
  void dispatch({ op: 'begin_files' }).catch(() => {
    error.value = t('dropUnavailable')
  })
  const listener = listen<PickedFile[]>('files-dropped', ({ payload }) => {
    if (busy.value) return
    error.value = payload.length ? '' : t('invalidDrop')
    if (payload.length) choose(payload)
  }).catch(() => {
    error.value = t('dropUnavailable')
  })
  onUnmounted(() => {
    void listener.then((stop) => stop?.())
    void dispatch({ op: 'release_files' }).catch(console.error)
  })
  return () =>
    run(async () => {
      const files = await dispatch<PickedFile[]>({ op: 'pick_files', kind })
      if (files.length) choose(files)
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
      ? await dispatch<Library>({
          op: 'scan',
          dry_run: scan === 'refresh' && !library.value.indexed,
          rebuild: scan === 'rebuild',
        })
      : await dispatch<Library>({ op: 'models' })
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
    connection.value = e instanceof AppError ? e.message : t('disconnected')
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
    error.value = e instanceof AppError ? e.message : t('interrupted')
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
  if (!library.value.indexed) throw new AppError(t('incomplete'), 'INCOMPLETE')
  const next = pending
  close()
  notify(t('indexed'))
  if (next) window.setTimeout(next, 0)
}

export async function patch(m: Model, changes: Partial<Model>) {
  const result = await dispatch<Model>({
    op: 'update',
    number: m.number,
    patch: { ...changes, revision: m.revision },
  })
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
    await dispatch({ op: action, number: m.number, path, ...slicerOptions(slicer) })
    if (action === 'open') opened(m)
    notify(action === 'open' ? t('opened', { slicer: slicers[slicer] }) : t('revealed'))
    close()
  })
}
