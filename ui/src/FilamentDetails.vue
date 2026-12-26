<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { Image, PencilLine, Trash2, X } from 'lucide-vue-next'
import { t } from './i18n'
import { busy } from './library'
import { sampleUrl, statusLabel, stockForm, type Product } from './filaments'
import ImageGallery from './ImageGallery.vue'

const props = defineProps<{ product: Product }>()
const emit = defineEmits<{ close: [] }>()
const dialog = ref<HTMLDialogElement>()
const shots = computed(() =>
  props.product.images.map((_, i) => ({
    url: sampleUrl(props.product, i),
    label: t('viewerPicture', { number: i + 1 }),
  })),
)
function act(mode: 'product' | 'delete') {
  emit('close')
  stockForm({ mode, product: props.product })
}
onMounted(() => dialog.value?.showModal())
</script>

<template>
  <dialog
    ref="dialog"
    :class="{ wide: shots.length }"
    aria-labelledby="filament-title"
    @close="emit('close')"
    @click.self="dialog?.close()"
  >
    <div class="dialog-inner">
      <div class="dialog-title">
        <h2 id="filament-title">{{ t('filamentDetails') }}</h2>
        <button type="button" class="icon push" :aria-label="t('close')" @click="dialog?.close()">
          <X />
        </button>
      </div>
      <div class="overview" :class="{ illustrated: shots.length }">
        <ImageGallery v-if="shots.length" :shots />
        <div v-else class="no-samples">
          <Image :size="24" aria-hidden="true" />
          <div>
            <strong>{{ t('noSamples') }}</strong>
            <p class="dim">{{ t('addSamplesHint') }}</p>
          </div>
        </div>
        <div class="specs">
          <dl>
            <dt>{{ t('spoolBrand') }}</dt>
            <dd>{{ product.brand }}</dd>
            <dt>{{ t('spoolMaterial') }}</dt>
            <dd>{{ product.material }}</dd>
            <dt>{{ t('spoolColor') }}</dt>
            <dd>{{ product.color }}</dd>
            <dt>{{ t('filamentCode') }}</dt>
            <dd>
              <bdi>{{ product.code || '—' }}</bdi>
            </dd>
          </dl>
          <dl class="stock">
            <template v-for="(label, status) in statusLabel" :key="status">
              <dt>{{ t(label) }}</dt>
              <dd>{{ product.spools.filter((s) => s.status === status).length }}</dd>
            </template>
          </dl>
        </div>
      </div>
      <footer>
        <button class="plain remove" :disabled="busy" @click="act('delete')">
          <Trash2 :size="16" />{{ t('deleteFilament') }}
        </button>
        <button class="outline" :disabled="busy" @click="act('product')">
          <PencilLine :size="16" />{{ t('editProduct') }}
        </button>
      </footer>
    </div>
  </dialog>
</template>

<style scoped>
.overview {
  display: grid;
  gap: 24px;
  grid-template-columns: minmax(0, 1fr);
}
.illustrated {
  grid-template-columns: minmax(0, 1.65fr) minmax(230px, 1fr);
}
.no-samples {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 14px 16px;
  background: var(--bg);
  border-radius: 10px;
}
.no-samples svg {
  color: var(--soft);
  flex: none;
}
.no-samples p {
  margin-top: 3px;
}
.overview :deep(.stage > img) {
  height: min(42dvh, 380px);
}
.specs dl {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 14px;
}
dt {
  color: var(--soft);
}
dd {
  text-align: right;
  font-weight: 550;
}
.specs .stock {
  border-top: 1px solid var(--line);
  margin-top: 20px;
  padding-top: 20px;
  font-variant-numeric: tabular-nums;
}
.remove {
  margin-right: auto;
  color: #b6342b;
}
@media (max-width: 680px) {
  .illustrated {
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
  }
  .specs dl {
    gap: 7px;
  }
  .specs .stock {
    margin-top: 12px;
    padding-top: 12px;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    text-align: center;
    gap: 2px;
    font-size: 12px;
  }
  .stock dd {
    grid-row: 2;
    text-align: center;
    font-size: 14px;
  }
  .overview :deep(.stage > img) {
    height: min(29dvh, 260px);
  }
}
</style>
