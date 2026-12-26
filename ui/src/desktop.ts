import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { locale, t } from './i18n'
import type { Model, Slicer } from './library'

// Only the native picker and drop handler can issue file IDs. File contents
// stay in Rust, including during multi-GiB copies and video previews.
export interface PickedFile {
  id: string
  name: string
  size: number
}
export type UploadKind = 'assets' | 'originals'
export type PickKind = UploadKind | 'samples'
export type StockChange =
  | { op: 'add_filaments'; data: object; images: string[] }
  | { op: 'update_filament'; id: number | string; data: object; images: string[] }
  | { op: 'delete_filament'; id: number | string; revision: string }
type Request =
  | { op: 'models' | 'filaments' | 'choose_root' | 'begin_files' | 'release_files' }
  | { op: 'scan'; dry_run: boolean; rebuild: boolean }
  | { op: 'update'; number: string; patch: Partial<Model> & { revision: string } }
  | {
      op: 'fork'
      number: string
      request: { source: string; target: string; after: string; slicer?: Slicer }
    }
  | { op: 'file_notes'; number: string; path: string; revision: string; notes: string }
  | {
      op: 'trash'
      number: string
      request: { path: string; revision: string; modified: string; size: number }
    }
  | { op: 'open' | 'reveal'; number: string; path: string; slicer?: Slicer }
  | { op: 'save_as'; number: string; path: string }
  | { op: 'open_url'; url: string }
  | { op: 'agent_preview'; force: boolean }
  | { op: 'agent_init'; force: boolean; revision: string }
  | { op: 'pick_files'; kind: PickKind }
  | { op: 'import'; name: string; url: string; files: string[] }
  | { op: 'upload'; number: string; kind: UploadKind; file: string; name: string }
  | StockChange

export class AppError extends Error {
  constructor(
    message: string,
    public code: string,
    public suggestion?: string,
  ) {
    super(message)
  }
}

export async function dispatch<T>(request: Request): Promise<T> {
  try {
    return await invoke<T>('dispatch', { request, locale: locale.value })
  } catch (cause) {
    const err = cause as Partial<AppError> | null
    throw new AppError(err?.message || t('failed'), err?.code || 'IO_ERROR', err?.suggestion)
  }
}

export function mediaUrl(kind: 'image' | 'video' | 'sample' | 'picked', fields: Record<string, string>) {
  return convertFileSrc(kind, 'forge-media') + '?' + new URLSearchParams(fields)
}

export async function uploadFile(
  number: string,
  kind: UploadKind,
  file: PickedFile,
  name: string,
  progress: (percent: number) => void,
) {
  const stop = await listen<{ id: string; percent: number }>('upload-progress', ({ payload }) => {
    if (payload.id === file.id) progress(payload.percent)
  })
  try {
    await dispatch({ op: 'upload', number, kind, file: file.id, name })
  } finally {
    stop()
  }
}
