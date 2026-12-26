<script setup lang="ts">
import { computed } from 'vue'
import {
  ArrowLeft,
  ArrowUpRight,
  ChevronRight,
  Ellipsis,
  Heart,
  Images,
  GitFork,
  ExternalLink,
  FolderOpen,
  LockKeyhole,
  PencilLine,
  Play,
  Star,
  UserRound,
  Link2,
  CircleAlert,
  Maximize2,
  Plus,
  FileText,
  StickyNote,
  Download,
} from 'lucide-vue-next'
import {
  media,
  project,
  saveAs,
  openSource,
  busy,
  cover,
  favorite,
  launch,
  slicers,
  writable,
  show,
  size,
  date,
  base,
  source,
  type Model,
  type Entry,
} from './library'
import Preview from './Preview.vue'
import { t } from './i18n'
const props = defineProps<{ model: Model; back: { key: string; label: string } }>()
const poster = computed(() => cover(props.model))
const pictures = computed(() =>
  poster.value?.pictures ? poster.value : props.model.files.find((f) => f.pictures),
)
const groups = computed(() => {
  const files = props.model.files
  const work = files
    .filter((f) => f.group === 'working')
    .sort((a, b) => Date.parse(b.modified) - Date.parse(a.modified))
  return [
    { label: t('working'), key: 'working', rows: work },
    { label: t('originals'), key: 'original', rows: files.filter((f) => f.group === 'original') },
    { label: t('other'), key: 'other', rows: files.filter((f) => f.group === 'other') },
  ].filter((g) => g.rows.length || g.key !== 'other')
})
const workingHint = computed(() => t(props.model.files.some(project) ? 'firstFork' : 'addBeforeFork'))
const previews = computed(() => props.model.files.filter((f) => f.group === 'image' || f.group === 'video'))
const assets = computed(() => props.model.files.filter((f) => f.group === 'asset'))
const attachmentCount = computed(() => previews.value.length + assets.value.length)
function inspect(f: Entry) {
  show(f.plates?.length || f.has_cover ? 'view' : 'info', props.model, f)
}
</script>
<template>
  <section class="detail">
    <div class="breadcrumbs">
      <a :href="'#' + back.key"><ArrowLeft :size="17" />{{ back.label }}</a
      ><ChevronRight :size="15" />
      <span>{{ model.number }} · {{ model.name || model.dir }}</span>
    </div>
    <div class="warning" v-for="warning in model.warnings" :key="warning"><CircleAlert />{{ warning }}</div>
    <div class="detail-grid">
      <aside class="meta">
        <div class="poster">
          <button
            class="art"
            :disabled="!poster"
            @click="show('view', model, poster, true)"
            :title="t('viewCover')"
          >
            <Preview :src="media(model, poster)" :alt="model.name" />
          </button>
          <button
            class="heart"
            :class="{ liked: model.favorite }"
            :aria-label="t(model.favorite ? 'unfavorite' : 'favorite')"
            @click="favorite(model)"
          >
            <Heart :size="18" :fill="model.favorite ? 'currentColor' : 'none'" />
          </button>
          <button v-if="pictures" class="album" @click="show('view', model, pictures, true)">
            <Images :size="16" />{{ t('pictureCount', { count: pictures.pictures ?? 0 }) }}
          </button>
        </div>
        <div class="metadata">
          <div class="title-line">
            <small>{{ model.number }}</small>
            <h1>{{ model.name || model.dir }}</h1>
          </div>
          <p v-if="model.author" class="author"><UserRound :size="15" />{{ model.author }}</p>
          <button
            v-if="source(model.url)"
            class="source"
            :title="model.url"
            :disabled="busy"
            @click="openSource(model.url)"
          >
            <Link2 :size="16" />{{ source(model.url) }}<ArrowUpRight :size="14" />
          </button>
          <div v-if="model.category || model.tags.length" class="tags">
            <strong v-if="model.category">{{ model.category }}</strong
            ><span v-for="tag of model.tags" :key="tag">{{ tag }}</span>
          </div>
          <p class="notes" v-if="model.notes">{{ model.notes }}</p>
          <div class="model-actions">
            <button class="outline" @click="writable(() => show('edit', model), model)">
              <PencilLine :size="15" />{{ t('editModel') }}
            </button>
            <button class="outline" @click="launch(model, 'reveal')" :title="t('folderHint')">
              <FolderOpen :size="16" />{{ t('folder') }}
            </button>
          </div>
        </div>
      </aside>
      <div class="groups">
        <section v-for="g of groups" :key="g.key" class="group">
          <div class="group-title" :class="{ 'original-title': g.key === 'original' }">
            <h2>{{ g.label }}</h2>
            <span>{{ g.rows.length }}</span>
            <template v-if="g.key === 'original'">
              <small><LockKeyhole :size="14" />{{ t('protected') }}</small>
              <button
                class="outline add-originals"
                data-testid="add-originals"
                @click="writable(() => show('originals', model), model)"
              >
                <Plus :size="16" />{{ t('addOriginals') }}
              </button>
            </template>
          </div>
          <div v-if="!g.rows.length" class="start">
            {{ g.key === 'original' ? t('originalHint') : workingHint }}
          </div>
          <div v-else class="rows">
            <div
              v-for="f in g.rows"
              :key="f.path"
              class="file"
              :class="{ 'working-file': g.key === 'working' }"
            >
              <button
                class="thumbnail"
                @click="inspect(f)"
                :aria-label="t('previewFile', { name: base(f.path) })"
              >
                <Preview :src="media(model, f, f.plates?.length ? 'plate' : 'cover')" :alt="base(f.path)" />
                <Maximize2 :size="16" />
              </button>
              <div class="desc">
                <button class="filename" @click="show('info', model, f)" :title="f.path">
                  <Star v-if="f.path === model.preferred" fill="currentColor" :size="15" class="accent" />{{
                    base(f.path)
                  }}
                </button>
                <div class="byline">
                  <span v-if="f.plates?.length">{{ t('plateCount', { count: f.plates.length }) }}</span
                  ><span>{{ size(f.size) }}</span
                  ><span>{{ date(f.modified) }}</span>
                </div>
                <div
                  class="dim directory"
                  v-if="
                    model.files.some(
                      (other) =>
                        other.path !== f.path && other.group === f.group && base(other.path) === base(f.path),
                    )
                  "
                >
                  {{ f.path }}
                </div>
                <div class="dim" v-if="f.forked_from" :title="f.forked_from">
                  {{ t('forkedFrom', { name: base(f.forked_from) }) }}
                </div>
                <button
                  v-if="g.key === 'working' && f.notes"
                  class="file-notes-preview"
                  :title="t('fileNotes')"
                  @click="show('info', model, f)"
                >
                  <StickyNote :size="14" /><span>{{ f.notes }}</span>
                </button>
                <p v-if="f.warning" class="accent">{{ f.warning }}</p>
              </div>
              <div class="file-actions">
                <div v-if="g.key === 'working'" class="slicer-actions">
                  <button
                    v-for="(label, slicer) in slicers"
                    :key="slicer"
                    :data-testid="'open-' + slicer"
                    :class="slicer === 'bambu' ? 'primary' : 'outline accent'"
                    :title="t('openIn', { slicer: label })"
                    :aria-label="t('openIn', { slicer: label })"
                    @click="launch(model, 'open', f.path, slicer)"
                  >
                    <ExternalLink :size="15" />{{ label }}
                  </button>
                </div>
                <button
                  class="outline"
                  data-testid="fork"
                  @click="writable(() => show('fork', model, f), model)"
                  :title="t('forkHint')"
                >
                  <GitFork :size="15" />Fork
                </button>
                <button
                  class="icon"
                  @click="launch(model, 'reveal', f.path)"
                  :title="t('revealFile')"
                  :aria-label="t('revealFile')"
                >
                  <FolderOpen :size="17" />
                </button>
                <button
                  class="icon"
                  @click="show('info', model, f)"
                  :title="t('fileOptions')"
                  :aria-label="t('fileOptions')"
                >
                  <Ellipsis />
                </button>
              </div>
            </div>
          </div>
        </section>
        <section class="group">
          <div class="group-title">
            <h2>{{ t('attachments') }}</h2>
            <span>{{ attachmentCount }}</span>
            <button
              class="outline push add-assets"
              data-testid="add-assets"
              @click="writable(() => show('assets', model), model)"
            >
              <Plus :size="16" />{{ t('addAssets') }}
            </button>
          </div>
          <div v-if="!attachmentCount" class="start">{{ t('assetHint') }}</div>
          <div v-if="previews.length" class="attachments">
            <button v-for="f of previews" :key="f.path" :title="f.path" @click="show('view', model, f)">
              <span v-if="f.group === 'video'" class="film"
                ><video preload="metadata" muted :src="media(model, f)"></video><Play :size="25" fill="white"
              /></span>
              <Preview v-else :src="media(model, f)" :alt="base(f.path)" /><span>{{ base(f.path) }}</span>
            </button>
          </div>
          <div v-if="assets.length" class="rows asset-list">
            <div v-for="f of assets" :key="f.path" class="asset-row">
              <FileText :size="19" class="dim" />
              <div class="desc" :title="f.path">
                <strong>{{ f.path.replace(/^assets\//i, '') }}</strong>
                <div class="byline">
                  <span>{{ size(f.size) }}</span
                  ><span>{{ date(f.modified) }}</span>
                </div>
              </div>
              <button
                class="asset-download"
                :disabled="busy"
                @click="saveAs(model, f)"
                :title="t('download')"
                :aria-label="t('downloadFile', { name: base(f.path) })"
              >
                <Download :size="16" /><span>{{ t('download') }}</span>
              </button>
              <button
                class="icon"
                @click="launch(model, 'reveal', f.path)"
                :title="t('revealFile')"
                :aria-label="t('revealFile')"
              >
                <FolderOpen />
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>
  </section>
</template>
