import { ref, watch } from 'vue'
import { messages } from './messages'
import { dialogMessages } from './dialogMessages'
import { recall, remember } from './preferences'

type Locale = 'en' | 'zh-CN'
const catalog = { ...messages, ...dialogMessages } as const satisfies Record<
  string,
  readonly [string, string]
>

function initialLocale(): Locale {
  const saved = recall('locale')
  if (saved === 'en' || saved === 'zh-CN') return saved
  return /^zh(-|$)/i.test(navigator.language) ? 'zh-CN' : 'en'
}

export const locale = ref<Locale>(initialLocale())
watch(locale, (next) => remember('locale', next))

export function t(key: keyof typeof catalog, params: Record<string, string | number> = {}): string {
  const text = catalog[key][locale.value === 'en' ? 0 : 1]
  const [one, many] = text.split(' | ')
  const template = many && params.count !== 1 ? many : one
  return template.replace(/\{(\w+)\}/g, (match, name) => String(params[name] ?? match))
}
