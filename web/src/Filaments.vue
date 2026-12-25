<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  ChevronRight,
  CircleAlert,
  Info,
  Trash2,
  PencilLine,
  Plus,
  Search,
  Spool as SpoolIcon,
  X,
} from 'lucide-vue-next'
import { locale, t } from './i18n'
import { busy, library } from './library'
import FilamentDetails from './FilamentDetails.vue'
import {
  advance,
  stockForm,
  inventory,
  loadError,
  loadInventory,
  sampleUrl,
  statusLabel,
  type Product,
  type Status,
} from './filaments'

// Refresh with the library only while the inventory is visible.
watch(library, loadInventory, { immediate: true })
const search = ref('')
const soldOut = ref(false)
const material = ref('')
const viewedId = ref<string>()
const products = computed(() => inventory.value?.products ?? [])
const spools = computed(() => products.value.flatMap((p) => p.spools))
const viewed = computed(() => products.value.find((p) => p.product_id === viewedId.value))
const materials = computed(() => {
  const options = new Map<string, string>()
  for (const { material: name } of products.value) options.set(name.toLowerCase(), name)
  return [...options].sort((a, b) => a[1].localeCompare(b[1], locale.value))
})
watch(materials, (options) => {
  if (inventory.value && !options.some(([key]) => key === material.value)) material.value = ''
})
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
const groups = computed(() => {
  const term = search.value.toLowerCase().trim()
  return products.value.flatMap((product) => {
    if (material.value && product.material.toLowerCase() !== material.value) return []
    const { brand, color, code, spools } = product
    if (!`${brand} ${product.material} ${color} ${code ?? ''}`.toLowerCase().includes(term)) return []
    const counts: Record<Status, number> = { unopened: 0, in_use: 0, empty: 0 }
    for (const spool of spools) counts[spool.status]++
    if (soldOut.value && counts.empty !== spools.length) return []
    return [{ product, counts }]
  })
})
const expanded = ref<string>()
const visibleSpools = computed(() => {
  const items = products.value.find((p) => p.product_id === expanded.value)?.spools ?? []
  return [...items].sort((a, b) => Number(a.status === 'empty') - Number(b.status === 'empty'))
})
function toggle(product: Product) {
  expanded.value = expanded.value === product.product_id ? undefined : product.product_id
}
function clearFilters() {
  search.value = ''
  soldOut.value = false
  material.value = ''
}
</script>

<template>
  <section>
    <div class="heading">
      <h1>{{ t('filaments') }}</h1>
      <span v-if="inventory" class="summary">
        {{ t('productCount', { count: products.length }) }} · {{ t('stockCount', { count: inStock }) }}
        <span v-if="purchases"><b>·</b> {{ t('recordedCost', { amount: purchases }) }}</span>
      </span>
      <button class="primary push" :disabled="!inventory || busy" @click="stockForm({ mode: 'add' })">
        <Plus :size="19" />{{ t('addSpools') }}
      </button>
    </div>
    <div v-if="loadError" role="alert" class="warning">
      <CircleAlert />{{ loadError }}<button class="link" @click="loadInventory">{{ t('retry') }}</button>
    </div>
    <div v-else-if="!inventory" class="empty">{{ t('loading') }}</div>
    <div v-else-if="!products.length" class="empty">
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
        <select v-model="material" class="material-filter" :aria-label="t('filterMaterial')">
          <option value="">{{ t('allMaterials') }}</option>
          <option v-for="[key, label] in materials" :key :value="key">{{ label }}</option>
        </select>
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
        <article
          v-for="{ product, counts } in groups"
          :key="product.product_id"
          :data-testid="'product-' + product.product_id"
        >
          <div class="group-row">
            <div class="stock-grid">
              <div class="product">
                <ChevronRight
                  :size="17"
                  class="dim arrow"
                  :class="{ expanded: expanded === product.product_id }"
                />
                <button
                  v-if="product.image && !broken.has(product.image)"
                  class="sample"
                  :aria-label="t('viewSample')"
                  :title="t('viewSample')"
                  @click="viewedId = product.product_id"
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
                <button
                  class="toggle"
                  :aria-expanded="expanded === product.product_id"
                  @click="toggle(product)"
                >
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
            <div class="row product-actions">
              <button
                class="plain view-details"
                :aria-label="t('filamentDetails')"
                :title="t('filamentDetails')"
                @click="viewedId = product.product_id"
              >
                <Info :size="16" /><span>{{ t('showDetails') }}</span>
              </button>
              <button class="plain restock" :disabled="busy" @click="stockForm({ mode: 'restock', product })">
                <Plus :size="16" />{{ t('restock') }}
              </button>
              <button
                class="icon"
                :aria-label="t('editProduct')"
                :title="t('editProduct')"
                :disabled="busy"
                @click="stockForm({ mode: 'product', product })"
              >
                <PencilLine />
              </button>
            </div>
          </div>
          <div v-if="expanded === product.product_id" class="details">
            <div
              v-for="spool in visibleSpools"
              :key="spool.id"
              class="spool"
              :class="{ depleted: spool.status === 'empty' }"
              :data-testid="'spool-' + spool.id"
            >
              <div class="row">
                <strong>{{ t('spoolNumber', { id: spool.id }) }}</strong>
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
                  @click="stockForm({ mode: 'spool', spool })"
                >
                  <PencilLine />
                </button>
                <button
                  class="icon delete-spool"
                  :aria-label="t('deleteSpool', { id: spool.id })"
                  :title="t('deleteSpool', { id: spool.id })"
                  :disabled="busy"
                  @click="stockForm({ mode: 'delete', product, spool })"
                >
                  <Trash2 />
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
    <FilamentDetails v-if="viewed" :product="viewed" @close="viewedId = undefined" />
  </section>
</template>

<style scoped>
.inventory {
  font-variant-numeric: tabular-nums;
}
.material-filter {
  width: min(210px, 28vw);
  text-overflow: ellipsis;
}
.delete-spool:hover {
  color: #b6342b;
  background: #fff3f1;
}
.controls {
  gap: 4px;
}
.stock-grid {
  position: relative;
  display: grid;
  align-items: center;
  grid-template-columns: minmax(0, 1fr) repeat(3, 17%);
  text-align: center;
  gap: 0;
  padding: 14px 0 14px 20px;
  width: calc(100% - 214px);
}
.headings span:first-child {
  text-align: left;
  padding-left: 26px;
}
article,
.details {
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
.product-actions {
  margin-left: auto;
  margin-right: 12px;
  gap: 4px;
}
.view-details,
.restock {
  font-size: 13px;
  padding: 0 8px;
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
  overflow: hidden;
  background: #fafbfc;
}
article:last-child .details {
  border-radius: 0 0 14px 14px;
}
.spool {
  display: grid;
  grid-template-columns: minmax(177px, auto) 1fr auto;
  align-items: center;
  padding: 11px 20px 11px 46px;
  gap: 10px;
}
.spool + .spool {
  border-top: 1px solid var(--line);
}
.spool.depleted {
  background: #f0f2f5;
  color: #626b78;
}
.depleted .readings {
  color: inherit;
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
  background: #e1e5ea;
}
.controls .outline {
  height: 34px;
  font-size: 13px;
  padding: 0 12px;
}
@media (max-width: 680px) {
  .material-filter {
    flex: 1;
  }
  .view-details span,
  .restock svg {
    display: none;
  }
  .sample img {
    width: 36px;
    height: 36px;
  }
  .view-details {
    width: 32px;
  }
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
  .product-actions {
    position: absolute;
    margin-right: 0;
    gap: 0;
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
    padding-right: 130px;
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
  .spool {
    padding: 11px 12px;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px;
  }
  .spool .row {
    gap: 6px;
    flex-wrap: wrap;
  }
  .spool .controls {
    gap: 1px;
    flex-wrap: nowrap;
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
