<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ChevronRight, CircleAlert, PencilLine, Plus, Search, Spool as SpoolIcon, X } from 'lucide-vue-next'
import { locale, t } from './i18n'
import { busy, library } from './library'
import Preview from './Preview.vue'
import {
  advance,
  editSpool,
  expanded,
  inventory,
  loadError,
  loadInventory,
  sampleUrl,
  statusLabel,
  type Spool,
  type Status,
} from './filaments'

// Refresh with the library only while the inventory is visible.
watch(library, loadInventory, { immediate: true })
const search = ref('')
const soldOut = ref(false)
const viewer = ref<HTMLDialogElement>()
const viewedId = ref<number>()
const spools = computed(() => inventory.value?.spools ?? [])
const viewed = computed(() => spools.value.find((s) => s.id === viewedId.value))
watch(
  () => viewed.value?.image,
  (image) => {
    if (image) viewer.value?.showModal()
    else viewer.value?.close()
  },
  { flush: 'post' },
)
const broken = ref(new Set<string>())
const inStock = computed(() => spools.value.filter((s) => s.status !== 'empty').length)
const priceFormat = computed(
  () => new Intl.NumberFormat(locale.value, { minimumFractionDigits: 2, maximumFractionDigits: 2 }),
)
const purchases = computed(() => {
  const priced = spools.value.filter((s) => s.price != null)
  if (priced.length)
    return priceFormat.value.format(priced.reduce((sum, s) => sum + Math.round(s.price! * 100), 0) / 100)
})
// The label is authoritative. Show a swatch only for known names or an explicit hex color.
const colors = new Map(
  Object.entries({
    黑: 'black',
    墨黑: 'black',
    白: 'white',
    灰: 'gray',
    银: 'silver',
    红: 'red',
    蓝: 'blue',
    绿: 'green',
    黄: 'yellow',
    橙: 'orange',
    紫: 'purple',
    粉: 'pink',
    棕: 'brown',
    金: 'gold',
  }),
)
function swatch(label: string) {
  const name = label.toLowerCase().replace(/色$/, '')
  const color = colors.get(name) ?? name
  return /^(?:#[a-f0-9]{6}|[a-z]+)$/.test(color) && CSS.supports('color', color) ? color : undefined
}
interface Group {
  key: string
  product: Spool
  items: Spool[]
  counts: Record<Status, number>
}
const groups = computed(() => {
  const grouped = new Map<string, Group>()
  const term = search.value.toLowerCase().trim()
  for (const spool of spools.value) {
    const { brand, material, color, code } = spool
    if (!`${brand} ${material} ${color} ${code ?? ''}`.toLowerCase().includes(term)) continue
    const key = spool.product_id
    let group = grouped.get(key)
    if (!group) {
      group = { key, product: spool, items: [], counts: { unopened: 0, in_use: 0, empty: 0 } }
      grouped.set(key, group)
    }
    group.items.push(spool)
    group.counts[spool.status]++
  }
  return [...grouped.values()].filter((g) => !soldOut.value || g.items.length === g.counts.empty)
})
function toggle(key: string) {
  if (!expanded.value.delete(key)) expanded.value.add(key)
}
function clearFilters() {
  search.value = ''
  soldOut.value = false
}
</script>

<template>
  <section>
    <div class="heading">
      <h1>{{ t('filaments') }}</h1>
      <span v-if="inventory" class="summary">
        {{ t('stockCount', { count: inStock }) }}
        <span v-if="purchases"><b>·</b> {{ t('recordedCost', { amount: purchases }) }}</span>
      </span>
      <button class="primary push" :disabled="!inventory || busy" @click="editSpool()">
        <Plus :size="19" />{{ t('addSpools') }}
      </button>
    </div>
    <div v-if="loadError" role="alert" class="warning">
      <CircleAlert />{{ loadError }}<button class="link" @click="loadInventory">{{ t('retry') }}</button>
    </div>
    <div v-else-if="!inventory" class="empty">{{ t('loading') }}</div>
    <div v-else-if="!spools.length" class="empty">
      <SpoolIcon />
      <h2>{{ t('noSpools') }}</h2>
      <p>{{ t('spoolHint') }}</p>
    </div>
    <template v-else>
      <div class="toolbar">
        <div class="search">
          <Search :size="18" />
          <input
            v-model="search"
            :aria-label="t('searchSpools')"
            :placeholder="t('searchSpools')"
            @keydown.esc="search = ''"
          />
          <button v-if="search" class="icon" :aria-label="t('clearSearch')" @click="search = ''">
            <X :size="16" />
          </button>
        </div>
        <button
          class="outline"
          :class="{ accent: soldOut }"
          :aria-pressed="soldOut"
          @click="soldOut = !soldOut"
        >
          {{ t('outOfStock') }}
        </button>
      </div>
      <div v-if="groups.length" class="rows inventory">
        <div class="stock-grid headings dim" aria-hidden="true">
          <span>{{ t('filament') }}</span>
          <span v-for="label in statusLabel" :key="label">{{ t(label) }}</span>
        </div>
        <article v-for="{ key, product, counts, items } in groups" :key>
          <div class="group-row">
            <div class="stock-grid">
              <div class="product">
                <ChevronRight :size="17" class="dim arrow" :class="{ expanded: expanded.has(key) }" />
                <button
                  v-if="product.image && !broken.has(product.image)"
                  class="sample"
                  :aria-label="t('viewSample', { id: product.id })"
                  :title="t('viewSample', { id: product.id })"
                  @click="viewedId = product.id"
                >
                  <img
                    :src="sampleUrl(product)"
                    :alt="t('sampleImage')"
                    loading="lazy"
                    @error="broken.add(product.image)"
                  />
                </button>
                <span
                  v-else-if="swatch(product.color)"
                  class="swatch"
                  aria-hidden="true"
                  :style="{ backgroundColor: swatch(product.color) }"
                ></span>
                <SpoolIcon v-else class="dim" :size="23" />
                <button class="toggle" :aria-expanded="expanded.has(key)" @click="toggle(key)">
                  <strong>{{ product.material }} · {{ product.color }}</strong>
                  <span class="dim"
                    >{{ product.brand
                    }}<template v-if="product.code">
                      · <bdi>{{ product.code }}</bdi></template
                    ></span
                  >
                </button>
              </div>
              <span
                v-for="(label, status) in statusLabel"
                :key="status"
                class="stock-count"
                :class="{ zero: !counts[status] }"
              >
                <span>{{ t(label) }}</span>
                {{ counts[status] }}
              </span>
            </div>
            <button class="plain restock" :disabled="busy" @click="editSpool(product, true)">
              <Plus :size="16" />{{ t('restock') }}
            </button>
          </div>
          <div v-if="expanded.has(key)" class="details">
            <div class="spool" v-for="spool in items" :key="spool.id" :data-testid="'spool-' + spool.id">
              <div class="row">
                <strong>#{{ spool.id }}</strong>
                <span class="state" :class="'is-' + spool.status">{{ t(statusLabel[spool.status]) }}</span>
              </div>
              <div class="dim readings">
                <span v-if="spool.price != null">{{
                  t('purchasePrice', { price: priceFormat.format(spool.price) })
                }}</span>
                <span v-if="spool.measurement">{{ t('weighed', spool.measurement) }}</span>
              </div>
              <div class="row controls">
                <button
                  v-if="spool.status !== 'empty'"
                  class="outline"
                  :disabled="busy"
                  @click="advance(spool)"
                >
                  {{ t(spool.status === 'unopened' ? 'openSpool' : 'finishSpool') }}
                </button>
                <button
                  class="icon"
                  :aria-label="t('editSpool', { id: spool.id })"
                  :title="t('editSpool', { id: spool.id })"
                  :disabled="busy"
                  @click="editSpool(spool)"
                >
                  <PencilLine />
                </button>
              </div>
            </div>
          </div>
        </article>
      </div>
      <div v-else class="empty">
        <Search />
        <h2>{{ t('noFilaments') }}</h2>
        <button class="outline" @click="clearFilters">{{ t('clearAll') }}</button>
      </div>
    </template>
    <dialog
      ref="viewer"
      class="wide"
      aria-labelledby="sample-title"
      @close="viewedId = undefined"
      @click.self="viewer?.close()"
    >
      <div class="dialog-inner" v-if="viewed">
        <div class="dialog-title">
          <h2 id="sample-title">{{ t('sampleImage') }} · {{ viewed.material }} · {{ viewed.color }}</h2>
          <button type="button" class="icon push" :aria-label="t('close')" @click="viewer?.close()">
            <X />
          </button>
        </div>
        <div class="stage">
          <Preview :src="sampleUrl(viewed)" :alt="t('sampleImage')" />
        </div>
      </div>
    </dialog>
  </section>
</template>

<style scoped>
.inventory {
  font-variant-numeric: tabular-nums;
}
.stock-grid {
  position: relative;
  display: grid;
  align-items: center;
  grid-template-columns: minmax(0, 1fr) repeat(3, 17%);
  text-align: center;
  gap: 0;
  padding: 14px 0 14px 20px;
  width: calc(100% - 119px);
}
.headings span:first-child {
  text-align: left;
  padding-left: 26px;
}
article,
.details,
.spool + .spool {
  border-top: 1px solid var(--line);
}
.group-row,
.product,
.readings {
  display: flex;
  align-items: center;
}
.product {
  gap: 9px;
  overflow-wrap: anywhere;
}
.toggle {
  display: block;
  text-align: left;
}
.toggle::after {
  content: '';
  position: absolute;
  inset: 0;
}
.sample {
  position: relative;
  z-index: 1;
  flex: none;
  border-radius: 8px;
  background: var(--bg);
  cursor: zoom-in;
}
.sample img {
  width: 44px;
  height: 44px;
  border-radius: inherit;
}
.sample:hover {
  box-shadow: var(--ring);
}
.product strong,
.product span.dim {
  display: block;
}
.product strong {
  font-size: 16px;
}
.swatch {
  flex: none;
  width: 23px;
  height: 23px;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1px #17233326;
}
.arrow.expanded {
  transform: rotate(90deg);
}
.toggle:hover strong,
.restock {
  color: var(--accent);
}
.restock {
  margin: 0 auto;
  font-size: 13px;
}
.stock-count {
  font-weight: 600;
  font-size: 16px;
}
.stock-count span {
  position: absolute;
  clip-path: inset(50%);
}
.zero {
  font-weight: 400;
  color: var(--soft);
}
.details {
  padding: 0 20px 0 46px;
  background: #fafbfc;
}
article:last-child .details {
  border-radius: 0 0 14px 14px;
}
.spool {
  display: grid;
  grid-template-columns: minmax(135px, 20%) 1fr auto;
  align-items: center;
  padding: 11px 0;
  gap: 10px;
}
.readings {
  gap: 3px 20px;
  flex-wrap: wrap;
  overflow-wrap: anywhere;
}
.state {
  font-size: 12px;
  border-radius: 6px;
  padding: 3px 9px;
  color: #295a9c;
  background: #e7effd;
}
.is-in_use {
  color: #176646;
  background: #dff4e9;
}
.is-empty {
  color: #59616e;
  background: #eceff3;
}
.controls .outline {
  height: 34px;
  font-size: 13px;
  padding: 0 12px;
}
@media (max-width: 680px) {
  .summary span {
    display: block;
    overflow-wrap: anywhere;
  }
  article:first-of-type {
    border-top: none;
  }
  .summary b {
    display: none;
  }
  .group-row {
    position: relative;
  }
  .restock {
    position: absolute;
    top: 10px;
    right: 6px;
  }
  .headings {
    display: none;
  }
  .stock-grid {
    grid-template-columns: repeat(3, 1fr);
    width: 100%;
    padding: 14px 12px;
    gap: 12px 0;
  }
  .product {
    grid-column: 1/-1;
    padding-right: 86px;
    gap: 6px;
  }
  .stock-count {
    font-size: 14px;
  }
  .stock-count span {
    display: block;
    position: static;
    clip-path: none;
    color: var(--soft);
    font-size: 12px;
    font-weight: 400;
  }
  .details {
    padding: 0 12px;
  }
  .spool {
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px;
  }
  .spool .row {
    gap: 6px;
    flex-wrap: wrap;
  }
  .readings {
    grid-row: 2;
    grid-column: 1/-1;
    font-size: 12px;
  }
  .readings:empty {
    display: none;
  }
}
</style>
