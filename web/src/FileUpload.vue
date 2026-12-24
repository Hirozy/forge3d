<script setup lang="ts">
import { computed, ref } from 'vue'
import { CheckCircle2, UploadCloud, X } from 'lucide-vue-next'
import { t } from './i18n'
import {
  ApiError,
  busy,
  close,
  notify,
  refresh,
  run,
  size,
  uploadFile,
  type Model,
  type UploadKind,
} from './library'

const props = defineProps<{ model: Model; kind: UploadKind }>()
const originals = props.kind === 'originals'
const limit = originals ? 1 : 4
const formats = originals
  ? ['3mf']
  : [
      'jpg',
      'jpeg',
      'png',
      'gif',
      'webp',
      'bmp',
      'mp4',
      'mov',
      'm4v',
      'webm',
      'avi',
      'mkv',
      'heic',
      'heif',
      'pdf',
      'txt',
      'md',
      'zip',
      'stl',
      'step',
      'stp',
      'obj',
      'dxf',
      'iges',
      'igs',
      'ply',
      'f3d',
      'scad',
      'gcode',
    ]
const accept = formats.map((ext) => '.' + ext).join(',')
interface PendingFile {
  file: File
  invalid: string
  failed: string
  rename?: string
}
const suffix = (file: File) => file.name.slice(file.name.lastIndexOf('.'))
const queue = ref<PendingFile[]>([])
const ready = computed(() => queue.value.filter((item) => !item.invalid))
const submitLabel = computed(() => {
  if (busy.value) return t('assetBusy')
  if (ready.value.some((item) => item.failed)) return t('retry')
  return t(originals ? 'originalAdd' : 'assetUpload')
})
const uploaded = ref(0)
const success = computed(() => t(originals ? 'originalsAdded' : 'assetsAdded', { count: uploaded.value }))
const active = ref('')
const progress = ref(0)

function validate(file: File) {
  const dot = file.name.lastIndexOf('.')
  if (dot < 1 || !formats.includes(file.name.slice(dot + 1).toLowerCase()))
    return t(originals ? 'originalUnsupported' : 'assetUnsupported')
  if (!file.size) return t('assetEmpty')
  if (file.size > limit * 2 ** 30) return t('uploadTooLarge', { limit })
  return ''
}
function choose(files?: FileList | null) {
  if (busy.value || !files?.length) return
  uploaded.value = 0
  queue.value = Array.from(files, (file) => ({ file, invalid: validate(file), failed: '' }))
}
function pick(event: Event) {
  const input = event.target as HTMLInputElement
  choose(input.files)
  input.value = ''
}

function submit() {
  run(async () => {
    const before = uploaded.value
    // Remove only confirmed uploads. Retrying sends the remaining files once.
    for (const item of ready.value) {
      item.failed = ''
      active.value = item.rename === undefined ? item.file.name : item.rename.trim() + suffix(item.file)
      progress.value = 0
      try {
        await uploadFile(
          props.model,
          props.kind,
          item.file,
          active.value,
          (percent) => (progress.value = percent),
        )
        queue.value.splice(queue.value.indexOf(item), 1)
        uploaded.value++
      } catch (err) {
        item.failed = err instanceof ApiError ? err.message : t('interrupted')
        if (err instanceof ApiError && err.code === 'TARGET_EXISTS') {
          item.rename ??= item.file.name.slice(0, -suffix(item.file).length)
        }
      }
    }
    active.value = ''
    if (uploaded.value > before) await refresh()
    if (!queue.value.length) {
      close()
      notify(success.value)
    }
  })
}
</script>

<template>
  <form @submit.prevent="submit">
    <label class="dropzone" @dragover.prevent @drop.prevent="choose($event.dataTransfer?.files)">
      <UploadCloud :size="28" />
      <strong>{{ t(queue.length ? 'assetReselect' : originals ? 'dialogChoose' : 'assetChoose') }}</strong>
      <span>{{ t(originals ? 'originalLimit' : 'assetLimit') }}</span>
      <input type="file" :data-testid="'upload-' + kind" :accept multiple :disabled="busy" @change="pick" />
    </label>
    <div v-if="queue.length" class="asset-queue">
      <div v-for="(item, i) in queue" :key="i" class="asset-row">
        <div class="desc">
          <strong>{{ item.file.name }}</strong> <span class="dim"> · {{ size(item.file.size) }}</span>
          <div v-if="item.invalid || item.failed" role="alert" class="asset-error">
            {{ item.invalid || item.failed }}
          </div>
          <label v-if="item.rename !== undefined" class="suffix">
            <input
              v-model="item.rename"
              :aria-label="t('assetRename', { name: item.file.name })"
              :disabled="busy"
              required
            />
            <span>{{ suffix(item.file) }}</span>
          </label>
        </div>
        <button
          type="button"
          class="icon"
          :aria-label="t('assetRemove', { name: item.file.name })"
          :disabled="busy"
          @click="queue.splice(i, 1)"
        >
          <X />
        </button>
      </div>
    </div>
    <div v-if="active" class="asset-progress">
      <div class="row">
        <span class="desc">{{
          t(progress === 100 ? 'assetSaving' : 'assetUploading', { name: active })
        }}</span>
        <strong>{{ progress }}%</strong>
      </div>
      <progress :aria-label="active" max="100" :value="progress"></progress>
    </div>
    <div v-if="uploaded" class="asset-success" role="status"><CheckCircle2 :size="16" />{{ success }}</div>
    <div class="dim">
      <p>{{ t(originals ? 'originalDestination' : 'assetDestination') }}</p>
      <details v-if="!originals" class="asset-formats">
        <summary>{{ t('assetFormats') }}</summary>
        {{ formats.join(', ').toUpperCase() }}
      </details>
    </div>
    <footer>
      <button type="button" class="outline" :disabled="busy" @click="close">
        {{ t(uploaded ? 'close' : 'cancel') }}
      </button>
      <button :data-testid="'confirm-' + kind" class="primary" :disabled="busy || !ready.length">
        {{ submitLabel }}
      </button>
    </footer>
  </form>
</template>
