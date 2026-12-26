<script setup lang="ts">
import { computed } from 'vue'
import { Download, FolderOpen } from 'lucide-vue-next'
import ImageGallery from './ImageGallery.vue'
import { t } from './i18n'
import { album, media, saveAs, busy, base, launch, project, type Model, type Entry } from './library'
const props = defineProps<{ m: Model; f: Entry }>()
const shots = computed(() => {
  const f = props.f
  if (!project(f)) return [{ url: media(props.m, f), label: base(f.path) }]
  if (!album.value && f.plates?.length)
    return f.plates.map((n) => ({
      url: media(props.m, f, 'plate', n),
      label: t('viewerPlate', { number: n }),
    }))
  const list = [{ url: media(props.m, f), label: t('cover') }]
  for (let n = 1; n <= (f.pictures || 0); n++)
    list.push({ url: media(props.m, f, 'picture', n), label: t('viewerPicture', { number: n }) })
  return list
})
</script>
<template>
  <div class="viewer">
    <div v-if="f.group === 'video'" class="stage">
      <video :src="media(m, f)" :aria-label="base(f.path)" playsinline controls></video>
    </div>
    <ImageGallery v-else :shots :caption="project(f)" />
    <div v-if="!project(f)" class="media-actions">
      <button class="outline" :disabled="busy" @click="saveAs(m, f)">
        <Download :size="16" />{{ t('download') }}
      </button>
      <button class="outline" @click="launch(m, 'reveal', f.path)">
        <FolderOpen :size="16" />{{ t('revealFile') }}
      </button>
    </div>
  </div>
</template>
