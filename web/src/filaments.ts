import { ref, shallowRef } from 'vue'
import { t } from './i18n'
import { api, ApiError, close, notify, run, show, writable } from './library'

export const statusLabel = { unopened: 'unopened', in_use: 'in_use', empty: 'spoolEmpty' } as const
export type Status = keyof typeof statusLabel
export interface Spool {
  id: number
  product_id: string
  brand: string
  material: string
  color: string
  code?: string
  image?: string
  status: Status
  price?: number
  measurement?: { grams: number; date: string }
}
interface Inventory {
  revision: string
  spools: Spool[]
}
export const inventory = shallowRef<Inventory>()
export const loadError = ref('')
const path = '/filaments'
let serial = 0

export function sampleUrl(spool?: Pick<Spool, 'id' | 'image'>) {
  return spool?.image ? '/api/v1/filaments/' + spool.id + '/image?v=' + encodeURIComponent(spool.image) : ''
}

export async function loadInventory() {
  const current = ++serial
  try {
    const result = await api<Inventory>(path)
    if (current !== serial) return
    inventory.value = result
    loadError.value = ''
  } catch (e) {
    if (current !== serial) return
    inventory.value = undefined
    loadError.value = e instanceof ApiError ? e.message : t('disconnected')
  }
}

// Pin both the values and the revision while the form is open.
export const spoolDraft = shallowRef<Partial<Spool> & { revision: string }>()
export function editSpool(spool?: Spool, restock = false) {
  if (!inventory.value) return
  const revision = inventory.value.revision
  writable(() => {
    spoolDraft.value =
      restock && spool
        ? { revision, brand: spool.brand, material: spool.material, color: spool.color, code: spool.code }
        : { revision, ...spool }
    show('spool')
  })
}

export async function saveInventory(revision: string, values: object, id?: number, image?: File) {
  try {
    const data = { revision, ...values }
    const form = new FormData()
    if (image) {
      form.append('data', JSON.stringify(data))
      form.append('image', image)
    }
    const result = await api<Inventory>(
      id ? path + '/' + id : path,
      image ? form : data,
      id ? 'PATCH' : 'POST',
    )
    // Ignore polls started before the write completed.
    serial++
    inventory.value = result
    loadError.value = ''
  } catch (e) {
    if (e instanceof ApiError && e.code === 'METADATA_CONFLICT') await loadInventory()
    throw e
  }
}

export function advance(spool: Spool) {
  if (!inventory.value || spool.status === 'empty') return
  const revision = inventory.value.revision
  const { id } = spool
  const status = spool.status === 'unopened' ? 'in_use' : 'empty'
  writable(() =>
    run(async () => {
      await saveInventory(revision, { status }, id)
      notify(t('spoolUpdated', { id, status: t(statusLabel[status]) }))
    }),
  )
}

// Only additions need to match the supplied fields. Existing products keep
// their identity even when all four fields change.
export function productKey({
  brand,
  material,
  color,
  code,
}: Pick<Spool, 'brand' | 'material' | 'color' | 'code'>) {
  return JSON.stringify([brand.toLowerCase(), material.toLowerCase(), color.toLowerCase(), code || ''])
}
export const expanded = ref(new Set<string>())
