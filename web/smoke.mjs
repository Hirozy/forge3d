// Run after building the embedded UI and binary: node web/smoke.mjs [screenshot-dir]
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { access, copyFile, mkdir, mkdtemp, readFile, rename, rm, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import { strToU8, zipSync } from 'fflate'
import { chromium } from 'playwright-core'

const windows = process.platform === 'win32'
const binary = fileURLToPath(new URL(windows ? '../forge3d.exe' : '../forge3d', import.meta.url))
const shots = process.argv[2] && resolve(process.argv[2])
const scratch = await mkdtemp(join(tmpdir(), 'forge3d-smoke-'))
const root = join(scratch, 'models')
const model = join(root, '034.暴风战斧')
const original = join(model, 'Stormbreaker + V2.3mf')
const db = join(root, '.forge3d', 'library.db')
const pixel = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
  'base64',
)

async function fixture() {
  // Exercise launch failures without touching installed applications or user settings.
  const config = join(scratch, '.config', 'forge3d')
  await mkdir(config, { recursive: true })
  await writeFile(
    join(config, 'config.yaml'),
    'bambu_studio: ~/MissingBambu/Studio\norca_slicer: ~/MissingOrca/OrcaSlicer\n',
  )
  const types = `<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
    <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
    <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
    <Default Extension="png" ContentType="image/png"/>
  </Types>`
  const relations = `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
    <Relationship Target="/3D/3dmodel.model" Id="m" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
  </Relationships>`
  const mesh = `<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" unit="millimeter">
    <resources><object id="1" type="model"><mesh>
      <vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/><vertex x="0" y="0" z="1"/></vertices>
      <triangles><triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/><triangle v1="0" v2="3" v3="2"/><triangle v1="1" v2="2" v3="3"/></triangles>
    </mesh></object></resources><build><item objectid="1"/></build>
  </model>`
  await mkdir(model, { recursive: true })
  await writeFile(
    original,
    zipSync({
      '[Content_Types].xml': strToU8(types),
      '_rels/.rels': strToU8(relations),
      '3D/3dmodel.model': strToU8(mesh),
      'Metadata/plate_1.png': pixel,
    }),
  )
  const second = join(root, '002.Scraper')
  await mkdir(join(second, 'working'), { recursive: true })
  await copyFile(original, join(second, 'working', 'Scraper.3mf'))
  await writeFile(join(second, 'model.yaml'), 'name: 刮刀\nurl: https://example.com/item#profileId-3\n')
}

// Discover the ephemeral port from this process only. Never attach to an
// already running instance, which could be serving the user's real library.
function start() {
  const child = spawn(binary, ['--root', root, 'serve', '--port', '0'], {
    cwd: scratch,
    env: { ...process.env, HOME: scratch, USERPROFILE: scratch },
    stdio: ['ignore', 'ignore', 'pipe'],
  })
  const closed = new Promise((resolve) => child.once('close', resolve))
  const url = new Promise((resolve, reject) => {
    let log = ''
    const timer = setTimeout(() => reject(new Error('Server startup timed out. ' + log)), 15000)
    const onData = (chunk) => {
      log += chunk
      const match = log.match(/http:\/\/127\.0\.0\.1:\d+\//)
      if (match) {
        clearTimeout(timer)
        child.stderr.off('data', onData)
        resolve(match[0])
      }
    }
    child.stderr.setEncoding('utf8').on('data', onData)
    child.once('error', reject)
    child.once('close', (code) => {
      clearTimeout(timer)
      reject(new Error(`Server exited (${code}). ${log}`))
    })
  })
  return {
    url,
    async stop() {
      if (child.pid && child.exitCode === null && child.signalCode === null) child.kill('SIGTERM')
      const timer = setTimeout(() => child.kill('SIGKILL'), 12000)
      try {
        await closed
      } finally {
        clearTimeout(timer)
      }
    },
  }
}

async function checkLayout(page, name) {
  for (const [device, width, height] of [
    ['mobile', 390, 844],
    ['desktop', 1440, 960],
  ]) {
    await page.setViewportSize({ width, height })
    const overflow = await page.evaluate(async () => {
      await document.fonts.ready
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      return Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - innerWidth
    })
    if (shots) await page.screenshot({ path: join(shots, name + '-' + device + '.png'), fullPage: true })
    assert(overflow <= 2, `${name} ${device} overflows by ${overflow}px`)
  }
}

async function checkLanguages(page, url) {
  const ui = (id) => page.getByTestId(id)
  const errors = []
  page.on('pageerror', (err) => errors.push(err.message))
  page.setDefaultTimeout(8000)
  await page.goto(url)
  await ui('model-034').waitFor()
  assert.equal(await page.title(), 'Forge3D · Library')
  assert.equal(await page.locator('.search kbd').textContent(), windows ? 'Ctrl K' : '⌘ K')
  assert.equal(await page.locator('html').getAttribute('lang'), 'en')
  assert.match(await page.locator('.summary').innerText(), /2 models · 2 projects/)
  await ui('model-034').getByText('1 original', { exact: true }).waitFor()
  await ui('model-034').getByText('0 working files', { exact: true }).waitFor()
  await ui('model-002').getByText('刮刀', { exact: true }).waitFor()
  await page.getByRole('button', { name: 'Library settings' }).click()
  const settings = page.getByRole('dialog', { name: 'Library settings' })
  await settings.getByRole('button', { name: 'Build index' }).waitFor()
  assert.equal(await settings.getByRole('button', { name: /Import Org/i }).count(), 0)
  await settings.getByRole('button', { name: 'Set up agents' }).click()
  await ui('confirm-agent-init').waitFor()
  assert.equal(await ui('agent-files').locator('[data-status=create]').count(), 4)
  await checkLayout(page, 'agent-preview-en')
  await page.keyboard.press('Escape')
  await settings.waitFor()
  await assert.rejects(access(join(root, 'AGENTS.md')), { code: 'ENOENT' })
  await settings.getByRole('button', { name: 'Close' }).click()
  await settings.waitFor({ state: 'hidden' })
  await checkLayout(page, 'gallery-en')
  await page.getByRole('link', { name: 'Filaments' }).click()
  await page.getByRole('button', { name: 'Add spools' }).click()
  await ui('confirm-index').waitFor()
  await page.keyboard.press('Escape')
  await assert.rejects(access(join(root, 'Filaments')), { code: 'ENOENT' })
  await page.getByRole('link', { name: 'Library', exact: true }).click()
  await ui('model-002').click()
  await page.locator('.filename').click()
  await page.getByRole('button', { name: 'Add change notes' }).click()
  await page.getByRole('heading', { name: 'Build library index' }).waitFor()
  await page.keyboard.press('Escape')
  await page.locator('.filename').click()
  await page.getByRole('button', { name: 'Delete working file' }).click()
  await page.getByRole('heading', { name: 'Build library index' }).waitFor()
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: 'Add originals' }).click()
  await page.getByRole('heading', { name: 'Build library index' }).waitFor()
  await assert.rejects(access(join(root, '002.Scraper', 'originals')), { code: 'ENOENT' })
  await page.keyboard.press('Escape')
  await page.getByRole('link', { name: 'Library', exact: true }).first().click()
  await ui('search').fill('暴风')
  await page.getByRole('button', { name: 'Filters' }).click()
  await page.getByLabel('Project status').selectOption('original')
  await page.getByRole('button', { name: 'Show 1 model', exact: true }).click()
  const translated = page.waitForResponse(
    (r) => r.url().endsWith('/api/v1/models') && r.request().headers()['accept-language'] === 'zh-CN',
  )
  await ui('language').selectOption('zh-CN')
  assert.equal((await translated).headers()['content-language'], 'zh-CN')
  assert.equal(await ui('search').inputValue(), '暴风')
  assert.equal(await ui('search').getAttribute('placeholder'), '搜索模型、编号、作者或标签')
  await page.getByRole('button', { name: '筛选 1' }).waitFor()
  assert.equal(await ui('model-002').count(), 0)
  await ui('model-034').click()
  await ui('fork').waitFor()
  await page
    .getByRole('button', { name: windows ? '在文件资源管理器中显示' : '在 Finder 中显示' })
    .first()
    .waitFor()
  await page.reload()
  await page.getByRole('heading', { name: '原始文件' }).waitFor()
  assert.equal(await page.locator('html').getAttribute('lang'), 'zh-CN')
  await ui('language').selectOption('en')
  await page.getByRole('heading', { name: 'Original files' }).waitFor()
  await page
    .getByRole('button', { name: windows ? 'Show in File Explorer' : 'Show in Finder' })
    .first()
    .waitFor()
  await page.getByRole('heading', { name: '暴风战斧' }).waitFor()
  await page.getByText('1 plate', { exact: true }).waitFor()
  await checkLayout(page, 'detail-en')
  await ui('add-assets').click()
  await page.getByRole('heading', { name: 'Build library index' }).waitFor()
  await assert.rejects(access(join(model, 'assets')), { code: 'ENOENT' })
  assert.deepEqual(errors, [])
  await page.close()
}

// The user's agent runs independently of the web server and writes to the same library.
async function attachSamples(productId, paths) {
  const child = spawn(binary, ['--root', root, 'mcp'], {
    cwd: scratch,
    env: { ...process.env, HOME: scratch, USERPROFILE: scratch },
    stdio: ['pipe', 'pipe', 'inherit'],
    timeout: 15000,
  })
  const closed = once(child, 'close')
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
  let id = 0
  const send = (message) => child.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...message }) + '\n')
  async function request(method, params) {
    send({ id: ++id, method, params })
    while (true) {
      const { value: line, done } = await lines.next()
      if (done) assert.fail('MCP exited without responding to ' + method)
      const response = JSON.parse(line)
      if (response.id !== id) continue
      assert(!response.error && !response.result.isError, line)
      return response.result
    }
  }
  try {
    await request('initialize', {
      protocolVersion: '2025-06-18',
      capabilities: {},
      clientInfo: { name: 'smoke', version: '1' },
    })
    send({ method: 'notifications/initialized' })
    const { structuredContent: stock } = await request('tools/call', {
      name: 'list_filaments',
      arguments: {},
    })
    const { structuredContent: saved } = await request('tools/call', {
      name: 'update_filament',
      arguments: { revision: stock.revision, id: productId, image_paths: paths },
    })
    assert.equal(saved.products.find((p) => p.product_id === productId).images.length, paths.length)
  } finally {
    child.stdin.end()
    await closed
  }
}

async function checkFilaments(page, url) {
  const errors = []
  page.on('pageerror', (err) => errors.push(err.message))
  page.setDefaultTimeout(8000)
  const dialog = page.getByRole('dialog')
  const first = page.getByTestId('spool-1')
  const button = (name) => page.getByRole('button', { name, exact: true })
  const submit = () => dialog.locator('button[type=submit]').click()
  const api = url + 'api/v1/filaments'
  const stock = async () => (await page.request.get(api)).json()
  const picker = dialog.getByTestId('spool-image')
  const sample = dialog.locator('.sample-preview img')
  const photo = { name: '示例图.png', mimeType: 'image/png', buffer: pixel }
  await page.goto(url + '#filaments')
  await button('Add spools').click()
  await dialog.getByLabel('Brand').fill('Bambu Lab')
  await dialog.getByLabel('Material').fill('PLA Matte')
  await dialog.getByLabel('Color').fill('墨黑')
  await dialog.getByLabel('Filament code').fill('00123')
  await dialog.getByLabel('Quantity').fill('2')
  await dialog.getByLabel('Price per spool').fill('68.50')
  await picker.setInputFiles(photo)
  await sample.evaluate((image) => image.decode())
  await submit()
  const toggle = page.getByRole('button', { name: /PLA Matte.*00123/ })
  await toggle.waitFor()
  const initial = (await stock()).products
  assert.equal(initial.length, 1)
  const productId = initial[0].product_id
  assert.match(productId, /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/)
  const productDir = join(root, 'Filaments', productId)
  const product = page.getByTestId('product-' + productId)
  const spoolOrder = () => product.locator('.spool').evaluateAll((rows) => rows.map((r) => r.dataset.testid))
  const rowColor = (row) => row.evaluate((el) => getComputedStyle(el).backgroundColor)
  const second = page.getByTestId('spool-2')
  const editProduct = () => product.getByRole('button', { name: '编辑耗材', exact: true }).click()
  const rows = page.locator('.inventory article')
  assert.equal(await rows.count(), 1)
  assert.equal(await product.locator('.spool').count(), 0)
  await access(join(productDir, 'filament.yaml'))
  assert.equal(initial[0].image, `Filaments/${productId}/sample.png`)
  assert.deepEqual(initial[0].images, [initial[0].image])
  assert.deepEqual(await readFile(join(productDir, 'sample.png')), pixel)
  assert.equal(initial[0].code, '00123')
  assert.equal(initial[0].spools.length, 2)
  assert(initial[0].spools.every((s) => !s.image && !s.brand && !s.code))
  await button('View sample image').click()
  await dialog.locator('.stage img').evaluate((image) => image.decode())
  await page.keyboard.press('Escape')
  await toggle.click()
  assert.deepEqual(await spoolOrder(), ['spool-1', 'spool-2'])
  await second.getByRole('button', { name: 'Edit spool #2' }).click()
  assert.equal(await dialog.getByLabel('Spool status').inputValue(), 'unopened')
  await page.keyboard.press('Escape')
  await first.getByRole('button', { name: 'Open spool' }).click()
  await button('Mark empty').waitFor()
  await second.getByRole('button', { name: 'Open spool' }).waitFor()
  await button('Edit spool #1').click()
  assert.equal(await dialog.getByLabel('Filament code').count(), 0)
  assert.equal(await picker.count(), 0)
  await dialog.getByLabel('Net filament weight').fill('245')
  await dialog.getByLabel('Date weighed').fill('2025-03-19')
  await checkLayout(page, 'weigh-spool-en')
  await submit()
  await first.getByText('Weighed 245 g on 2025-03-19').waitFor()
  await button('Edit filament').click()
  await dialog.getByRole('group', { name: 'Product details' }).waitFor()
  assert.equal(await dialog.getByLabel('Spool status').count(), 0)
  assert.equal(await dialog.getByLabel('Filament code').inputValue(), '00123')
  const photos = await page.evaluate(() =>
    [32, 48].map((size) => {
      const canvas = document.createElement('canvas')
      canvas.width = canvas.height = size
      const ctx = canvas.getContext('2d')
      ctx.fillStyle = size === 32 ? '#344155' : '#e07832'
      ctx.fillRect(0, 0, size, size)
      return canvas.toDataURL().split(',')[1]
    }),
  )
  await button('Remove image 1').click()
  await picker.setInputFiles(
    photos.map((data, i) => ({ ...photo, name: 'sample' + i + '.png', buffer: Buffer.from(data, 'base64') })),
  )
  assert.equal(await sample.count(), 2)
  await sample.last().evaluate((image) => image.decode())
  await checkLayout(page, 'edit-product-en')
  await submit()
  await dialog.waitFor({ state: 'hidden' })
  await page.reload()
  await page.getByRole('button', { name: /PLA Matte.*00123/ }).click()
  const thumb = button('View sample image').locator('img')
  assert.equal(
    await thumb.evaluate(async (image) => {
      await image.decode()
      return image.naturalWidth
    }),
    32,
  )
  await first.getByText('Weighed 245 g on 2025-03-19').waitFor()
  assert.match(await page.locator('.summary').innerText(), /1 product.*2 spools in stock.*137.00/)
  await checkLayout(page, 'filaments-en')
  await button('Filament details').click()
  await dialog.getByText('00123').waitFor()
  assert.equal(await dialog.locator('input,select').count(), 0)
  assert.equal(await dialog.locator('.strip button').count(), 2)
  const displayedWidth = () =>
    dialog.locator('.stage img').evaluate(async (image) => {
      await image.decode()
      return image.naturalWidth
    })
  await button('Next image').click()
  assert.equal(await displayedWidth(), 48)
  await page.keyboard.press('ArrowLeft')
  assert.equal(await displayedWidth(), 32)
  await dialog.locator('.strip button').last().click()
  assert.equal(await displayedWidth(), 48)
  await checkLayout(page, 'filament-details-en')
  await page.keyboard.press('Escape')
  await page.getByTestId('language').selectOption('zh-CN')
  await button('标记耗尽').click()
  await product.locator('.stock-count').last().getByText('已耗尽').waitFor({ state: 'attached' })
  await page
    .getByText(/库存 1 卷/)
    .first()
    .waitFor()
  await first.getByText('2025-03-19 实测 245 克').waitFor()
  await first.getByText('已耗尽').waitFor()
  assert.deepEqual(await spoolOrder(), ['spool-2', 'spool-1'])
  assert.notEqual(await rowColor(first), await rowColor(second))
  assert.match(await page.locator('.summary').innerText(), /库存 1 卷/)
  await button('补货').click()
  await dialog.getByText(/PLA Matte.*墨黑/).waitFor()
  assert.equal(await dialog.getByLabel('耗材编码').count(), 0)
  assert.equal(await picker.count(), 0)
  await dialog.getByLabel('每卷购入价').fill('36.26')
  await submit()
  await dialog.waitFor({ state: 'hidden' })
  const restocked = (await stock()).products
  assert.equal(restocked.length, 1)
  assert.equal(restocked[0].images.length, 2)
  assert(restocked[0].image.startsWith(`Filaments/${productId}/sample-`))
  assert.equal(restocked[0].spools.length, 3)
  assert(
    restocked[0].spools.filter((s) => s.id !== 1).every((s) => !s.measurement && s.status === 'unopened'),
  )
  assert.equal(await rows.count(), 1)
  assert.equal(await product.locator('.sample').count(), 1)
  await page.getByTestId('spool-3').getByText(/36.26/).waitFor()
  assert.deepEqual(await spoolOrder(), ['spool-2', 'spool-3', 'spool-1'])
  await page.reload()
  await toggle.click()
  assert.deepEqual(await spoolOrder(), ['spool-2', 'spool-3', 'spool-1'])
  await checkLayout(page, 'filaments-zh')
  await button('查看示例图').click()
  await button('下一张').click()
  assert.equal(await displayedWidth(), 48)
  await checkLayout(page, 'filament-details-zh')
  await page.keyboard.press('Escape')
  await button('已无库存').click()
  await page.getByText('没有符合条件的耗材').waitFor()
  await button('清除搜索和筛选').click()
  await button('编辑料卷 #1').click()
  await dialog.getByLabel('料卷状态').selectOption('in_use')
  await dialog.getByLabel('耗材净重').fill('')
  await dialog.getByLabel('每卷购入价').fill('69')
  await submit()
  await first.getByText(/69.00/).waitFor()
  assert.equal(await first.getByText(/实测/).count(), 0)
  assert.deepEqual(await spoolOrder(), ['spool-1', 'spool-2', 'spool-3'])
  assert.equal(await rowColor(first), await rowColor(second))
  await editProduct()
  const currentImage = await sample.first().getAttribute('src')
  await dialog.getByLabel('耗材编码').fill('AB-007')
  assert.equal(await sample.first().getAttribute('src'), currentImage)
  await button('移除图片 1').click()
  assert.equal(await sample.count(), 1)
  await button('撤销').click()
  await sample.first().evaluate((image) => image.decode())
  assert.equal(await sample.count(), 2)
  await button('移除图片 1').click()
  await button('移除图片 2').click()
  await submit()
  await product.getByText('AB-007').waitFor()
  const edited = (await stock()).products[0]
  assert.equal(edited.product_id, productId)
  assert.equal(edited.code, 'AB-007')
  assert(!edited.image)
  assert.deepEqual(
    edited.spools.map((s) => s.price),
    [69, 68.5, 36.26],
  )
  assert.deepEqual(
    edited.spools.map((s) => s.status),
    ['in_use', 'unopened', 'unopened'],
  )
  assert.match(await readFile(join(productDir, 'filament.yaml'), 'utf8'), /AB-007/)
  assert.equal(await page.locator('.sample').count(), 0)
  await button('耗材详情').click()
  await dialog.getByText('AB-007').waitFor()
  await dialog.getByText('暂无示例图').waitFor()
  assert.equal(await dialog.locator('.stage').count(), 0)
  await checkLayout(page, 'filament-no-images-zh')
  const paths = ['sample-a.png', 'sample-b.png']
  for (const [index, name] of paths.entries()) {
    await writeFile(join(root, name), Buffer.from(photos[index], 'base64'))
  }
  await attachSamples(productId, paths)
  await dialog.locator('.stage img').waitFor()
  assert.equal(await displayedWidth(), 32)
  await button('下一张').click()
  assert.equal(await displayedWidth(), 48)
  assert.deepEqual((await stock()).products[0].spools, edited.spools)
  await button('关闭').click()

  // Same label, different code: add a separate product without altering existing spools.
  const search = page.getByLabel('搜索品牌、材质、颜色或耗材编码')
  await button('耗材入库').click()
  await dialog.getByLabel('品牌').fill('Bambu Lab')
  await dialog.getByLabel('材质').fill('PLA Matte')
  await dialog.getByLabel('颜色').fill('墨黑')
  await dialog.getByLabel('耗材编码').fill('00123')
  await submit()
  await toggle.waitFor()
  const other = (await stock()).products[1]
  assert.notEqual(other.product_id, productId)
  await access(join(root, 'Filaments', other.product_id, 'filament.yaml'))
  assert.equal(await rows.count(), 2)
  await search.fill('ab-007')
  await first.waitFor()
  assert.equal(await rows.count(), 1)
  await editProduct()
  // An edit must not merge independent products.
  await dialog.getByLabel('耗材编码').fill('00123')
  await submit()
  await dialog.getByRole('alert').waitFor()
  assert.equal((await stock()).products[0].code, 'AB-007')
  await dialog.getByLabel('耗材编码').fill('')
  await submit()
  await page.getByText('没有符合条件的耗材').waitFor()
  await button('清除搜索').click()
  const cleared = (await stock()).products
  assert(!cleared[0].code)
  assert.equal(cleared[1].code, '00123')
  await editProduct()
  assert.equal(await dialog.getByLabel('耗材编码').inputValue(), '')
  await page.keyboard.press('Escape')

  // A concurrent addition must not silently change the revision bound to the edit form.
  await editProduct()
  await dialog.getByLabel('颜色').fill('草绿')
  const { revision } = await stock()
  const added = await page.request.post(api, {
    headers: { 'X-Forge3D': '1' },
    data: { revision, brand: 'eSUN', material: 'PETG', color: '蓝色', quantity: 1 },
  })
  assert(added.ok())
  await dialog.getByText(/库存已变更/).waitFor()
  assert(await dialog.locator('button[type=submit]').isDisabled())
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: /PETG/ }).waitFor()
  assert.equal((await stock()).products[0].color, '墨黑')
  const material = page.getByLabel('按耗材类型筛选')
  await material.selectOption({ label: 'PLA Matte' })
  assert.equal(await rows.count(), 2)
  await search.fill('esun')
  await page.getByText('没有符合条件的耗材').waitFor()
  await button('清除搜索和筛选').click()
  assert.equal(await material.inputValue(), '')
  assert.equal(await rows.count(), 3)
  await material.selectOption({ label: 'PETG' })
  assert.equal(await rows.count(), 1)
  await search.fill('esun')
  assert.equal(await page.getByRole('button', { name: /PLA Matte/ }).count(), 0)
  await page.getByRole('button', { name: /PETG/ }).click()
  await button('开封').click()
  await button('标记耗尽').click()
  await page.getByTestId('spool-5').getByText('已耗尽').waitFor()
  await button('清除搜索').click()
  await material.selectOption('')
  await checkLayout(page, 'filaments-stock-zh')
  await button('已无库存').click()
  await page.getByRole('button', { name: /PETG/ }).waitFor()
  assert.equal(await page.getByRole('button', { name: /PLA Matte/ }).count(), 0)
  await button('删除料卷 #5').click()
  await dialog.getByText(/最后一卷/).waitFor()
  await button('取消').click()
  assert.equal((await stock()).products.length, 3)
  await button('删除料卷 #5').click()
  await button('确认删除').click()
  await page.getByText('没有符合条件的耗材').waitFor()
  await button('清除搜索和筛选').click()
  await product.locator('.toggle').click()
  await button('删除料卷 #2').click()
  await button('确认删除').click()
  await second.waitFor({ state: 'detached' })
  assert.deepEqual(await spoolOrder(), ['spool-1', 'spool-3'])
  assert.match(await page.locator('.summary').innerText(), /105.26/)
  await product.getByRole('button', { name: '耗材详情' }).click()
  await button('删除耗材').click()
  await dialog.getByText(/全部 2 卷/).waitFor()
  await checkLayout(page, 'delete-filament-zh')
  await button('确认删除').click()
  await product.waitFor({ state: 'detached' })
  await page.reload()
  await toggle.waitFor()
  assert.equal(await rows.count(), 1)
  assert.equal((await stock()).products[0].product_id, other.product_id)
  await access(join(productDir, 'filament.yaml'))
  assert.deepEqual(errors, [])
  await page.close()
}

async function checkAssets(page) {
  const ui = (id) => page.getByTestId(id)
  const metadata = join(model, 'model.yaml')
  const before = await readFile(metadata)
  // Record two independent silent test clips with Chromium's own video codec.
  const record = (width) =>
    page.evaluate(async (width) => {
      const canvas = document.createElement('canvas')
      canvas.width = width
      canvas.height = 64
      const context = canvas.getContext('2d')
      const stream = canvas.captureStream(10)
      const recorder = new MediaRecorder(stream, { mimeType: 'video/webm;codecs=vp8' })
      const result = new Promise((resolve) => (recorder.ondataavailable = (event) => resolve(event.data)))
      recorder.start()
      for (const color of ['teal', 'white', 'teal']) {
        context.fillStyle = color
        context.fillRect(0, 0, width, 64)
        await new Promise((resolve) => setTimeout(resolve, 120))
      }
      recorder.stop()
      stream.getTracks().forEach((track) => track.stop())
      return [...new Uint8Array(await (await result).arrayBuffer())]
    }, width)
  const clips = [
    { name: '打印过程 + 1.webm', mimeType: 'video/webm', buffer: Buffer.from(await record(64)) },
    { name: '打印过程 + 2.webm', mimeType: 'video/webm', buffer: Buffer.from(await record(96)) },
  ]
  const photo = { name: '成品.png', mimeType: 'image/png', buffer: pixel }
  const guide = { name: '装配 + 50%.txt', mimeType: 'text/plain', buffer: Buffer.from('Assembly') }
  await ui('add-assets').click()
  await ui('upload-assets').setInputFiles(original)
  assert(await ui('confirm-assets').isDisabled())
  const files = [...clips, photo, guide]
  await ui('upload-assets').setInputFiles(files)
  await checkLayout(page, 'upload-assets')
  await ui('confirm-assets').click()
  await ui('confirm-assets').waitFor({ state: 'hidden' })
  for (const item of files) {
    assert.deepEqual(await readFile(join(model, 'assets', item.name)), item.buffer)
  }
  await page.reload()
  const attachments = page.locator('.attachments')
  await attachments.waitFor()
  await page.locator('.attachments img').evaluate((img) => img.decode())
  await checkLayout(page, 'attachments')
  for (const [index, video] of clips.entries()) {
    await attachments.getByText(video.name, { exact: true }).click()
    const width = await page.locator('dialog video').evaluate(async (player) => {
      player.muted = true
      await player.play()
      return player.videoWidth
    })
    assert.equal(width, [64, 96][index])
    await page.waitForFunction(() => document.querySelector('dialog video')?.currentTime > 0)
    await page.keyboard.press('Escape')
  }
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.locator('.asset-list a[download]').click(),
  ])
  assert.equal(download.suggestedFilename(), guide.name)
  assert.deepEqual(await readFile(await download.path()), guide.buffer)

  // A collision in a dropped batch must spare both the old file and the new sibling.
  await ui('add-assets').click()
  await page.locator('dialog .dropzone').evaluate((target, name) => {
    const dataTransfer = new DataTransfer()
    dataTransfer.items.add(new File(['replacement'], name))
    dataTransfer.items.add(new File(['solid'], 'part.stl'))
    target.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer }))
  }, guide.name)
  await ui('confirm-assets').click()
  await page.locator('dialog [role=alert]').filter({ hasText: '已存在' }).waitFor()
  await page.locator('dialog [role=status]').waitFor()
  assert.equal(await page.locator('.asset-queue .asset-row').count(), 1)
  await checkLayout(page, 'asset-duplicate')
  await page.locator('.asset-queue input').fill('另一份说明')
  await ui('confirm-assets').click()
  await ui('confirm-assets').waitFor({ state: 'hidden' })
  await page.locator('.asset-list').getByText('part.stl').waitFor()
  assert.equal(await readFile(join(model, 'assets', '另一份说明.txt'), 'utf8'), 'replacement')
  assert.deepEqual(await readFile(join(model, 'assets', guide.name)), guide.buffer)
  assert.deepEqual(await readFile(metadata), before)
}

async function checkOriginals(page, bytes) {
  const ui = (id) => page.getByTestId(id)
  const metadata = join(model, 'model.yaml')
  const before = await readFile(metadata)
  const dir = join(model, 'originals')
  const project = { name: '作者更新 + V3.3MF', mimeType: 'model/3mf', buffer: bytes }
  const another = { ...project, name: '独立零件.3mf' }
  await ui('add-originals').click()
  const input = ui('upload-originals')
  const submit = ui('confirm-originals')
  assert.equal(await input.getAttribute('accept'), '.3mf')
  await input.setInputFiles({ name: 'photo.png', mimeType: 'image/png', buffer: pixel })
  assert(await submit.isDisabled())
  await input.setInputFiles({ ...project, buffer: Buffer.from('damaged') })
  await submit.click()
  await page.locator('dialog [role=alert]').filter({ hasText: '无法读取 3MF' }).waitFor()
  await assert.rejects(access(join(dir, project.name)), { code: 'ENOENT' })
  await input.setInputFiles([project, another])
  await checkLayout(page, 'add-originals')
  await submit.click()
  await submit.waitFor({ state: 'hidden' })
  for (const item of [project, another]) {
    const row = page.locator('.file').filter({ hasText: item.name })
    await row.getByTestId('fork').waitFor()
    await row.locator('.thumbnail img').evaluate((img) => img.decode())
    assert.equal(await row.getByTestId('open-bambu').count(), 0)
    assert.deepEqual(await readFile(join(dir, item.name)), bytes)
  }
  // A new version can keep its extension while the user chooses a different name.
  await ui('add-originals').click()
  await input.setInputFiles(project)
  await submit.click()
  await page.locator('dialog [role=alert]').filter({ hasText: '已存在' }).waitFor()
  await page.locator('.asset-queue input').fill('作者更新 + V4')
  await submit.click()
  await submit.waitFor({ state: 'hidden' })
  await page.reload()
  await page.getByText('作者更新 + V4.3MF', { exact: true }).waitFor()
  assert.deepEqual(await readFile(join(dir, '作者更新 + V4.3MF')), bytes)
  assert.deepEqual(await readFile(join(dir, project.name)), bytes)
  assert.deepEqual(await readFile(original), bytes)
  assert.deepEqual(await readFile(metadata), before)
  await page.locator('.filename .accent').waitFor()
  await checkLayout(page, 'originals')
}

async function checkFileNotes(page, name) {
  const ui = (id) => page.getByTestId(id)
  const preview = page.locator('.file-notes-preview')
  const draft = ui('file-notes')
  const save = ui('save-file-notes')
  const notes = '安装孔扩大 0.2 mm，材料改为 PETG。\n增加 2 层底面\n<test> #3'
  await page.locator('.filename').filter({ hasText: name }).click()
  await ui('edit-file-notes').click()
  assert(await save.isDisabled())
  await draft.fill(notes)
  await checkLayout(page, 'file-notes')
  await page.route(
    '**/api/v1/models/034/file-notes',
    (r) => r.fulfill({ status: 409, json: { code: 'METADATA_CONFLICT', message: '测试版本冲突' } }),
    { times: 1 },
  )
  await save.click()
  await page.getByRole('alert').filter({ hasText: '测试版本冲突' }).waitFor()
  assert.equal(await draft.inputValue(), notes)
  await save.click()
  await preview.waitFor()
  await page.reload()
  await preview.waitFor()
  assert.equal(await preview.textContent(), notes)
  await checkLayout(page, 'file-notes-preview')
  await preview.click()
  assert.equal(await page.locator('dd.file-notes').textContent(), notes)
  await ui('trash-working').click()
  await page.locator('#trash-note').filter({ hasText: '文件备注将一并清除' }).waitFor()
  await ui('cancel-trash').click()
  await ui('edit-file-notes').click()
  assert.equal(await draft.inputValue(), notes)
  await draft.fill('取消后保留原备注')
  await page.keyboard.press('Escape')
  await ui('edit-file-notes').click()
  assert.equal(await draft.inputValue(), notes)
  await draft.fill('改为 3 层底面')
  await save.click()
  await preview.filter({ hasText: '改为 3 层底面' }).click()
  await ui('edit-file-notes').click()
  await draft.fill('')
  await save.click()
  await preview.waitFor({ state: 'hidden' })
  await page.locator('.filename .accent').waitFor()
}

async function checkTrash(page, preferred, saveAs) {
  const ui = (id) => page.getByTestId(id)
  const filename = (name) => page.locator('.filename').filter({ hasText: name })
  const path = 'working/' + saveAs + '.3mf'
  const bytes = await readFile(join(model, path))
  const route = '**/api/v1/models/034/trash'
  const requests = []
  // Keep smoke tests out of the user's system trash. Move just the fixture
  // on retry so the real library refresh sees the change on disk.
  await page.route(route, async (r) => {
    requests.push(r.request().postDataJSON())
    if (requests.length === 1) {
      return r.fulfill({ status: 500, json: { code: 'TRASH_FAILED', message: '测试回收失败' } })
    }
    await rename(join(model, path), join(scratch, 'recycled.3mf'))
    return r.fulfill({ json: { ok: true, warnings: [] } })
  })
  await filename(preferred).click()
  await ui('trash-working').click()
  await page.locator('#trash-note').filter({ hasText: '将自动清除推荐文件设置' }).waitFor()
  assert(await ui('cancel-trash').evaluate((e) => document.activeElement === e))
  await checkLayout(page, 'trash')
  await ui('cancel-trash').click()
  await ui('trash-working').waitFor()
  await page.keyboard.press('Escape')
  assert.equal(requests.length, 0)
  await filename(saveAs).click()
  await ui('trash-working').click()
  await page.locator('#trash-target').filter({ hasText: path }).waitFor()
  await ui('confirm-trash').click()
  await page.getByRole('alert').filter({ hasText: '测试回收失败' }).waitFor()
  assert.deepEqual(await readFile(join(model, path)), bytes)
  await ui('confirm-trash').click()
  await filename(saveAs).waitFor({ state: 'hidden' })
  await filename(preferred).locator('.accent').waitFor()
  assert.equal(requests.length, 2)
  assert.deepEqual(requests[0], requests[1])
  assert.equal(requests[0].path, path)
  assert.equal(requests[0].size, bytes.length)
  assert(requests[0].modified && requests[0].revision)
  assert.deepEqual(await readFile(join(scratch, 'recycled.3mf')), bytes)
  await page.unroute(route)
}

async function checkAgentSetup(page) {
  const ui = (id) => page.getByTestId(id)
  const guide = join(root, 'AGENTS.md')
  const config = join(root, '.mcp.json')
  await ui('agent-init').click()
  await ui('confirm-agent-init').waitFor()
  await checkLayout(page, 'agent-preview')
  // A concurrent edit must force a fresh preview before any file is written.
  await writeFile(guide, '# Personal instructions\n')
  await ui('confirm-agent-init').click()
  await ui('retry-agent-preview').waitFor()
  await assert.rejects(access(config), { code: 'ENOENT' })
  await ui('retry-agent-preview').click()
  await ui('agent-files').locator('[data-status=update]').filter({ hasText: 'AGENTS.md' }).waitFor()
  await ui('confirm-agent-init').click()
  await ui('agent-ready').waitFor()
  await checkLayout(page, 'agent-ready')
  const text = await readFile(guide, 'utf8')
  assert(text.startsWith('# Personal instructions\n'))
  assert(text.includes('set_file_notes') && !/\p{Script=Han}/u.test(text))
  assert.equal((await readFile(join(root, 'CLAUDE.md'), 'utf8')).trim(), '@AGENTS.md')
  const { forge3d } = JSON.parse(await readFile(config, 'utf8')).mcpServers
  assert.deepEqual(forge3d.args, ['--root', root, 'mcp'])
  assert.equal(forge3d.command, binary)
  await ui('back-to-settings').click()
  await ui('agent-init').click()
  await ui('agent-ready').waitFor()
  assert.equal(await ui('agent-files').locator('[data-status=unchanged]').count(), 4)
  assert.equal(await ui('confirm-agent-init').count(), 0)
  // Simulate an older release with different instructions and a moved binary.
  const oldGuide = text.replace('set_file_notes', 'obsolete_tool') + '\nLocal policy\n'
  await writeFile(guide, oldGuide)
  const other = { command: 'keep' }
  const servers = { forge3d: { command: 'old-path' }, other }
  await writeFile(config, JSON.stringify({ mcpServers: servers }))
  await ui('reload-agent-preview').click()
  await ui('agent-conflict').waitFor()
  assert.equal(await ui('agent-force').isChecked(), false)
  await ui('agent-force').check()
  await ui('confirm-agent-init').waitFor()
  assert.match(await ui('agent-command').innerText(), /agent init --force/)
  assert.equal(await ui('agent-files').locator('[data-status=update]').count(), 4)
  await checkLayout(page, 'agent-force')
  assert.equal(await readFile(guide, 'utf8'), oldGuide)
  await ui('agent-force').uncheck()
  await ui('agent-conflict').waitFor()
  assert.deepEqual(JSON.parse(await readFile(config, 'utf8')).mcpServers, servers)
  for (let i = 0; i < 2; i++) {
    await ui('agent-force').check()
    await ui('confirm-agent-init').click()
    await ui('agent-ready').waitFor()
    assert.equal(await ui('agent-force').isChecked(), false)
    assert.equal(await ui('agent-files').locator('[data-status=updated]').count(), 4)
    assert.equal(await readFile(guide, 'utf8'), text + '\nLocal policy\n')
    assert.deepEqual(JSON.parse(await readFile(config, 'utf8')).mcpServers, { forge3d, other })
    assert.equal((await readFile(join(root, 'CLAUDE.md'), 'utf8')).trim(), '@AGENTS.md')
  }
  await ui('back-to-settings').click()
}

async function exercise(page, url) {
  const errors = []
  page.on('pageerror', (err) => errors.push(err.message))
  page.setDefaultTimeout(8000)
  const ui = (id) => page.getByTestId(id)
  const initial = await readFile(original)
  await page.goto(url, { waitUntil: 'domcontentloaded' })
  await ui('model-034').waitFor()
  await ui('model-002').waitFor()
  assert.equal(await page.title(), 'Forge3D · 模型库')
  await checkLayout(page, 'gallery')
  await ui('search').fill('暴风')
  await ui('model-002').waitFor({ state: 'hidden' })
  await ui('model-034').click()
  await ui('fork').waitFor()
  assert.equal(await ui('open-orca').count(), 0)
  assert.equal(await ui('open-bambu').count(), 0)
  await checkLayout(page, 'detail')
  await page.locator('.filename').click()
  await page.getByRole('dialog').waitFor()
  assert.equal(await ui('trash-working').count(), 0)
  assert.equal(await ui('edit-file-notes').count(), 0)
  await page.keyboard.press('Escape')
  await ui('fork').click()
  await ui('confirm-index').waitFor()
  await assert.rejects(access(db), { code: 'ENOENT' })
  await assert.rejects(access(join(model, 'model.yaml')), { code: 'ENOENT' })
  await ui('confirm-index').click()
  const name = '圆钝 + PETG'
  await ui('fork-name').fill(name)
  await access(db)
  assert(await page.getByRole('radio', { name: '用 Bambu Studio 打开' }).isChecked())
  await ui('after-orca').waitFor()
  await ui('after-none').click()
  await checkLayout(page, 'fork')
  const [response] = await Promise.all([
    page.waitForResponse(
      (r) => r.url().endsWith('/api/v1/models/034/fork') && r.request().method() === 'POST',
    ),
    ui('confirm-fork').click(),
  ])
  const result = await response.json()
  assert.equal(result.created, true, JSON.stringify(result))
  assert.equal(result.after_status, 'none')
  assert.equal(result.path, 'working/' + name + '.3mf')
  const target = join(model, result.path)
  assert.deepEqual(await readFile(target), initial)
  assert.notEqual((await stat(target)).ino, (await stat(original)).ino)
  await page.getByText(name).first().waitFor()
  // Check both editor buttons on the same working file. The server reads
  // distinct invalid app paths from the isolated configuration above.
  for (const [slicer, missing] of [
    ['bambu', 'MissingBambu'],
    ['orca', 'MissingOrca'],
  ]) {
    const [response] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith('/models/034/open')),
      ui('open-' + slicer).click(),
    ])
    const body = response.request().postDataJSON()
    assert.equal(body.path, result.path)
    assert.equal(body.slicer ?? 'bambu', slicer)
    const error = await response.json()
    assert.equal(error.code, 'INVALID_CONFIG')
    assert(error.message.includes(missing), error.message)
    await page.locator('.toast').filter({ hasText: missing }).getByRole('button').click()
  }
  const saveAs = '外部另存为'
  await copyFile(target, join(model, 'working', saveAs + '.3mf'))
  await page.getByText(saveAs).first().waitFor({ timeout: 5000 })
  await checkLayout(page, 'updated')
  const button = (name) => page.getByRole('button', { name, exact: true })
  await button(name + '.3mf').click()
  await page.getByRole('dialog').getByRole('button', { name: '用 OrcaSlicer 打开' }).waitFor()
  await button('设为推荐文件').click()
  await page.locator('.filename .accent').waitFor()
  await checkFileNotes(page, name)
  assert.deepEqual(await readFile(target), initial)
  await checkTrash(page, name, saveAs)
  assert.deepEqual(await readFile(original), initial)
  await button('编辑信息').click()
  await page.getByLabel('分类', { exact: true }).fill('道具')
  await page.getByLabel('标签', { exact: true }).fill('雷神，配色')
  await button('保存修改').click()
  await page.locator('.tags').getByText('配色').waitFor()
  await button('收藏').click()
  await button('取消收藏').waitFor()
  await checkAssets(page)
  await checkOriginals(page, initial)
  await page.getByRole('link', { name: '我的收藏' }).click()
  await ui('model-034').waitFor()
  await button('打开推荐').waitFor()
  await page.getByRole('link', { name: '模型库', exact: true }).first().click()
  await button('模型库设置').click()
  const settings = page.getByRole('dialog', { name: '模型库设置' })
  await settings.getByRole('button', { name: '重建索引' }).waitFor()
  assert.equal(await settings.getByRole('button', { name: /导入\s*Org/i }).count(), 0)
  await checkAgentSetup(page)
  await settings.getByRole('button', { name: '关闭' }).click()
  await settings.waitFor({ state: 'hidden' })
  await button('导入模型').click()
  await page.locator('dialog input[type=file]').setInputFiles(original)
  await page.getByLabel('模型名称').fill('本机导入')
  await page.locator('dialog').getByRole('button', { name: '导入模型' }).click()
  await page.locator('.title-line').getByText('本机导入').waitFor()
  assert.deepEqual(await readFile(join(root, '035.本机导入', 'originals', 'Stormbreaker + V2.3mf')), initial)
  // Fail a duplicate Fork in English on a Chinese browser. Keep the user's file name intact.
  await ui('language').selectOption('en')
  await page.getByRole('link', { name: 'Favorites', exact: true }).click()
  await ui('model-034').click()
  await page.locator('.tags').getByText('配色').waitFor()
  await ui('fork').last().click()
  await ui('fork-name').fill(name)
  await ui('after-none').click()
  await ui('confirm-fork').click()
  await page
    .getByRole('alert')
    .filter({ hasText: 'already exists at working/' + name + '.3mf' })
    .waitFor()
  await checkLayout(page, 'fork-en')
  // A failed launch leaves a real copy on disk. Retry only opens that copy.
  await ui('fork-name').fill('Orca + PETG')
  await ui('after-orca').click()
  const [fork] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith('/models/034/fork')),
    ui('confirm-fork').click(),
  ])
  const created = await fork.json()
  assert.equal(created.created, true)
  assert.equal(created.after_status, 'failed')
  assert.equal(created.path, 'working/Orca + PETG.3mf')
  assert(created.warnings.some((message) => message.includes('MissingOrca')))
  assert.deepEqual(await readFile(join(model, created.path)), initial)
  await ui('retry-open').waitFor()
  await checkLayout(page, 'orca-retry')
  await page.route('**/api/v1/models/034/open', (route) => route.fulfill({ json: { ok: true } }))
  const [retry] = await Promise.all([
    page.waitForRequest((r) => r.url().endsWith('/models/034/open')),
    ui('retry-open').click(),
  ])
  assert.deepEqual(retry.postDataJSON(), { path: created.path, slicer: 'orca' })
  await page.getByText('Sent to OrcaSlicer', { exact: true }).waitFor()
  await ui('fork').last().click()
  assert(await ui('after-orca').locator('input').isChecked())
  assert.deepEqual(await readFile(target), initial)
  assert.deepEqual(await readFile(original), initial)
  assert.deepEqual(errors, [])
}

// Optional, read-only render checks on an already running local instance.
// Reject all non-GET requests before they leave the isolated browser context.
async function checkPreview(port, locale = 'zh-CN') {
  const url = new URL('http://127.0.0.1:' + Number(port) + '/')
  const browser = await chromium.launch({ headless: true })
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 960 }, locale })
    await page.route('**/*', (route) => {
      const req = route.request()
      return req.method() === 'GET' && new URL(req.url()).origin === url.origin
        ? route.continue()
        : route.abort()
    })
    const errors = []
    page.on('pageerror', (err) => errors.push(err.message))
    page.setDefaultTimeout(8000)
    const loaded = page.waitForResponse((r) => r.url().endsWith('/api/v1/models'))
    await page.goto(url.href)
    const { models } = await (await loaded).json()
    assert.ok(models.length)
    await page.waitForFunction((n) => document.querySelectorAll('.gallery .card').length === n, models.length)
    await page.locator('.card img').evaluateAll((imgs) =>
      Promise.all(
        imgs.map((img) => {
          img.loading = 'eager'
          return img.decode()
        }),
      ),
    )
    if (shots) await page.screenshot({ path: join(shots, 'library.png') })
    const first = models.toSorted((a, b) => Number(b.number) - Number(a.number))[0]
    await page
      .getByTestId('model-' + first.number)
      .first()
      .click()
    await page.locator('.detail .poster').waitFor()
    await page.getByTestId('add-assets').waitFor()
    await page.getByTestId('add-originals').waitFor()
    const workingCount = first.files.filter((file) => file.group === 'working').length
    for (const button of ['open-bambu', 'open-orca']) {
      assert.equal(await page.getByTestId(button).count(), workingCount)
    }
    await page.locator('.detail img').evaluateAll((imgs) =>
      Promise.all(
        imgs.map((img) => {
          img.loading = 'eager'
          return img.decode()
        }),
      ),
    )
    if (shots) await page.screenshot({ path: join(shots, 'files.png'), fullPage: true })
    await checkLayout(page, 'model')
    async function checkLastImage() {
      const items = page.locator('.strip button')
      await items.last().waitFor()
      assert.ok((await items.count()) > 1)
      await items.last().click()
      // A lazy image may still be displaying the previous slide when the click returns.
      await page.waitForFunction(() => {
        const img = document.querySelector('dialog .stage img')
        const last = document.querySelector('.strip button:last-child img')
        return img && last && img.currentSrc === last.src && img.complete && img.naturalWidth > 0
      })
      await page.locator('dialog .stage img').evaluate((img) => img.decode())
    }
    if (first.files.some((f) => f.plates?.length > 1)) {
      await page
        .locator('.file')
        .filter({ has: page.getByText(/^(?:[2-9]|\d{2,}) (?:盘|plates)$/) })
        .first()
        .locator('.thumbnail')
        .click()
      await page.locator('dialog .stage img').evaluate((img) => img.decode())
      await checkLastImage()
      if (shots) await page.screenshot({ path: join(shots, 'plates.png') })
      await page.keyboard.press('Escape')
    }
    if (await page.locator('.album').count()) {
      await page.locator('.album').click()
      await checkLastImage()
    }
    assert.deepEqual(errors, [])
    console.log(`PASS · read-only gallery and file previews · ${models.length} models · ${locale}`)
  } finally {
    await browser.close()
  }
}

try {
  if (shots) await mkdir(shots, { recursive: true })
  if (process.argv[3] === '--preview') {
    await checkPreview(process.argv[4], process.argv[5])
  } else {
    await fixture()
    const server = start()
    try {
      const url = await server.url
      const browser = await chromium.launch({ headless: true })
      try {
        await checkLanguages(await browser.newPage({ locale: 'en-US' }), url)
        const page = await browser.newPage({ viewport: { width: 1440, height: 960 }, locale: 'zh-CN' })
        await exercise(page, url)
        await checkFilaments(await browser.newPage({ locale: 'en-US' }), url)
        console.log(
          'PASS · English and Chinese · agent setup, gallery, indexing, Fork, both slicers, file notes, trash, retry, refresh, edits, favorites, import, add originals, attachments, video, downloads, filament inventory, desktop and mobile layouts',
        )
      } finally {
        await browser.close()
      }
    } finally {
      await server.stop()
    }
  }
} finally {
  await rm(scratch, { recursive: true, force: true })
}
