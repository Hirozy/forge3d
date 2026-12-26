<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, reactive } from 'vue'
import {
  X,
  FolderOpen,
  CircleAlert,
  FilePlus2,
  ExternalLink,
  CheckCircle2,
  Database,
  Bot,
  RefreshCw,
  Star,
  Image,
  PencilLine,
  Trash2,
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
  coverCandidate,
  writable,
  base,
  stem,
  size,
  date,
  chooseRoot,
  usePicker,
  patch,
  launch,
  slicers,
  slicerOptions,
  media,
  project,
  notify,
  opened,
  type Model,
  type Slicer,
} from './library'
import { AppError, dispatch, type PickedFile } from './desktop'
import { version } from '../package.json'
import { t, locale } from './i18n'
import { recall, remember } from './preferences'
import Viewer from './Viewer.vue'
import Preview from './Preview.vue'
import FileUpload from './FileUpload.vue'
import AgentSetup from './AgentSetup.vue'
import SpoolForm from './SpoolForm.vue'
import { stockTitle } from './filaments'

const emit = defineEmits<{ visit: [model: Model] }>()
const dialog = ref<HTMLDialogElement>()
// Pin the version loaded when the dialog opened, even as the library refreshes.
const m = subject.value!
const f = file.value!
const titles = computed(() => ({
  index: t('dialogIndexTitle'),
  settings: t('settings'),
  agent: t('agentInit'),
  spool: stockTitle.value,
  import: t('importModel'),
  assets: t('addAttachments'),
  originals: t('addOriginals'),
  edit: t('dialogEditTitle'),
  fork: t('dialogForkTitle'),
  view: base(f?.path || ''),
  info: t('dialogFileTitle'),
  'file-notes': t(f?.notes ? 'editFileNotes' : 'addFileNotes'),
  trash: t('deleteWorking'),
  created: t('dialogCopyCreated'),
  '': '',
}))
const libraryStats = computed(() =>
  [
    t('modelCount', { count: library.value.models.length }),
    t('projectCount', { count: projectCount.value }),
  ].join(' · '),
)
const dismiss = () => {
  if (busy.value) return
  if (panel.value === 'trash' || panel.value === 'file-notes') show('info', m, f)
  else if (panel.value === 'agent') show('settings')
  else close()
}
onMounted(() => dialog.value?.showModal())
onUnmounted(() => dialog.value?.close())

const form = reactive({
  name: m?.name || '',
  author: m?.author || '',
  url: m?.url || '',
  category: m?.category || '',
  notes: m?.notes || '',
  cover: m?.cover || '',
})
// Localize the initial separator without rewriting an in-progress edit.
const editedTags = ref<string>()
const tags = computed({
  get: () => editedTags.value ?? m.tags.join(locale.value === 'zh-CN' ? '，' : ', '),
  set: (value: string) => {
    editedTags.value = value
  },
})
function save() {
  run(async () => {
    const values = {
      ...form,
      tags: Array.from(
        new Set(
          tags.value
            .split(/[,，]/)
            .map((tag) => tag.trim())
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
const upload = ref<PickedFile[]>([])
const importError = computed(() => {
  if (upload.value.some((file) => !/^.+\.3mf$/i.test(file.name))) return t('originalUnsupported')
  if (upload.value.some((file) => !file.size)) return t('assetEmpty')
  if (upload.value.reduce((size, file) => size + file.size, 0) > 2 ** 30) return t('importTooLarge')
  return ''
})
const pickOriginals =
  panel.value === 'import'
    ? usePicker('originals', (files) => {
        if (!form.name || (upload.value[0] && form.name === stem(upload.value[0].name))) {
          form.name = stem(files[0].name)
        }
        upload.value = files
      })
    : undefined
function importFiles() {
  if (importError.value || !upload.value.length) return
  run(async () => {
    const added = await dispatch<Model>({
      op: 'import',
      name: form.name.trim(),
      url: form.url.trim(),
      files: upload.value.map((file) => file.id),
    })
    await refresh()
    notify(t('dialogImported', { name: added.name }))
    emit('visit', added)
    close()
  })
}

function rebuild() {
  run(async () => {
    await refresh('rebuild')
    if (library.value.warnings?.length) throw new AppError(library.value.warnings.join(' · '), 'SCAN_WARN')
    close()
    notify(t('dialogRebuilt'))
  })
}

const name = ref('')
const savedAction = recall('after', 'open')
const after = ref(['open', 'orca', 'reveal', 'none'].includes(savedAction) ? savedAction : 'open')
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
const created = ref<ForkResult & { slicer: Slicer; retry: boolean }>()
function fork() {
  run(async () => {
    if (/[/\\]/.test(name.value) || !name.value.trim().replace(/\.3mf$/i, ''))
      throw new AppError(t('dialogInvalidName'), 'INVALID_PATH')
    suggestion.value = ''
    try {
      const choice = after.value
      const slicer = choice === 'orca' ? 'orca' : 'bambu'
      const action = choice === 'orca' ? 'open' : choice
      const result = await dispatch<ForkResult>({
        op: 'fork',
        number: m.number,
        request: {
          source: f.path,
          target: target.value,
          after: action,
          ...slicerOptions(slicer),
        },
      })
      remember('after', choice)
      if (result.after_status === 'open') opened(m)
      created.value = { ...result, slicer, retry: action === 'open' && result.after_status === 'failed' }
      await refresh()
      if (!result.warnings?.length && result.after_status !== 'failed') {
        close()
        notify(
          t(result.after_status === 'open' ? 'dialogCreatedAndOpened' : 'dialogCreated', {
            name: base(result.path),
            slicer: slicers[slicer],
          }),
        )
      }
    } catch (e) {
      if (e instanceof AppError && e.suggestion) suggestion.value = stem(e.suggestion)
      throw e
    }
  })
}
function setField(changes: Partial<Model>) {
  writable(() => run(() => patch(m, changes)), m)
}
const fileNotes = ref(f?.notes ?? '')
function saveFileNotes() {
  if (f.group !== 'working' || m.read_only) return
  run(async () => {
    const result = await dispatch<Model>({
      op: 'file_notes',
      number: m.number,
      path: f.path,
      revision: m.revision,
      notes: fileNotes.value,
    })
    await refresh()
    close()
    notify(result.warnings?.join(' · ') || t('saved'))
  })
}
function trashWorking() {
  if (panel.value !== 'trash' || f.group !== 'working' || m.read_only) return
  run(async () => {
    // Submit the exact file and metadata versions shown at confirmation.
    const result = await dispatch<{ ok: true; warnings?: string[] }>({
      op: 'trash',
      number: m.number,
      request: {
        path: f.path,
        revision: m.revision,
        modified: f.modified,
        size: f.size,
      },
    })
    await refresh()
    close()
    notify([t('trashed', { name: base(f.path) }), ...(result.warnings ?? [])].join(' · '))
  })
}
</script>

<template>
  <dialog
    ref="dialog"
    :class="{ wide: panel === 'view' }"
    aria-labelledby="dialog-title"
    :aria-describedby="panel === 'trash' ? 'trash-target trash-note' : undefined"
    :aria-busy="busy"
    @cancel.prevent="dismiss"
    @click.self="dismiss"
  >
    <div class="dialog-inner">
      <div class="dialog-title">
        <h2 id="dialog-title">{{ created ? titles.created : titles[panel] }}</h2>
        <button type="button" class="icon push" :aria-label="t('close')" @click="dismiss" :disabled="busy">
          <X />
        </button>
      </div>
      <div v-if="error" class="warning" role="alert"><CircleAlert />{{ error }}</div>
      <template v-if="panel === 'index'">
        <p>{{ t('dialogIndexIntro') }}</p>
        <div class="inset">
          <strong>{{ library.root }}</strong>
          <p>{{ libraryStats }}</p>
        </div>
        <p>{{ t('dialogIndexCreates') }} <code>.forge3d/library.db</code>{{ t('dialogIndexKeeps') }}</p>
        <footer>
          <button class="outline" @click="dismiss">{{ t('dialogKeepPreviewing') }}</button
          ><button data-testid="confirm-index" class="primary" :disabled="busy" @click="run(buildIndex)">
            <Database :size="16" />{{ t('createIndex') }}
          </button>
        </footer>
      </template>
      <template v-else-if="panel === 'settings'">
        <div class="inset">
          <strong>{{ library.root }}</strong>
          <p>{{ library.indexed ? t('dialogIndexed') : t('previewOnly') }} · {{ libraryStats }}</p>
        </div>
        <button class="outline" data-testid="choose-root" :disabled="busy" @click="chooseRoot">
          <FolderOpen :size="16" />{{ t('changeLibrary') }}
        </button>
        <p>{{ t('dialogRefreshInfo') }}</p>
        <button class="outline" @click="library.indexed ? rebuild() : show('index')" :disabled="busy">
          <RefreshCw :size="16" />{{ library.indexed ? t('dialogRebuild') : t('createIndex') }}
        </button>
        <button class="outline" data-testid="agent-init" :disabled="busy" @click="show('agent')">
          <Bot :size="17" />{{ t('agentInit') }}
        </button>
        <p class="dim">Forge3D {{ version }} · {{ t('dialogLocal') }}</p>
      </template>
      <AgentSetup v-else-if="panel === 'agent'" @back="dismiss" />
      <SpoolForm v-else-if="panel === 'spool'" />
      <form v-else-if="panel === 'import'" @submit.prevent="importFiles">
        <button
          type="button"
          class="dropzone"
          data-testid="import-files"
          :disabled="busy"
          @click="pickOriginals"
        >
          <FilePlus2 :size="28" /><strong aria-live="polite">{{
            upload.length ? t('dialogSelected', { count: upload.length }) : t('dialogChoose')
          }}</strong>
          <span>{{ t('dialogImportLimit') }}</span>
        </button>
        <div v-if="upload.length" class="files-chosen">
          <p v-for="u in upload" :key="u.id">{{ u.name }} · {{ size(u.size) }}</p>
        </div>
        <div v-if="importError" class="warning" role="alert"><CircleAlert />{{ importError }}</div>
        <label
          >{{ t('dialogModelName')
          }}<input v-model="form.name" required :placeholder="t('dialogNameExample')"
        /></label>
        <label
          >{{ t('dialogOptionalLink')
          }}<input type="url" v-model="form.url" placeholder="https://makerworld.com/…"
        /></label>
        <p class="dim">{{ t('dialogImportInfo') }}</p>
        <footer>
          <button type="button" class="outline" @click="dismiss">{{ t('cancel') }}</button
          ><button class="primary" :disabled="busy || !!importError || !upload.length || !form.name.trim()">
            {{ busy ? t('dialogImporting') : t('importModel') }}
          </button>
        </footer>
      </form>
      <FileUpload v-else-if="panel === 'assets' || panel === 'originals'" :model="m" :kind="panel" />
      <form v-else-if="panel === 'edit'" @submit.prevent="save">
        <label>{{ t('dialogModelName') }}<input v-model="form.name" required autofocus /></label>
        <div class="pair">
          <label>{{ t('author') }}<input v-model="form.author" /></label
          ><label>{{ t('category') }}<input v-model="form.category" list="categories" /></label>
        </div>
        <datalist id="categories">
          <option v-for="c of new Set(library.models.map((item) => item.category).filter(Boolean))" :key="c">
            {{ c }}
          </option>
        </datalist>
        <label
          >{{ t('dialogSourceLink') }}<input type="url" v-model="form.url" placeholder="https://"
        /></label>
        <label>{{ t('tags') }}<input v-model="tags" :placeholder="t('dialogTagsHint')" /></label>
        <label
          >{{ t('dialogModelCover')
          }}<select v-model="form.cover">
            <option value="">{{ t('dialogAutomatic') }}</option>
            <option v-if="m.cover && !m.files.some((f) => f.path === m.cover)" :value="m.cover">
              {{ t('dialogMissing', { name: m.cover }) }}
            </option>
            <option v-for="item in m.files.filter(coverCandidate)" :key="item.path" :value="item.path">
              {{ item.path }}
            </option>
          </select></label
        >
        <label
          >{{ t('notes')
          }}<textarea v-model="form.notes" rows="3" :placeholder="t('dialogNotesHint')"></textarea>
        </label>
        <footer>
          <button type="button" class="outline" @click="dismiss">{{ t('cancel') }}</button
          ><button class="primary" :disabled="busy || !form.name.trim()">{{ t('dialogSave') }}</button>
        </footer>
      </form>
      <template v-else-if="panel === 'fork'">
        <template v-if="created">
          <div class="inset"><CheckCircle2 /> {{ created.path }}</div>
          <p v-for="msg of created.warnings" :key="msg">{{ msg }}</p>
          <footer class="retry-actions">
            <button class="outline" @click="launch(m, 'reveal', created.path)">{{ t('revealFile') }}</button
            ><button
              class="primary"
              data-testid="retry-open"
              @click="launch(m, 'open', created.path, created.slicer)"
            >
              {{ t(created.retry ? 'dialogRetryOpen' : 'openIn', { slicer: slicers[created.slicer] }) }}
            </button>
          </footer>
        </template>
        <form v-else @submit.prevent="fork">
          <div class="fork-source">
            <Preview :src="media(m, f, 'cover')" :alt="f.path" />
            <div>
              <p>{{ t('dialogSource') }}</p>
              <strong>{{ f.path }}</strong>
            </div>
          </div>
          <label
            >{{ t('dialogFileName') }}
            <div class="suffix">
              <input
                v-model="name"
                required
                data-testid="fork-name"
                aria-describedby="fork-destination"
                @focus="($event.target as HTMLInputElement).select()"
                autofocus
              /><span aria-hidden="true">.3mf</span>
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
            {{ t('dialogSuggestion', { name: suggestion + '.3mf' }) }}
          </button>
          <div class="path" id="fork-destination"><FolderOpen :size="15" />{{ target }}</div>
          <fieldset class="after-actions" :disabled="busy">
            <legend>{{ t('dialogAfter') }}</legend>
            <label v-for="(label, slicer) in slicers" :key="slicer" :data-testid="'after-' + slicer">
              <input
                type="radio"
                name="after"
                :value="slicer === 'bambu' ? 'open' : slicer"
                v-model="after"
              />
              {{ t('openIn', { slicer: label }) }}
            </label>
            <label
              ><input type="radio" name="after" value="reveal" v-model="after" />{{ t('revealFile') }}</label
            >
            <label data-testid="after-none"
              ><input type="radio" name="after" value="none" v-model="after" />{{ t('dialogOnly') }}</label
            >
          </fieldset>
          <p class="dim">{{ t('dialogForkInfo') }}</p>
          <footer>
            <button type="button" class="outline" @click="dismiss">{{ t('cancel') }}</button
            ><button data-testid="confirm-fork" class="primary" :disabled="busy || !name.trim()">
              {{ busy ? t('dialogCopying') : t('dialogCreateCopy') }}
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
            ><dt>{{ t('dialogProjectTitle') }}</dt>
            <dd>{{ f.title }}</dd></template
          >
          <template v-if="f.author"
            ><dt>{{ t('author') }}</dt>
            <dd>{{ f.author }}</dd></template
          >
          <template v-if="f.forked_from"
            ><dt>{{ t('dialogCopiedFrom') }}</dt>
            <dd>{{ f.forked_from }}</dd></template
          >
          <template v-if="f.plates?.length"
            ><dt>{{ t('dialogPlates') }}</dt>
            <dd>{{ t('plateCount', { count: f.plates.length }) }}</dd></template
          >
          <template v-if="f.group === 'working' && f.notes">
            <dt>{{ t('fileNotes') }}</dt>
            <dd class="file-notes">{{ f.notes }}</dd>
          </template>
        </dl>
        <div class="actions">
          <template v-if="f.group === 'working'">
            <button
              v-for="(label, slicer) in slicers"
              :key="slicer"
              @click="launch(m, 'open', f.path, slicer)"
            >
              <ExternalLink />{{ t('openIn', { slicer: label }) }}
            </button>
          </template>
          <button @click="launch(m, 'reveal', f.path)"><FolderOpen />{{ t('revealFile') }}</button>
          <button
            v-if="f.group === 'working'"
            data-testid="edit-file-notes"
            :disabled="busy || m.read_only"
            :title="m.read_only ? t('readOnly') : undefined"
            @click="writable(() => show('file-notes', m, f), m)"
          >
            <PencilLine />{{ titles['file-notes'] }}
          </button>
          <button
            v-if="f.group === 'working'"
            @click="setField({ preferred: m.preferred === f.path ? '' : f.path })"
          >
            <Star />{{ m.preferred === f.path ? t('dialogRemovePreference') : t('dialogPrefer') }}
          </button>
          <button v-if="f.pictures" @click="show('view', m, f, true)">
            <Image />{{ t('dialogPictures') }}
          </button>
          <button v-if="project(f) && f.plates?.length" @click="show('view', m, f)">
            <Image />{{ t('dialogViewPlates') }}
          </button>
          <div v-if="f.group === 'working'" class="trash-option">
            <button
              type="button"
              data-testid="trash-working"
              :disabled="busy || m.read_only"
              :title="m.read_only ? t('readOnly') : undefined"
              @click="writable(() => show('trash', m, f), m)"
            >
              <Trash2 />{{ t('deleteWorking') }}
            </button>
          </div>
        </div>
      </template>
      <form v-else-if="panel === 'file-notes' && f.group === 'working'" @submit.prevent="saveFileNotes">
        <div class="inset">
          <strong
            ><bdi>{{ f.path }}</bdi></strong
          >
        </div>
        <label>
          {{ t('fileNotes') }}
          <textarea
            v-model="fileNotes"
            data-testid="file-notes"
            :placeholder="t('fileNotesHint')"
            :disabled="busy"
            rows="5"
            autofocus
          ></textarea>
        </label>
        <p v-if="f.notes" class="dim">{{ t('clearFileNotes') }}</p>
        <footer>
          <button type="button" class="outline" :disabled="busy" @click="dismiss">{{ t('cancel') }}</button>
          <button
            class="primary"
            data-testid="save-file-notes"
            :disabled="busy || fileNotes === (f.notes ?? '')"
          >
            {{ t('dialogSave') }}
          </button>
        </footer>
      </form>
      <template v-else-if="panel === 'trash' && f.group === 'working'">
        <div class="inset" id="trash-target">
          <strong
            ><bdi>{{ f.path }}</bdi></strong
          >
          <p>{{ size(f.size) }} · {{ date(f.modified) }}</p>
        </div>
        <div id="trash-note">
          <p>{{ t('trashHint') }}</p>
          <p v-if="m.preferred === f.path">{{ t('trashPreferred') }}</p>
          <p v-if="m.cover === f.path">{{ t('trashCover') }}</p>
          <p v-if="f.notes">{{ t('trashFileNotes') }}</p>
        </div>
        <footer class="trash-actions">
          <button
            type="button"
            class="outline"
            data-testid="cancel-trash"
            autofocus
            :disabled="busy"
            @click="dismiss"
          >
            {{ t('cancel') }}
          </button>
          <button
            type="button"
            class="primary"
            data-testid="confirm-trash"
            :disabled="busy"
            @click="trashWorking"
          >
            <Trash2 :size="16" />{{ t('moveToTrash') }}
          </button>
        </footer>
      </template>
      <Viewer v-else-if="panel === 'view'" :m :f />
    </div>
  </dialog>
</template>
