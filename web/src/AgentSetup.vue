<script setup lang="ts">
import { computed, onMounted, shallowRef } from 'vue'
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
const changes = computed(() =>
  report.value?.files.some((f) => f.status === 'create' || f.status === 'update'),
)
const conflict = computed(() => report.value?.files.some((f) => f.status === 'conflict'))
const endpoint = '/agent/init'

function preview() {
  run(async () => {
    report.value = undefined
    report.value = await api<AgentReport>(endpoint)
  })
}
onMounted(preview)

function apply() {
  if (!report.value || !changes.value || error.value) return
  const { revision } = report.value
  run(async () => {
    report.value = await api<AgentReport>(endpoint, { revision })
  })
}
</script>

<template>
  <p>{{ t('agentIntro') }}</p>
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
    <code><Terminal :size="14" />forge3d agent init</code>
    <button class="outline" data-testid="back-to-settings" :disabled="busy" @click="$emit('back')">
      {{ changes && !error ? t('cancel') : t('agentBack') }}
    </button>
    <button v-if="error" class="primary" data-testid="retry-agent-preview" :disabled="busy" @click="preview">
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
