<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, reactive } from 'vue'
import {
  X,
  FolderOpen,
  CircleAlert,
  UploadCloud,
  ExternalLink,
  CheckCircle2,
  Database,
  RefreshCw,
  FileInput,
  Star,
  Image,
} from 'lucide-vue-next'
import {
  panel,
  file,
  subject,
  busy,
  error,
  close,
  show,
  run,
  refresh,
  library,
  projectCount,
  buildIndex,
  writable,
  base,
  stem,
  size,
  date,
  api,
  patch,
  launch,
  media,
  project,
  endpoint,
  notify,
  remember,
  recall,
  opened,
  ApiError,
  type Model,
} from './library'
import Viewer from './Viewer.vue'
import Preview from './Preview.vue'

const emit = defineEmits<{ visit: [model: Model] }>()
const dialog = ref<HTMLDialogElement>()
// Pin the version loaded when the dialog opened, even as the library refreshes.
const m = subject.value!
const f = file.value!
const titles = {
  index: '建立模型库索引',
  settings: '模型库设置',
  org: '导入 Org 清单',
  import: '导入模型',
  edit: '编辑模型信息',
  fork: '创建工作副本',
  view: base(f?.path || ''),
  info: '文件信息',
  created: '副本已创建',
  '': '',
}
const dismiss = () => {
  if (!busy.value) close()
}
onMounted(() => dialog.value?.showModal())
onUnmounted(() => dialog.value?.close())

const form = reactive({
  name: m?.name || '',
  author: m?.author || '',
  url: m?.url || '',
  category: m?.category || '',
  tags: m?.tags.join('，') || '',
  notes: m?.notes || '',
  cover: m?.cover || '',
})
function save() {
  run(async () => {
    const values = {
      ...form,
      tags: Array.from(
        new Set(
          form.tags
            .split(/[,，]/)
            .map((t) => t.trim())
            .filter(Boolean),
        ),
      ),
    }
    const changes = Object.fromEntries(
      Object.entries(values).filter(([k, v]) => JSON.stringify(v) !== JSON.stringify(m[k as keyof Model])),
    )
    await patch(m, changes)
  })
}
const upload = ref<File[]>([])
function choose(files: FileList | null) {
  upload.value = Array.from(files || [])
  if (!form.name && upload.value[0]) form.name = stem(upload.value[0].name)
}
function importFiles() {
  run(async () => {
    const data = new FormData()
    data.append('name', form.name.trim())
    data.append('url', form.url.trim())
    upload.value.forEach((item) => data.append('files', item))
    const added = await api<Model>('/models/import', data)
    await refresh()
    notify('已导入 ' + added.name)
    emit('visit', added)
    close()
  })
}

interface OrgReport {
  added?: string[]
  skipped?: string[]
  conflicts?: string[]
}
const org = ref<OrgReport>()
function importOrg(preview: boolean) {
  run(async () => {
    const data = await api<OrgReport>('/import-org', { dry_run: preview })
    if (preview) {
      org.value = data
      return
    }
    close()
    await refresh()
    notify(
      '已导入 ' +
        (data.added?.length || 0) +
        ' 个模型的清单信息' +
        (data.conflicts?.length ? '，有 ' + data.conflicts.length + ' 项冲突' : ''),
    )
  })
}
if (panel.value === 'org') onMounted(() => importOrg(true))
function rebuild() {
  run(async () => {
    await refresh('rebuild')
    if (library.value.warnings?.length) throw new ApiError(library.value.warnings.join(' · '), 'SCAN_WARN')
    close()
    notify('索引已重建')
  })
}

const name = ref('')
const savedAction = recall('after', 'open')
const after = ref(['open', 'reveal', 'none'].includes(savedAction) ? savedAction : 'open')
const target = computed(() => 'working/' + name.value.trim().replace(/\.3mf$/i, '') + '.3mf')
const suggestion = ref('')
if (panel.value === 'fork') {
  const prefix = stem(f.path)
  name.value = prefix
  const used = new Set(m.files.map((item) => item.path.toLowerCase()))
  for (let n = 2; used.has(target.value.toLowerCase()); n++) name.value = prefix + ' (' + n + ')'
}
interface ForkResult {
  path: string
  after_status: string
  warnings?: string[]
}
const created = ref<ForkResult>()
function fork() {
  run(async () => {
    if (/[/\\]/.test(name.value) || !name.value.trim().replace(/\.3mf$/i, ''))
      throw new ApiError('请输入有效的文件名。', 'INVALID_PATH')
    suggestion.value = ''
    try {
      const result = await api<ForkResult>(endpoint(m) + '/fork', {
        source: f.path,
        target: target.value,
        after: after.value,
      })
      remember('after', after.value)
      if (result.after_status === 'open') opened(m)
      created.value = result
      await refresh()
      if (!result.warnings?.length && result.after_status !== 'failed') {
        close()
        notify('已创建 ' + base(result.path))
      }
    } catch (e) {
      if (e instanceof ApiError && e.suggestion) suggestion.value = stem(e.suggestion)
      throw e
    }
  })
}
function setField(changes: Partial<Model>) {
  writable(() => run(() => patch(m, changes)), m)
}
</script>

<template>
  <dialog
    ref="dialog"
    :class="{ wide: panel === 'view' }"
    aria-labelledby="dialog-title"
    @cancel.prevent="dismiss"
    @click.self="dismiss"
  >
    <div class="dialog-inner">
      <div class="dialog-title">
        <h2 id="dialog-title">{{ created ? '副本已创建' : titles[panel] }}</h2>
        <button type="button" class="icon push" aria-label="关闭" @click="dismiss" :disabled="busy">
          <X />
        </button>
      </div>
      <div v-if="error" class="warning" role="alert"><CircleAlert />{{ error }}</div>
      <template v-if="panel === 'index'">
        <p>当前是只读预览。建立索引后，就可以创建工作副本、收藏模型和编辑信息。</p>
        <div class="inset">
          <strong>{{ library.root }}</strong>
          <p>{{ library.models.length }} 个模型 · {{ projectCount }} 个工程</p>
        </div>
        <p>这一步只创建 <code>.forge3d/library.db</code>，原件和现有目录保持原样。</p>
        <footer>
          <button class="outline" @click="dismiss">继续预览</button
          ><button data-testid="confirm-index" class="primary" :disabled="busy" @click="run(buildIndex)">
            <Database :size="16" />建立索引
          </button>
        </footer>
      </template>
      <template v-else-if="panel === 'settings'">
        <div class="inset">
          <strong>{{ library.root }}</strong>
          <p>
            {{ library.indexed ? '索引已启用' : '只读预览' }} · {{ library.models.length }} 个模型 ·
            {{ projectCount }} 个工程
          </p>
        </div>
        <p>网页每 3 秒检查一次本地文件。Bambu Studio 保存后，工程信息和预览图会自动更新。</p>
        <div class="setting">
          <button class="outline" @click="library.indexed ? rebuild() : show('index')" :disabled="busy">
            <RefreshCw :size="16" />{{ library.indexed ? '重建索引' : '建立索引' }}
          </button>
          <button class="outline" :disabled="busy" @click="writable(() => show('org'))">
            <FileInput :size="16" />导入 Org 清单
          </button>
        </div>
        <p class="dim">Forge3D 0.1 · 本机运行</p>
      </template>
      <template v-else-if="panel === 'org'">
        <p>
          从「3D打印模型列表.org」补充缺少的名称和链接，写入各模型的
          model.yaml。保留已有字段，原清单保持不变。
        </p>
        <template v-if="org">
          <details
            v-for="[label, items] of [
              ['新增', org.added],
              ['跳过', org.skipped],
              ['冲突', org.conflicts],
            ] as const"
            :key="label"
            :open="label === '冲突' && !!items?.length"
          >
            <summary>{{ label }} · {{ items?.length || 0 }}</summary>
            <p v-for="item of items" :key="item">{{ item }}</p>
          </details>
        </template>
        <footer>
          <button class="outline" @click="dismiss">取消</button
          ><button class="primary" :disabled="busy || !org?.added?.length" @click="importOrg(false)">
            确认导入
          </button>
        </footer>
      </template>
      <form v-else-if="panel === 'import'" @submit.prevent="importFiles">
        <label class="dropzone" @dragover.prevent @drop.prevent="choose($event.dataTransfer?.files || null)">
          <UploadCloud :size="28" /><strong>{{
            upload.length ? '已选择 ' + upload.length + ' 个原件，点击重选' : '点此选择或拖入 3MF 文件'
          }}</strong>
          <span>支持一次导入同一模型的多个原件，共计最多 1 GiB</span>
          <input
            type="file"
            accept=".3mf"
            multiple
            @change="choose(($event.target as HTMLInputElement).files)"
          />
        </label>
        <div v-if="upload.length" class="files-chosen">
          <p v-for="u in upload" :key="u.name">{{ u.name }} · {{ size(u.size) }}</p>
        </div>
        <label>模型名称<input v-model="form.name" required placeholder="例如，暴风战斧" /></label>
        <label
          >来源链接（选填）<input type="url" v-model="form.url" placeholder="https://makerworld.com/…"
        /></label>
        <p class="dim">自动分配编号，将原件复制到新模型的 originals/ 目录。</p>
        <footer>
          <button type="button" class="outline" @click="dismiss">取消</button
          ><button class="primary" :disabled="busy || !upload.length || !form.name.trim()">
            {{ busy ? '导入中…' : '导入模型' }}
          </button>
        </footer>
      </form>
      <form v-else-if="panel === 'edit'" @submit.prevent="save">
        <label>模型名称<input v-model="form.name" required autofocus /></label>
        <div class="pair">
          <label>作者<input v-model="form.author" /></label
          ><label>分类<input v-model="form.category" list="categories" /></label>
        </div>
        <datalist id="categories">
          <option v-for="c of new Set(library.models.map((item) => item.category).filter(Boolean))" :key="c">
            {{ c }}
          </option>
        </datalist>
        <label>来源链接<input type="url" v-model="form.url" placeholder="https://" /></label>
        <label>标签<input v-model="form.tags" placeholder="用逗号分隔多个标签" /></label>
        <label
          >模型封面<select v-model="form.cover">
            <option value="">自动选择</option>
            <option v-if="m.cover && !m.files.some((f) => f.path === m.cover)" :value="m.cover">
              缺失 · {{ m.cover }}
            </option>
            <option
              v-for="item in m.files.filter((f) => f.group !== 'video')"
              :key="item.path"
              :value="item.path"
            >
              {{ item.path }}
            </option>
          </select></label
        >
        <label
          >备注<textarea v-model="form.notes" rows="3" placeholder="记录装配方式或打印注意事项"></textarea>
        </label>
        <footer>
          <button type="button" class="outline" @click="dismiss">取消</button
          ><button class="primary" :disabled="busy || !form.name.trim()">保存修改</button>
        </footer>
      </form>
      <template v-else-if="panel === 'fork'">
        <template v-if="created">
          <div class="inset"><CheckCircle2 /> {{ created.path }}</div>
          <p v-for="msg of created.warnings" :key="msg">{{ msg }}</p>
          <footer>
            <button class="outline" @click="launch(m, 'reveal', created.path)">在 Finder 中显示</button
            ><button class="primary" @click="launch(m, 'open', created.path)">打开副本</button>
          </footer>
        </template>
        <form v-else @submit.prevent="fork">
          <div class="fork-source">
            <Preview :src="media(m, f, 'cover')" :alt="f.path" />
            <div>
              <p>来源</p>
              <strong>{{ f.path }}</strong>
            </div>
          </div>
          <label
            >新文件名
            <div class="suffix">
              <input
                v-model="name"
                required
                data-testid="fork-name"
                @focus="($event.target as HTMLInputElement).select()"
                autofocus
              /><span>.3mf</span>
            </div></label
          >
          <button
            class="link"
            v-if="suggestion"
            type="button"
            @click="
              () => {
                name = suggestion
                suggestion = ''
                error = ''
              }
            "
          >
            使用建议名称 {{ suggestion }}.3mf
          </button>
          <div class="path"><FolderOpen :size="15" />{{ target }}</div>
          <fieldset>
            <legend>创建后</legend>
            <label><input type="radio" value="open" v-model="after" />用 Bambu Studio 打开</label>
            <label><input type="radio" value="reveal" v-model="after" />在 Finder 中显示</label>
            <label data-testid="after-none"><input type="radio" value="none" v-model="after" />仅创建</label>
          </fieldset>
          <p class="dim">仅复制已保存的内容。编辑副本不会影响来源文件。</p>
          <footer>
            <button type="button" class="outline" @click="dismiss">取消</button
            ><button data-testid="confirm-fork" class="primary" :disabled="busy || !name.trim()">
              {{ busy ? '正在复制…' : '创建副本' }}
            </button>
          </footer>
        </form>
      </template>
      <template v-else-if="panel === 'info'">
        <div class="inset">
          <strong>{{ f.path }}</strong>
          <p>{{ size(f.size) }} · {{ date(f.modified) }}</p>
        </div>
        <dl>
          <template v-if="f.title"
            ><dt>工程标题</dt>
            <dd>{{ f.title }}</dd></template
          >
          <template v-if="f.author"
            ><dt>作者</dt>
            <dd>{{ f.author }}</dd></template
          >
          <template v-if="f.forked_from"
            ><dt>复制自</dt>
            <dd>{{ f.forked_from }}</dd></template
          >
          <template v-if="f.plates?.length"
            ><dt>打印盘</dt>
            <dd>{{ f.plates.length }} 盘</dd></template
          >
        </dl>
        <div class="actions">
          <button v-if="f.group === 'working'" @click="launch(m, 'open', f.path)">
            <ExternalLink />用 Bambu Studio 打开
          </button>
          <button @click="launch(m, 'reveal', f.path)"><FolderOpen />在 Finder 中显示</button>
          <button
            v-if="f.group === 'working'"
            @click="setField({ preferred: m.preferred === f.path ? '' : f.path })"
          >
            <Star />{{ m.preferred === f.path ? '取消推荐' : '设为推荐文件' }}
          </button>
          <button v-if="f.pictures" @click="show('view', m, f, true)"><Image />查看作者展示图</button>
          <button v-if="project(f) && f.plates?.length" @click="show('view', m, f)">
            <Image />查看打印盘
          </button>
        </div>
      </template>
      <Viewer v-else-if="panel === 'view'" :m :f />
    </div>
  </dialog>
</template>
