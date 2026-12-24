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
} from 'lucide-vue-next'
import {
  media,
  cover,
  favorite,
  launch,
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
    { label: '工作文件', key: 'working', rows: work },
    { label: '原始文件', key: 'original', rows: files.filter((f) => f.group === 'original') },
    { label: '其他工程', key: 'other', rows: files.filter((f) => f.group === 'other') },
  ].filter((g) => g.rows.length || g.key === 'working')
})
const attachments = computed(() =>
  props.model.files.filter((f) => f.group === 'image' || f.group === 'video'),
)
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
          <button class="art" :disabled="!poster" @click="show('view', model, poster, true)" title="查看封面">
            <Preview :src="media(model, poster)" :alt="model.name" />
          </button>
          <button
            class="heart"
            :class="{ liked: model.favorite }"
            :aria-label="model.favorite ? '取消收藏' : '收藏'"
            @click="favorite(model)"
          >
            <Heart :size="18" :fill="model.favorite ? 'currentColor' : 'none'" />
          </button>
          <button v-if="pictures" class="album" @click="show('view', model, pictures, true)">
            <Images :size="16" />{{ pictures.pictures }} 张展示图
          </button>
        </div>
        <div class="metadata">
          <div class="title-line">
            <small>{{ model.number }}</small>
            <h1>{{ model.name || model.dir }}</h1>
          </div>
          <p v-if="model.author" class="author"><UserRound :size="15" />{{ model.author }}</p>
          <a
            v-if="source(model.url)"
            :href="model.url"
            class="source"
            target="_blank"
            rel="noopener noreferrer"
            ><Link2 :size="16" />{{ source(model.url) }}<ArrowUpRight :size="14"
          /></a>
          <div v-if="model.category || model.tags.length" class="tags">
            <strong v-if="model.category">{{ model.category }}</strong
            ><span v-for="t of model.tags" :key="t">{{ t }}</span>
          </div>
          <p class="notes" v-if="model.notes">{{ model.notes }}</p>
          <div class="model-actions">
            <button class="outline" @click="writable(() => show('edit', model), model)">
              <PencilLine :size="15" />编辑信息
            </button>
            <button class="outline" @click="launch(model, 'reveal')" title="在 Finder 中打开模型目录">
              <FolderOpen :size="16" />打开目录
            </button>
          </div>
        </div>
      </aside>
      <div class="groups">
        <section v-for="g of groups" :key="g.key" class="group">
          <div class="group-title">
            <h2>{{ g.label }}</h2>
            <span>{{ g.rows.length }}</span>
            <small v-if="g.key === 'original'"><LockKeyhole :size="14" />原件保护</small>
          </div>
          <div v-if="!g.rows.length" class="start">
            从下方的工程 Fork 一份工作副本，即可在 Bambu Studio 中编辑。
          </div>
          <div v-else class="rows">
            <div v-for="f in g.rows" :key="f.path" class="file">
              <button class="thumbnail" @click="inspect(f)" :aria-label="'预览 ' + base(f.path)">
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
                  <span v-if="f.plates?.length">{{ f.plates.length }} 盘</span><span>{{ size(f.size) }}</span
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
                  来自 {{ base(f.forked_from) }}
                </div>
                <p v-if="f.warning" class="accent">{{ f.warning }}</p>
              </div>
              <div class="file-actions">
                <button
                  v-if="g.key === 'working'"
                  class="primary"
                  @click="launch(model, 'open', f.path)"
                  title="用 Bambu Studio 打开"
                >
                  <ExternalLink :size="15" />打开
                </button>
                <button
                  class="outline"
                  data-testid="fork"
                  @click="writable(() => show('fork', model, f), model)"
                  title="Fork 为独立工作副本"
                >
                  <GitFork :size="15" />Fork
                </button>
                <button
                  class="icon"
                  @click="launch(model, 'reveal', f.path)"
                  title="在 Finder 中显示"
                  aria-label="在 Finder 中显示"
                >
                  <FolderOpen :size="17" />
                </button>
                <button
                  class="icon"
                  @click="show('info', model, f)"
                  title="文件信息与更多操作"
                  aria-label="文件信息与更多操作"
                >
                  <Ellipsis />
                </button>
              </div>
            </div>
          </div>
        </section>
        <section v-if="attachments.length" class="group">
          <div class="group-title">
            <h2>附件</h2>
            <span>{{ attachments.length }}</span>
          </div>
          <div class="attachments">
            <button v-for="f of attachments" :key="f.path" :title="f.path" @click="show('view', model, f)">
              <span v-if="f.group === 'video'" class="film"
                ><video preload="metadata" muted :src="media(model, f)"></video><Play :size="25" fill="white"
              /></span>
              <Preview v-else :src="media(model, f)" :alt="base(f.path)" /><span>{{ base(f.path) }}</span>
            </button>
          </div>
        </section>
      </div>
    </div>
  </section>
</template>
