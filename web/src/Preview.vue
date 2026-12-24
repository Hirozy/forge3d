<script setup lang="ts">
import { ref, watch } from 'vue'
import { Box } from 'lucide-vue-next'
const props = defineProps<{ src: string; alt: string }>()
const failed = ref(false)
watch(
  () => props.src,
  () => (failed.value = false),
)
</script>
<template>
  <img v-if="src && !failed" :src :alt loading="lazy" draggable="false" @error="failed = true" />
  <span v-else class="missing" :title="alt"><Box :size="30" />暂无预览</span>
</template>
