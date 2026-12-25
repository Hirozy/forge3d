<script setup lang="ts">
import { computed, reactive, ref, watchEffect } from 'vue'
import { ImagePlus } from 'lucide-vue-next'
import { t } from './i18n'
import { busy, close, error, notify, run } from './library'
import {
  expanded,
  inventory,
  productKey,
  sampleUrl,
  saveInventory,
  spoolDraft,
  statusLabel,
} from './filaments'

const { id, revision, ...initial } = spoolDraft.value!
const product = reactive({
  brand: initial.brand ?? '',
  material: initial.material ?? '',
  color: initial.color ?? '',
  code: initial.code ?? '',
})
const quantity = ref(1)
const price = ref<number | ''>(initial.price ?? '')
const status = ref(initial.status ?? 'unopened')
const grams = ref<number | ''>(initial.measurement?.grams ?? '')
const today = new Date().toLocaleDateString('sv-SE')
const date = ref(initial.measurement?.date ?? today)
const stale = computed(() => revision !== inventory.value?.revision)
const fields = {
  brand: 'spoolBrand',
  material: 'spoolMaterial',
  color: 'spoolColor',
  code: 'spoolCode',
} as const
function suggestions(key: keyof typeof fields) {
  return new Set(inventory.value?.spools.map((s) => s[key]).filter(Boolean))
}

// An edit always targets the original product. Only a new batch can
// inherit a sample by matching the fields in the form.
const spools = inventory.value?.spools ?? []
const key = computed(() => productKey(product))
const currentSample = computed(() =>
  id ? sampleUrl({ id, image: initial.image }) : sampleUrl(spools.find((s) => productKey(s) === key.value)),
)
const picker = ref<HTMLInputElement>()
const upload = ref<File>()
const removing = ref(false)
const preview = ref('')
watchEffect((cleanup) => {
  const url = upload.value && URL.createObjectURL(upload.value)
  if (url) cleanup(() => URL.revokeObjectURL(url))
  preview.value = url || (removing.value ? '' : currentSample.value)
})
function chooseImage(input: HTMLInputElement) {
  const file = input.files?.[0]
  if (!file) return
  input.value = ''
  if (file.size === 0 || file.size > 16 << 20 || !/\.(jpe?g|png|webp)$/i.test(file.name)) {
    error.value = t('sampleFormats')
    return
  }
  error.value = ''
  removing.value = false
  upload.value = file
}
function resetImage() {
  error.value = ''
  removing.value = !upload.value && !removing.value
  upload.value = undefined
}

function save() {
  if (stale.value) return
  const measurement = grams.value === '' ? null : { grams: grams.value, date: date.value }
  const changes = id
    ? { status: status.value, measurement, remove_image: removing.value || undefined }
    : { quantity: quantity.value }
  run(async () => {
    await saveInventory(
      revision,
      { ...product, code: product.code || null, ...changes, price: price.value === '' ? null : price.value },
      id,
      upload.value,
    )
    const productId = inventory.value?.spools.find((s) =>
      id ? s.id === id : productKey(s) === key.value,
    )?.product_id
    if (productId) expanded.value.add(productId)
    close()
    notify(id ? t('saved') : t('spoolAdded', { count: quantity.value }))
  })
}
</script>

<template>
  <form @submit.prevent="save">
    <div class="scope" role="group" :aria-label="t('sharedProduct')">
      <div v-if="id">
        <strong>{{ t('sharedProduct') }}</strong>
        <p class="dim">{{ t('allProductSpools') }}</p>
      </div>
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
          data-testid="spool-image"
          type="file"
          accept="image/jpeg,image/png,image/webp"
          :aria-label="t('sampleImage')"
          @change="chooseImage($event.target as HTMLInputElement)"
        />
        <button
          type="button"
          class="sample-preview"
          :aria-label="t('sampleImage')"
          :disabled="busy"
          @click="picker?.click()"
        >
          <img v-if="preview" :src="preview" :alt="t('sampleImage')" />
          <ImagePlus v-else :size="23" />
        </button>
        <div>
          <strong>{{ t('sampleImage') }}</strong>
          <p v-if="!id" class="dim">{{ t('sampleHint') }}</p>
          <p class="dim">{{ t('sampleFormats') }}</p>
          <div class="row">
            <button class="link" type="button" :disabled="busy" @click="picker?.click()">
              {{ t(preview ? 'replaceSample' : 'chooseSample') }}
            </button>
            <button
              v-if="upload || (id && currentSample)"
              class="link"
              type="button"
              :disabled="busy"
              @click="resetImage"
            >
              {{ t(upload || removing ? 'resetSample' : 'removeSample') }}
            </button>
          </div>
        </div>
      </div>
    </div>
    <div class="scope" role="group" :aria-label="id ? t('oneSpool', { id }) : t('addSpools')">
      <strong v-if="id">{{ t('oneSpool', { id }) }}</strong>
      <div class="pair">
        <label v-if="id"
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
      <div v-if="id" class="inset">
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
        :disabled="busy || stale || !product.brand || !product.material || !product.color"
      >
        {{ t(id ? 'dialogSave' : 'addSpools') }}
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
  display: flex;
  align-items: center;
  gap: 14px;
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
  margin-top: 4px;
  flex-wrap: wrap;
  row-gap: 2px;
}
.sample-preview {
  width: 76px;
  height: 76px;
  flex: none;
  color: var(--soft);
  border: 1px dashed #c8cdd7;
  background: var(--bg);
  border-radius: 9px;
  overflow: hidden;
}
.sample-preview img {
  width: 100%;
  height: 100%;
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
