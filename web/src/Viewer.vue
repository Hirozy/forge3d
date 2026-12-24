<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted, watch, nextTick } from 'vue'
import { ChevronLeft, ChevronRight, Download, FolderOpen } from 'lucide-vue-next'
import Preview from './Preview.vue'
import { t } from './i18n'
import { album, media, download, base, launch, project, type Model, type Entry } from './library'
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
const index = ref(0)
const strip = ref<HTMLElement>()
function move(n: number) {
  index.value = (index.value + n + shots.value.length) % shots.value.length
}
function key(e: KeyboardEvent) {
  if (e.key === 'ArrowLeft') move(-1)
  if (e.key === 'ArrowRight') move(1)
}
watch(index, async () => {
  await nextTick()
  strip.value?.children[index.value]?.scrollIntoView({ inline: 'center', block: 'nearest' })
})
onMounted(() => {
  if (props.f.group !== 'video') window.addEventListener('keydown', key)
})
onUnmounted(() => window.removeEventListener('keydown', key))
</script>
<template>
  <div class="viewer">
    <div class="stage">
      <video
        v-if="f.group === 'video'"
        :src="media(m, f)"
        :aria-label="base(f.path)"
        playsinline
        controls
      ></video>
      <Preview v-else :src="shots[index].url" :alt="shots[index].label" />
      <template v-if="shots.length > 1">
        <button @click="move(-1)" :aria-label="t('viewerPrevious')"><ChevronLeft /></button>
        <button @click="move(1)" :aria-label="t('viewerNext')"><ChevronRight /></button>
      </template>
    </div>
    <div v-if="shots.length > 1" ref="strip" class="strip">
      <button
        v-for="(s, i) of shots"
        :key="s.url"
        :class="{ picked: index === i }"
        :aria-label="s.label"
        :aria-current="index === i"
        @click="index = i"
        :title="s.label"
      >
        <Preview :src="s.url" :alt="s.label" />
      </button>
    </div>
    <div class="row" v-if="project(f)" aria-live="polite" aria-atomic="true">
      <strong>{{ shots[index].label }}</strong
      ><span class="dim">{{ index + 1 }} / {{ shots.length }}</span>
    </div>
    <div v-else class="media-actions">
      <a class="outline" :href="download(m, f)" :download="base(f.path)">
        <Download :size="16" />{{ t('download') }}
      </a>
      <button class="outline" @click="launch(m, 'reveal', f.path)">
        <FolderOpen :size="16" />{{ t('revealFile') }}
      </button>
    </div>
  </div>
</template>
