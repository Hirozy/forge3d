<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  ArrowDownWideNarrow,
  Check,
  ChevronDown,
  CircleAlert,
  Clock3,
  FileBox,
  FolderOpen,
  Heart,
  LayoutGrid,
  List,
  Plus,
  Search,
  SlidersHorizontal,
  X,
  Box,
  Star,
} from 'lucide-vue-next'
import Preview from './Preview.vue'
import { t, locale } from './i18n'
import { windows } from './messages'
import { recall, remember } from './preferences'
import {
  library,
  project,
  media,
  cover,
  count,
  favorite,
  recent,
  latest,
  show,
  writable,
  panel,
  launch,
  preferred,
  type Model,
} from './library'
const props = defineProps<{ page: { label: string; key: string }; hidden: boolean }>()
defineEmits<{ visit: [m: Model] }>()
const search = ref<HTMLInputElement>()
const query = ref('')
const category = ref('')
const state = ref('')
const sort = ref(recall('sort', 'desc'))
const layout = ref(recall('layout', 'grid'))
const pop = ref('')
const categories = computed(() =>
  Array.from(new Set(library.value.models.map((m) => m.category).filter(Boolean))).sort((a, b) =>
    a.localeCompare(b, locale.value),
  ),
)
const sorts = computed(() => [
  ['desc', t('sortDesc')],
  ['asc', t('sortAsc')],
  ['time', t('sortModified')],
  ['name', t('sortName')],
])
const states = computed(() => [
  ['', t('allModels')],
  ['working', t('withWorking')],
  ['original', t('onlyOriginal')],
  ['warning', t('needsReview')],
])
const active = computed(() => Number(!!category.value) + Number(!!state.value))
function reset() {
  query.value = ''
  category.value = ''
  state.value = ''
  pop.value = ''
}
watch(() => props.page.key, reset)
watch(layout, (v) => remember('layout', v))
watch(sort, (v) => remember('sort', v))

const models = computed(() => {
  const term = query.value.trim().toLocaleLowerCase(locale.value)
  const results = library.value.models.filter((m) => {
    if (props.page.key === 'favorites' && !m.favorite) return false
    if (props.page.key === 'recent' && !recent.value.includes(m.number)) return false
    if (category.value && m.category !== category.value) return false
    if (state.value === 'working' && !count(m, 'working')) return false
    if (
      state.value === 'original' &&
      (!count(m, 'original') || m.files.some((f) => project(f) && f.group !== 'original'))
    )
      return false
    if (state.value === 'warning' && !m.warnings?.length && !m.files.some((f) => f.warning)) return false
    return (
      !term ||
      [m.number, m.name, m.author, m.category, ...m.tags, ...m.files.map((f) => f.path)].some((v) =>
        v.toLocaleLowerCase(locale.value).includes(term),
      )
    )
  })
  return results.sort((a, b) => {
    if (props.page.key === 'recent') return recent.value.indexOf(a.number) - recent.value.indexOf(b.number)
    if (sort.value === 'name') return a.name.localeCompare(b.name, locale.value)
    if (sort.value === 'time') return latest(b) - latest(a)
    return (sort.value === 'asc' ? 1 : -1) * (Number(a.number) - Number(b.number))
  })
})
const projects = computed(() => models.value.reduce((n, m) => n + m.files.filter(project).length, 0))
function keys(e: KeyboardEvent) {
  if (props.hidden || panel.value) return
  if (e.key === 'Escape') pop.value = ''
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault()
    search.value?.focus()
  }
}
function click(e: Event) {
  if (!(e.target as Element).closest('.popup-anchor')) pop.value = ''
}
onMounted(() => {
  window.addEventListener('keydown', keys)
  window.addEventListener('pointerdown', click)
})
onUnmounted(() => {
  window.removeEventListener('keydown', keys)
  window.removeEventListener('pointerdown', click)
})
</script>

<template>
  <section>
    <div class="heading">
      <h1>{{ page.label }}</h1>
      <span class="summary"
        >{{ t('modelCount', { count: models.length }) }} <b>·</b>
        {{ t('projectCount', { count: projects }) }}</span
      >
      <button class="primary push" @click="writable(() => show('import'))">
        <Plus :size="19" /> {{ t('importModel') }}
      </button>
    </div>
    <div class="toolbar">
      <div class="search">
        <Search :size="18" />
        <input
          ref="search"
          v-model="query"
          data-testid="search"
          :aria-label="t('search')"
          :placeholder="t('searchHint')"
          @keydown.esc="query = ''"
        />
        <button v-if="query" class="icon" :aria-label="t('clearSearch')" @click="query = ''">
          <X :size="16" />
        </button>
        <kbd v-else>{{ windows ? 'Ctrl K' : '⌘ K' }}</kbd>
      </div>
      <div class="popup-anchor filters">
        <button
          class="outline"
          :class="{ accent: active }"
          :aria-expanded="pop === 'filter'"
          @click="pop = pop === 'filter' ? '' : 'filter'"
        >
          <SlidersHorizontal :size="16" /> {{ t('filters') }} {{ active || '' }}<ChevronDown :size="14" />
        </button>
        <div v-if="pop === 'filter'" class="popup">
          <div class="row">
            <strong>{{ t('filterOptions') }}</strong
            ><button
              class="link push"
              @click="
                () => {
                  state = ''
                  category = ''
                }
              "
            >
              {{ t('reset') }}
            </button>
          </div>
          <label
            >{{ t('projectState')
            }}<select v-model="state">
              <option v-for="[key, label] in states" :key :value="key">{{ label }}</option>
            </select></label
          >
          <label
            >{{ t('category')
            }}<select v-model="category">
              <option value="">{{ t('allCategories') }}</option>
              <option v-for="c of categories" :key="c">{{ c }}</option>
            </select></label
          >
          <button class="primary" @click="pop = ''">{{ t('showModels', { count: models.length }) }}</button>
        </div>
      </div>
      <div class="push"></div>
      <div v-if="page.key !== 'recent'" class="popup-anchor sorter">
        <button class="plain" :aria-expanded="pop === 'sort'" @click="pop = pop === 'sort' ? '' : 'sort'">
          <ArrowDownWideNarrow :size="17" />{{ sorts.find((s) => s[0] === sort)?.[1]
          }}<ChevronDown :size="14" />
        </button>
        <div v-if="pop === 'sort'" class="popup right">
          <button
            v-for="[key, label] of sorts"
            :key
            @click="
              () => {
                sort = key
                pop = ''
              }
            "
          >
            {{ label }}<Check v-if="sort === key" class="push accent" :size="16" />
          </button>
        </div>
      </div>
      <div class="views">
        <button
          :aria-label="t('grid')"
          :title="t('grid')"
          :aria-pressed="layout === 'grid'"
          @click="layout = 'grid'"
        >
          <LayoutGrid :size="17" />
        </button>
        <button
          :aria-label="t('list')"
          :title="t('list')"
          :aria-pressed="layout === 'list'"
          @click="layout = 'list'"
        >
          <List :size="19" />
        </button>
      </div>
    </div>
    <div v-if="models.length" class="gallery" :class="{ compact: layout === 'list' }">
      <article v-for="m of models" :key="m.dir" class="card">
        <button class="tile" :data-testid="'model-' + m.number" @click="$emit('visit', m)" :title="m.name">
          <span class="art"><Preview :src="media(m, cover(m))" :alt="m.name" /></span>
          <span class="caption">
            <span class="card-name"
              ><small>{{ m.number }}</small
              ><strong>{{ m.name || m.dir }}</strong>
              <CircleAlert
                v-if="m.warnings?.length || m.files.some((f) => f.warning)"
                class="accent"
                :size="15"
              />
            </span>
            <span class="counts">
              <span><FileBox :size="15" />{{ t('originalCount', { count: count(m, 'original') }) }}</span>
              <i></i>
              <span><FolderOpen :size="15" />{{ t('workingCount', { count: count(m, 'working') }) }}</span>
              <span v-if="count(m, 'other')">{{ t('otherCount', { count: count(m, 'other') }) }}</span>
            </span>
          </span>
        </button>
        <button
          class="heart"
          :class="{ liked: m.favorite }"
          :aria-label="t(m.favorite ? 'unfavoriteName' : 'favoriteName', { name: m.name })"
          :title="t(m.favorite ? 'unfavorite' : 'favorite')"
          @click="favorite(m)"
        >
          <Heart :size="17" :fill="m.favorite ? 'currentColor' : 'none'" />
        </button>
        <button v-if="preferred(m)" class="quick" :title="t('preferredHint')" @click="launch(m, 'open')">
          <Star :size="14" />{{ t('openPreferred') }}
        </button>
      </article>
    </div>
    <div v-else class="empty">
      <template v-if="query || active">
        <Search />
        <h2>{{ t('noMatches') }}</h2>
        <button class="outline" @click="reset">{{ t('clearAll') }}</button>
      </template>
      <template v-else-if="page.key === 'favorites'"
        ><Heart />
        <h2>{{ t('noFavorites') }}</h2>
        <p>{{ t('favoriteHint') }}</p>
        <a href="#library" class="link">{{ t('browse') }}</a></template
      >
      <template v-else-if="page.key === 'recent'"
        ><Clock3 />
        <h2>{{ t('noRecent') }}</h2>
        <p>{{ t('recentHint') }}</p>
        <a href="#library" class="link">{{ t('browse') }}</a></template
      >
      <template v-else
        ><Box />
        <h2>{{ t('empty') }}</h2>
        <p>{{ t('importHint') }}</p>
        <button class="outline" @click="writable(() => show('import'))">
          {{ t('selectFiles') }}
        </button></template
      >
    </div>
  </section>
</template>
