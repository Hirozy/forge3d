// Playwright hosts the production bundle entirely in memory. Requests go to
// a development-only Rust example over pipes; no listener or live app is used.
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'

const suffix = process.platform === 'win32' ? '.exe' : ''
const release = resolve(
  fileURLToPath(new URL('../', import.meta.url)),
  process.env.CARGO_TARGET_DIR || 'target',
  'release',
)
const url = 'http://forge.test/'
const overrides = new Map()
const calls = new Map()
let scratch, child, selection
const waiting = []

export async function start(home, root) {
  scratch = home
  await mkdir(join(home, 'exports'))
  child = spawn(
    join(release, 'examples', 'smoke' + suffix),
    ['--root', root, join(release, 'forge3d' + suffix)],
    {
      env: { ...process.env, HOME: home, USERPROFILE: home },
      cwd: home,
      stdio: ['pipe', 'pipe', 'inherit'],
    },
  )
  const stopped = once(child, 'close')
  child.once('close', () =>
    waiting.splice(0).forEach(({ reject }) => reject(new Error('Smoke harness exited'))),
  )
  createInterface({ input: child.stdout }).on('line', (line) => {
    const { progress, result, error } = JSON.parse(line)
    if (progress) {
      const page = waiting[0].page
      if (page) void emit(page, 'upload-progress', progress).catch(() => {})
    } else {
      const { resolve, reject } = waiting.shift()
      if (error) reject(error)
      else resolve(result)
    }
  })
  return {
    url,
    async stop() {
      child.stdin.end()
      await stopped
    },
  }
}

function send(message, page) {
  return new Promise((resolve, reject) => {
    waiting.push({ resolve, reject, page })
    child.stdin.write(JSON.stringify(message) + '\n')
  })
}

export function intercept(op, handler) {
  if (handler) overrides.set(op, handler)
  else overrides.delete(op)
}
export function nextCall(op) {
  const pending = calls.get(op) ?? []
  calls.set(op, pending)
  return new Promise((resolve) => pending.push(resolve))
}
async function dispatch(page, { request, locale }) {
  const { op } = request
  const listeners = calls.get(op) ?? []
  calls.delete(op)
  const reply = { request, locale }
  try {
    reply.result = await overrides.get(op)?.(request)
    if (reply.result === undefined) {
      const files = op === 'pick_files' ? selection : undefined
      if (files) selection = undefined
      reply.result = await send({ request, locale, files }, page)
    }
  } catch (error) {
    reply.error = error
  }
  for (const resolve of listeners) resolve(reply)
  return reply
}
export async function request(request) {
  const result = await dispatch(undefined, { request, locale: 'en' })
  if (result.error) throw result.error
  return result.result
}

export async function connect(page) {
  await page.route('**/*', async (route) => {
    const req = route.request()
    const address = new URL(req.url())
    if (address.origin === 'http://forge-media.localhost') {
      const response = await send({ media: req.url(), range: req.headers().range })
      if (response.status >= 400) console.error('Preview failed', response.status, req.url())
      return route.fulfill({ ...response, body: Buffer.from(response.body) })
    }
    if (address.origin !== 'http://forge.test') return route.abort()
    const path = address.pathname === '/' ? 'index.html' : address.pathname.slice(1)
    return route.fulfill({ path: fileURLToPath(new URL('dist/' + path, import.meta.url)) })
  })
  await page.exposeFunction('desktopCall', (args) => dispatch(page, args))
  await page.addInitScript(() => {
    const events = new Map()
    let id = 0
    window.desktopEmit = (event, payload) => {
      for (const [key, entry] of events)
        if (entry.event === event) entry.callback({ event, id: key, payload })
    }
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_, id) => events.delete(id) }
    window.__TAURI_INTERNALS__ = {
      convertFileSrc: (path, protocol) => 'http://' + protocol + '.localhost/' + path,
      transformCallback: (callback) => {
        events.set(++id, { callback })
        return id
      },
      invoke: async (command, args) => {
        if (command === 'plugin:event|listen') {
          events.get(args.handler).event = args.event
          return args.handler
        }
        if (command === 'plugin:event|unlisten') return
        if (command !== 'dispatch') throw new Error('Unexpected command ' + command)
        const { result, error } = await window.desktopCall(args)
        if (error) throw error
        return result
      },
    }
  })
}

export const savedPath = (name) => join(scratch, 'exports', name)
async function materialize(files) {
  const dir = await mkdtemp(join(scratch, 'picked-'))
  return Promise.all(
    [files].flat().map(async (file) => {
      if (typeof file === 'string') return file
      const path = join(dir, file.name)
      await writeFile(path, file.buffer)
      return path
    }),
  )
}
function emit(page, event, payload) {
  return page.evaluate(([event, data]) => window.desktopEmit(event, data), [event, payload])
}
export async function pick(locator, files) {
  selection = await materialize(files)
  const [reply] = await Promise.all([nextCall('pick_files'), locator.click()])
  if (reply.error) throw reply.error
  await locator
    .page()
    .waitForFunction(() => !document.querySelector('.dropzone:disabled,[data-testid=spool-image]:disabled'))
}
export async function drop(page, files) {
  const result = await send({ drop: true, files: await materialize(files) })
  await emit(page, 'files-dropped', result)
}
