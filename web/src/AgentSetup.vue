<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue'
import { CheckCircle2, CircleAlert, RefreshCw, Terminal } from 'lucide-vue-next'
import { api, busy, error, run } from './library'
import { t } from './i18n'

defineEmits<{ back: [] }>()
const statuses = {
  create: 'agentCreate',
  update: 'agentUpdate',
  created: 'agentCreated',
  updated: 'agentUpdated',
  unchanged: 'agentUnchanged',
  conflict: 'agentConflict',
} as const
interface AgentReport {
  workspace: string
  root: string
  executable: string
  revision: string
  files: { path: string; status: keyof typeof statuses }[]
}
const report = shallowRef<AgentReport>()
const force = ref(false)
const changes = computed(() =>
  report.value?.files.some((f) => f.status === 'create' || f.status === 'update'),
)
const conflict = computed(() => report.value?.files.some((f) => f.status === 'conflict'))
const endpoint = '/agent/init'

function preview(nextForce = force.value) {
  run(async () => {
    force.value = nextForce
    report.value = undefined
    report.value = await api<AgentReport>(nextForce ? endpoint + '?force=true' : endpoint)
  })
}
onMounted(() => preview())

function apply() {
  if (!report.value || !changes.value || error.value) return
  const { revision } = report.value
  run(async () => {
    report.value = await api<AgentReport>(endpoint, { revision, force: force.value })
    // A forced rewrite is an explicit choice for one run only.
    force.value = false
  })
}
</script>

<template>
  <p>{{ t('agentIntro') }}</p>
  <div>
    <div class="agent-options">
      <label>
        <input
          type="checkbox"
          data-testid="agent-force"
          :checked="force"
          :disabled="busy"
          :aria-describedby="force ? 'agent-force-hint' : undefined"
          @change="preview(($event.target as HTMLInputElement).checked)"
        />
        {{ t('agentForce') }}
      </label>
      <button
        v-if="!error"
        class="link"
        data-testid="reload-agent-preview"
        :disabled="busy"
        @click="preview()"
      >
        <RefreshCw :size="14" />{{ t('agentRefresh') }}
      </button>
    </div>
    <div v-if="force" class="warning" id="agent-force-hint" data-testid="agent-force-hint">
      <CircleAlert />{{ t('agentForceHint') }}
    </div>
  </div>
  <p v-if="!report && busy" role="status">{{ t('loading') }}</p>
  <template v-if="report && !error">
    <dl class="inset agent-paths" data-testid="agent-paths">
      <dt>{{ t('agentWorkspace') }}</dt>
      <dd>
        <bdi>{{ report.workspace }}</bdi>
      </dd>
      <dt>{{ t('library') }}</dt>
      <dd>
        <bdi>{{ report.root }}</bdi>
      </dd>
      <dt>{{ t('agentExecutable') }}</dt>
      <dd>
        <bdi>{{ report.executable }}</bdi>
      </dd>
    </dl>
    <ul class="agent-files" data-testid="agent-files">
      <li v-for="file in report.files" :key="file.path" :data-status="file.status">
        <code>{{ file.path }}</code>
        <span>{{ t(statuses[file.status]) }}</span>
      </li>
    </ul>
    <div v-if="conflict" class="warning" role="status" data-testid="agent-conflict">
      <CircleAlert />{{ t('agentSkip') }}
    </div>
    <div v-else-if="!changes" class="agent-ready" role="status" data-testid="agent-ready">
      <CheckCircle2 :size="17" />{{ t('agentReady') }}
    </div>
  </template>
  <footer class="agent-footer">
    <code data-testid="agent-command"
      ><Terminal :size="14" />forge3d agent init{{ force ? ' --force' : '' }}</code
    >
    <button class="outline" data-testid="back-to-settings" :disabled="busy" @click="$emit('back')">
      {{ changes && !error ? t('cancel') : t('agentBack') }}
    </button>
    <button
      v-if="error"
      class="primary"
      data-testid="retry-agent-preview"
      :disabled="busy"
      @click="preview()"
    >
      <RefreshCw :size="16" />{{ t('agentRetry') }}
    </button>
    <button
      v-else-if="changes"
      class="primary"
      data-testid="confirm-agent-init"
      :disabled="busy"
      @click="apply"
    >
      {{ t('agentConfirm') }}
    </button>
  </footer>
</template>
