<script setup lang="ts">
import { computed, reactive, ref, watchEffect } from 'vue'
import { ImagePlus, X, Trash2 } from 'lucide-vue-next'
import { t } from './i18n'
import { busy, close, error, notify, run } from './library'
import {
  deleteInventory,
  inventory,
  productKey,
  sampleError,
  sampleUrl,
  saveInventory,
  spoolDraft,
  statusLabel,
} from './filaments'

const draft = spoolDraft.value!
const { revision, mode } = draft
const initial = 'product' in draft ? draft.product : undefined
const spool = draft.mode === 'spool' ? draft.spool : undefined
const product = reactive({
  brand: initial?.brand ?? '',
  material: initial?.material ?? '',
  color: initial?.color ?? '',
  code: initial?.code ?? '',
})
const adding = mode === 'add' || mode === 'restock'
const quantity = ref(1)
const price = ref<number | ''>(spool?.price ?? '')
const status = ref(spool?.status ?? 'unopened')
const grams = ref<number | ''>(spool?.measurement?.grams ?? '')
const today = new Date().toLocaleDateString('sv-SE')
const date = ref(spool?.measurement?.date ?? today)
const stale = computed(() => revision !== inventory.value?.revision)
const fields = {
  brand: 'spoolBrand',
  material: 'spoolMaterial',
  color: 'spoolColor',
  code: 'spoolCode',
} as const
function suggestions(key: keyof typeof fields) {
  return new Set(inventory.value?.products.map((s) => s[key]).filter(Boolean))
}

// An edit always targets the original product. Only a new batch can
// inherit a sample by matching the fields in the form.
const products = inventory.value?.products ?? []
const currentProduct = computed(() => initial ?? products.find((p) => productKey(p) === productKey(product)))
const picker = ref<HTMLInputElement>()
const uploads = ref<File[]>([])
const removed = ref(new Set<number>())
const previews = ref<string[]>([])
watchEffect((cleanup) => {
  const urls = uploads.value.map((file) => URL.createObjectURL(file))
  previews.value = urls
  cleanup(() => urls.forEach((url) => URL.revokeObjectURL(url)))
})
function chooseImages(input: HTMLInputElement) {
  const files = Array.from(input.files ?? [])
  input.value = ''
  if (!files.length) return
  const all = [...uploads.value, ...files]
  error.value = sampleError(all)
  if (!error.value) uploads.value = all
}
function confirmDelete() {
  if (draft.mode !== 'delete' || stale.value) return
  const id = draft.spool?.id ?? draft.product.product_id
  run(async () => {
    await deleteInventory(revision, id)
    close()
    notify(draft.spool ? t('spoolDeleted', { id: draft.spool.id }) : t('filamentDeleted'))
  })
}

function save() {
  if (stale.value || draft.mode === 'delete') return
  const cost = price.value === '' ? null : price.value
  const label = { ...product, code: product.code || null }
  run(async () => {
    if (draft.mode === 'spool') {
      const measurement = grams.value === '' ? null : { grams: grams.value, date: date.value }
      await saveInventory(revision, { status: status.value, price: cost, measurement }, draft.spool.id)
    } else if (draft.mode === 'product') {
      await saveInventory(
        revision,
        { ...label, remove_image_indices: [...removed.value] },
        draft.product.product_id,
        uploads.value,
      )
    } else {
      await saveInventory(
        revision,
        { ...label, quantity: quantity.value, price: cost },
        undefined,
        uploads.value,
      )
    }
    close()
    notify(adding ? t('spoolAdded', { count: quantity.value }) : t('saved'))
  })
}
</script>

<template>
  <form v-if="draft.mode === 'delete'" @submit.prevent="confirmDelete">
    <div class="inset">
      <strong>{{ draft.product.material }} · {{ draft.product.color }}</strong>
      <p>
        {{ draft.product.brand }}<template v-if="draft.product.code"> · {{ draft.product.code }}</template>
      </p>
    </div>
    <p>
      {{
        draft.spool
          ? t(draft.product.spools.length === 1 ? 'deleteLastSpoolNote' : 'deleteSpoolNote', {
              id: draft.spool.id,
            })
          : t('deleteFilamentNote', { count: draft.product.spools.length })
      }}
    </p>
    <p class="dim">{{ t('filamentDeleteHint') }}</p>
    <p v-if="stale" role="alert">{{ t('stockChanged') }}</p>
    <footer class="trash-actions">
      <button type="button" class="outline" :disabled="busy" autofocus @click="close">
        {{ t('cancel') }}
      </button>
      <button type="submit" class="primary" :disabled="busy || stale">
        <Trash2 :size="16" />{{ t('confirmDeleteFilament') }}
      </button>
    </footer>
  </form>
  <form v-else @submit.prevent="save">
    <div v-if="mode === 'restock' && initial" class="inset">
      <strong>{{ initial.material }} · {{ initial.color }}</strong>
      <p>
        {{ initial.brand }}<template v-if="initial.code"> · {{ initial.code }}</template>
      </p>
    </div>
    <div
      v-if="mode === 'add' || mode === 'product'"
      class="scope"
      role="group"
      :aria-label="t('sharedProduct')"
    >
      <p v-if="mode === 'product'" class="dim">{{ t('allProductSpools') }}</p>
      <div class="pair">
        <label v-for="(label, key) in fields" :key>
          {{ t(label) }}
          <input
            v-model.trim="product[key]"
            :list="'spool-' + key"
            maxlength="80"
            :required="key !== 'code'"
            :autocapitalize="key === 'code' ? 'off' : undefined"
            :spellcheck="key === 'code' ? false : undefined"
            :autofocus="key === 'brand'"
          />
          <datalist :id="'spool-' + key">
            <option v-for="value in suggestions(key)" :key="value" :value="value" />
          </datalist>
        </label>
      </div>
      <div class="sample-picker">
        <input
          ref="picker"
          hidden
          multiple
          data-testid="spool-image"
          type="file"
          accept="image/jpeg,image/png,image/webp"
          :aria-label="t('sampleImage')"
          @change="chooseImages($event.target as HTMLInputElement)"
        />
        <div class="row">
          <strong>{{ t('sampleImage') }}</strong>
          <button class="link push" type="button" :disabled="busy" @click="picker?.click()">
            <ImagePlus :size="16" />{{ t('chooseSample') }}
          </button>
          <button v-if="removed.size" class="link" type="button" :disabled="busy" @click="removed.clear()">
            {{ t('resetSample') }}
          </button>
        </div>
        <p class="dim">{{ t('sampleHint') }}</p>
        <p class="dim">{{ t('sampleFormats') }} · {{ t('sampleBatchLimit') }}</p>
        <div class="photos" v-if="currentProduct?.images.length || previews.length">
          <template v-if="currentProduct">
            <template v-for="(path, i) in currentProduct.images" :key="path">
              <div class="sample-preview" v-if="!removed.has(i)">
                <img
                  :src="sampleUrl(currentProduct, i)"
                  :alt="t('viewerPicture', { number: i + 1 })"
                  loading="lazy"
                />
                <button
                  v-if="mode === 'product'"
                  type="button"
                  :disabled="busy"
                  :aria-label="t('removeSample', { number: i + 1 })"
                  @click="removed.add(i)"
                >
                  <X :size="15" />
                </button>
              </div>
            </template>
          </template>
          <div class="sample-preview" v-for="(url, i) in previews" :key="url">
            <img :src="url" :alt="uploads[i].name" />
            <button
              type="button"
              :disabled="busy"
              :aria-label="t('removeUpload', { name: uploads[i].name })"
              @click="uploads.splice(i, 1)"
            >
              <X :size="15" />
            </button>
          </div>
        </div>
      </div>
    </div>
    <div v-if="mode !== 'product'" class="scope">
      <div class="pair">
        <label v-if="spool"
          >{{ t('spoolStatus') }}
          <select v-model="status">
            <option v-for="(label, key) in statusLabel" :key :value="key">{{ t(label) }}</option>
          </select>
        </label>
        <label v-else
          >{{ t('spoolQuantity') }}
          <input type="number" v-model="quantity" min="1" max="100" required />
        </label>
        <label
          >{{ t('spoolPrice') }}
          <input type="number" v-model="price" min="0" step="0.01" inputmode="decimal" />
        </label>
      </div>
      <div v-if="spool" class="inset">
        <strong>{{ t('measurement') }}</strong>
        <div class="pair weighing">
          <label
            >{{ t('netWeight') }}
            <input type="number" v-model="grams" min="0" inputmode="numeric" @input="date = today" />
          </label>
          <label
            >{{ t('weighedOn') }}
            <input type="date" v-model="date" :max="today" :disabled="grams === ''" required />
          </label>
        </div>
        <p>{{ t('measurementHint') }}</p>
      </div>
    </div>
    <p v-if="stale" role="alert">{{ t('stockChanged') }}</p>
    <footer>
      <button type="button" class="outline" :disabled="busy" @click="close">{{ t('cancel') }}</button>
      <button
        type="submit"
        class="primary"
        :disabled="busy || stale || (!spool && (!product.brand || !product.material || !product.color))"
      >
        {{ t(adding ? 'addSpools' : 'dialogSave') }}
      </button>
    </footer>
  </form>
</template>

<style scoped>
.scope {
  display: grid;
  gap: 12px;
  grid-template-columns: minmax(0, 1fr);
}
.scope + .scope {
  border-top: 1px solid var(--line);
  padding-top: 14px;
}
.sample-picker {
  font-size: 13px;
}
.sample-picker input[type='file'] {
  display: none;
}
.sample-picker p {
  line-height: 1.5;
  font-size: 12px;
}
.sample-picker .row {
  margin-bottom: 5px;
  flex-wrap: wrap;
}
.photos {
  display: flex;
  gap: 8px;
  overflow-x: auto;
  margin-top: 10px;
}
.sample-preview {
  position: relative;
  width: 80px;
  height: 80px;
  flex: none;
  background: var(--bg);
  border-radius: 9px;
  overflow: hidden;
}
.sample-preview img {
  width: 100%;
  height: 100%;
}
.sample-preview button {
  position: absolute;
  right: 3px;
  top: 3px;
  background: #18202dcc;
  color: white;
  border-radius: 50%;
  width: 24px;
  height: 24px;
}
.weighing {
  margin-top: 10px;
  align-items: end;
}
@media (max-width: 450px) {
  .weighing {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
