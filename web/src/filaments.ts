import { computed, ref, shallowRef } from 'vue'
import { t } from './i18n'
import { api, ApiError, close, notify, run, show, writable } from './library'

export const statusLabel = { unopened: 'unopened', in_use: 'in_use', empty: 'spoolEmpty' } as const
export type Status = keyof typeof statusLabel
export interface Spool {
  id: number
  status: Status
  price?: number
  measurement?: { grams: number; date: string }
}
export interface Product {
  product_id: string
  brand: string
  material: string
  color: string
  code?: string
  image?: string
  spools: Spool[]
}
interface Inventory {
  revision: string
  products: Product[]
}
export const inventory = shallowRef<Inventory>()
export const loadError = ref('')
const path = '/filaments'
let serial = 0

export function sampleUrl(product?: Product) {
  return product?.image
    ? '/api/v1/filaments/' +
        encodeURIComponent(product.product_id) +
        '/image?v=' +
        encodeURIComponent(product.image)
    : ''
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
type Draft =
  | { mode: 'add' }
  | { mode: 'restock' | 'product'; product: Product }
  | { mode: 'spool'; spool: Spool }
export const spoolDraft = shallowRef<Draft & { revision: string }>()
export const stockTitle = computed(() => {
  const draft = spoolDraft.value
  switch (draft?.mode) {
    case 'spool':
      return t('editSpool', { id: draft.spool.id })
    case 'product':
      return t('editProduct')
    case 'restock':
      return t('restock')
    default:
      return t('addSpools')
  }
})

export function stockForm(draft: Draft) {
  if (!inventory.value) return
  const revision = inventory.value.revision
  writable(() => {
    spoolDraft.value = { ...draft, revision }
    show('spool')
  })
}

export async function saveInventory(revision: string, values: object, id?: number | string, image?: File) {
  try {
    const data = { revision, ...values }
    const form = new FormData()
    if (image) {
      form.append('data', JSON.stringify(data))
      form.append('image', image)
    }
    const result = await api<Inventory>(
      id ? path + '/' + encodeURIComponent(id) : path,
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
}: Pick<Product, 'brand' | 'material' | 'color' | 'code'>) {
  return JSON.stringify([brand.toLowerCase(), material.toLowerCase(), color.toLowerCase(), code || ''])
}
