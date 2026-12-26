<script setup lang="ts">
import { ref, onMounted, onUnmounted, watch, nextTick } from 'vue'
import { ChevronLeft, ChevronRight } from 'lucide-vue-next'
import Preview from './Preview.vue'
import { t } from './i18n'

const props = defineProps<{ shots: { url: string; label: string }[]; caption?: boolean }>()
const index = ref(0)
const strip = ref<HTMLElement>()
function move(n: number) {
  index.value = (index.value + n + props.shots.length) % props.shots.length
}
function key(e: KeyboardEvent) {
  if (e.key === 'ArrowLeft') move(-1)
  if (e.key === 'ArrowRight') move(1)
}
watch(index, async () => {
  await nextTick()
  strip.value?.children[index.value]?.scrollIntoView({ inline: 'center', block: 'nearest' })
})
watch(
  () => props.shots.map((s) => s.url).join('\n'),
  () => {
    index.value = 0
  },
  { flush: 'sync' },
)
onMounted(() => window.addEventListener('keydown', key))
onUnmounted(() => window.removeEventListener('keydown', key))
</script>
<template>
  <div class="viewer">
    <div class="stage">
      <Preview :key="shots[index].url" :src="shots[index].url" :alt="shots[index].label" />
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
    <div class="row" v-if="caption || shots.length > 1" aria-live="polite" aria-atomic="true">
      <strong v-if="caption">{{ shots[index].label }}</strong>
      <span class="dim">{{ index + 1 }} / {{ shots.length }}</span>
    </div>
  </div>
</template>
