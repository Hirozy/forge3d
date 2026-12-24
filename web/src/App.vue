<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, nextTick } from 'vue'
import { Boxes, Heart, History, Settings2, RefreshCw, Database, CircleAlert, Check, X } from 'lucide-vue-next'
import Gallery from './Gallery.vue'
import Detail from './Detail.vue'
import Dialogs from './Dialogs.vue'
import {
  library,
  refresh,
  run,
  busy,
  error,
  toast,
  notify,
  panel,
  file,
  show,
  close,
  connection,
  loadRecent,
  type Model,
} from './library'

const pages = [
  { label: '模型库', icon: Boxes, key: 'library' },
  { label: '我的收藏', icon: Heart, key: 'favorites' },
  { label: '最近打开', icon: History, key: 'recent' },
]
const route = ref(location.hash)
const page = computed(() => pages.find((p) => p.key === route.value.split('/')[0].slice(1)) ?? pages[0])
const selected = computed(() => {
  const key = route.value.split('/')[1]
  return (key && library.value.models.find((m) => encodeURIComponent(m.dir) === key)) || undefined
})
const ready = ref(false)
const spinning = ref(false)
let position = 0
function visit(m: Model) {
  position = window.scrollY
  location.hash = page.value.key + '/' + encodeURIComponent(m.dir)
}
function navigate() {
  const detail = !!selected.value
  close()
  route.value = location.hash
  nextTick(() => window.scrollTo(0, detail && !selected.value ? position : 0))
}
function manual() {
  if (busy.value) return
  run(async () => {
    spinning.value = true
    try {
      await refresh('refresh')
      notify('模型库已刷新')
    } finally {
      setTimeout(() => (spinning.value = false), 500)
    }
  })
}
let timer: number
let inFlight = false
async function poll() {
  if (document.hidden || busy.value || inFlight) return
  inFlight = true
  try {
    await refresh()
  } finally {
    inFlight = false
  }
}
onMounted(async () => {
  window.addEventListener('hashchange', navigate)
  await refresh()
  loadRecent()
  ready.value = true
  timer = window.setInterval(poll, 3000)
  document.addEventListener('visibilitychange', poll)
})
onUnmounted(() => {
  clearInterval(timer)
  window.removeEventListener('hashchange', navigate)
  document.removeEventListener('visibilitychange', poll)
})
</script>

<template>
  <header class="top">
    <div class="wrap top-inner">
      <a class="brand" href="#library" aria-label="Forge3D 首页"><img src="/forge.svg" alt="" />Forge3D</a>
      <nav aria-label="主导航">
        <a v-for="item of pages" :key="item.key" :href="'#' + item.key" :class="{ active: page === item }">
          <component :is="item.icon" :size="18" />{{ item.label }}
        </a>
      </nav>
      <div class="top-tools">
        <button
          class="status"
          :class="{ live: library.indexed }"
          @click="show(library.indexed ? 'settings' : 'index')"
          :title="library.root"
        >
          <Database :size="16" />{{ library.indexed ? '本地模型库' : '只读预览' }}
          <span v-if="!library.indexed">建立索引</span>
        </button>
        <i class="vline"></i>
        <button class="icon" aria-label="刷新模型库" title="刷新模型库" @click="manual">
          <RefreshCw :class="{ spin: spinning }" />
        </button>
        <button class="icon" aria-label="模型库设置" title="模型库设置" @click="show('settings')">
          <Settings2 />
        </button>
      </div>
    </div>
  </header>
  <main class="wrap">
    <div class="warning" v-if="connection">
      <CircleAlert />{{ connection }}<button class="link" @click="manual">重试</button>
    </div>
    <div class="warning" v-if="library.warnings?.length">
      <CircleAlert />{{ library.warnings.join(' · ') }}
    </div>
    <div v-if="!ready" class="empty">正在读取模型库…</div>
    <template v-else-if="library.root">
      <Gallery v-show="!selected" :page="page" :hidden="!!selected" @visit="visit" />
      <Detail v-if="selected" :key="selected.dir" :model="selected" :back="page" />
    </template>
  </main>
  <Dialogs v-if="panel" :key="panel === 'view' ? panel + file?.modified : panel" @visit="visit" />
  <div v-if="!panel && (error || toast)" class="toast" role="status">
    <CircleAlert v-if="error" /><Check v-else />{{ error || toast }}
    <button
      aria-label="关闭提示"
      @click="
        () => {
          error = ''
          toast = ''
        }
      "
    >
      <X :size="16" />
    </button>
  </div>
</template>
