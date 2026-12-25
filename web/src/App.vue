<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, nextTick, watch, watchEffect } from 'vue'
import {
  Boxes,
  Heart,
  History,
  Spool,
  Settings2,
  RefreshCw,
  Database,
  CircleAlert,
  Check,
  X,
  Languages,
  ChevronDown,
} from 'lucide-vue-next'
import { t, locale } from './i18n'
import Gallery from './Gallery.vue'
import Filaments from './Filaments.vue'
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

const pages = computed(() => [
  { label: t('library'), icon: Boxes, key: 'library' },
  { label: t('favorites'), icon: Heart, key: 'favorites' },
  { label: t('recent'), icon: History, key: 'recent' },
  { label: t('filaments'), icon: Spool, key: 'filaments' },
])
const route = ref(location.hash)
const page = computed(
  () => pages.value.find((p) => p.key === route.value.split('/')[0].slice(1)) ?? pages.value[0],
)
const selected = computed(() => {
  if (page.value.key === 'filaments') return
  const key = route.value.split('/')[1]
  return (key && library.value.models.find((m) => encodeURIComponent(m.dir) === key)) || undefined
})
const ready = ref(false)
const spinning = ref(false)
watchEffect(() => {
  document.documentElement.lang = locale.value
  document.title = 'Forge3D · ' + page.value.label
})
watch(locale, () => {
  // Errors and warnings returned by the API follow the request language.
  error.value = toast.value = ''
  void refresh()
})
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
      notify(t('refreshed'))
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
      <a class="brand" href="#library" :aria-label="t('home')"><img src="/forge.svg" alt="" />Forge3D</a>
      <nav :aria-label="t('navigation')">
        <a v-for="item of pages" :key="item.key" :href="'#' + item.key" :class="{ active: page === item }">
          <component :is="item.icon" :size="18" />{{ item.label }}
        </a>
      </nav>
      <div class="top-tools">
        <button
          class="status"
          :class="{ live: library.indexed }"
          @click="show(library.indexed ? 'settings' : 'index')"
          :aria-label="library.indexed ? t('localLibrary') : t('previewOnly') + ' · ' + t('createIndex')"
          :title="library.root"
        >
          <Database :size="16" /><span class="status-label">{{
            t(library.indexed ? 'localLibrary' : 'previewOnly')
          }}</span>
          <span class="index-link" v-if="!library.indexed">{{ t('createIndex') }}</span>
        </button>
        <i class="vline"></i>
        <label class="language" :title="t('language')">
          <Languages :size="17" />
          <span aria-hidden="true">{{ locale === 'en' ? 'EN' : '中文' }}</span>
          <ChevronDown :size="13" />
          <select v-model="locale" :aria-label="t('language')" data-testid="language" :disabled="busy">
            <option value="en" lang="en">English</option>
            <option value="zh-CN" lang="zh-CN">简体中文</option>
          </select>
        </label>
        <button class="icon" :aria-label="t('refresh')" :title="t('refresh')" @click="manual">
          <RefreshCw :class="{ spin: spinning }" />
        </button>
        <button class="icon" :aria-label="t('settings')" :title="t('settings')" @click="show('settings')">
          <Settings2 />
        </button>
      </div>
    </div>
  </header>
  <main class="wrap">
    <div class="warning" v-if="connection">
      <CircleAlert />{{ connection }}<button class="link" @click="manual">{{ t('retry') }}</button>
    </div>
    <div class="warning" v-if="library.warnings?.length">
      <CircleAlert />{{ library.warnings.join(' · ') }}
    </div>
    <div v-if="!ready" class="empty">{{ t('loadingLibrary') }}</div>
    <template v-else-if="library.root">
      <Filaments v-if="page.key === 'filaments'" />
      <Gallery v-else v-show="!selected" :page="page" :hidden="!!selected" @visit="visit" />
      <Detail v-if="selected" :key="selected.dir" :model="selected" :back="page" />
    </template>
  </main>
  <Dialogs v-if="panel" :key="panel === 'view' ? panel + file?.modified : panel" @visit="visit" />
  <div v-if="!panel && (error || toast)" class="toast" role="status">
    <CircleAlert v-if="error" /><Check v-else />{{ error || toast }}
    <button
      :aria-label="t('dismiss')"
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
