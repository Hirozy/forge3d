// Use one build entry point for the native host, its CLI and both installers.
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const desktop = join(root, 'crates', 'desktop')
const release = resolve(root, process.env.CARGO_TARGET_DIR || 'target', 'release')
const windows = process.platform === 'win32'
const target = process.argv[2] ?? 'build'
if (!['build', 'package', 'smoke', 'native'].includes(target))
  throw new Error('Use build, package, smoke or native')
const cargo = process.env.CARGO || 'cargo'
const args = ['build', '--release', '--locked', '-p', 'forge3d', '-p', 'forge3d-desktop', '--bins']
if (target === 'smoke' || target === 'native') args.push('--example', target)
execFileSync(cargo, args, { cwd: root, stdio: 'inherit' })
if (target === 'package') {
  const triple = execFileSync(process.env.RUSTC || 'rustc', ['-vV'], { cwd: root, encoding: 'utf8' })
    .match(/^host: (.+)$/m)[1]
    .trim()
  const ext = windows ? '.exe' : ''
  // The bundler expects a target suffix on input and strips it in the bundle.
  // Stage only for packaging, keeping Cargo's CLI binary under Cargo's control.
  const staging = join(desktop, 'binaries')
  mkdirSync(staging, { recursive: true })
  copyFileSync(join(release, 'forge3d' + ext), join(staging, 'forge3d-' + triple + ext))
  const cli = join(root, 'ui', 'node_modules', '@tauri-apps', 'cli', 'tauri.js')
  const config = JSON.stringify({ bundle: { externalBin: ['binaries/forge3d'] } })
  execFileSync(
    process.execPath,
    [cli, 'bundle', '--ci', '--bundles', windows ? 'nsis' : 'app,dmg', '--config', config],
    {
      cwd: desktop,
      stdio: 'inherit',
      env: {
        ...process.env,
        CARGO_TARGET_DIR: resolve(release, '..'),
        // Ad-hoc sign local macOS builds when no distribution identity is configured.
        ...(windows ? {} : { APPLE_SIGNING_IDENTITY: process.env.APPLE_SIGNING_IDENTITY || '-' }),
      },
    },
  )
}
if (target === 'smoke') {
  execFileSync(process.execPath, [join(root, 'ui', 'smoke.mjs'), ...process.argv.slice(3)], {
    cwd: root,
    stdio: 'inherit',
  })
}

if (target === 'native') {
  const home = mkdtempSync(join(realpathSync(tmpdir()), 'forge3d-native-'))
  const ext = windows ? '.exe' : ''
  try {
    if (process.argv[3]) copyFileSync(process.argv[3], join(home, 'clip.mp4'))
    execFileSync(
      join(release, 'examples', 'native' + ext),
      ['--root', join(home, 'models'), join(release, 'forge3d' + ext)],
      {
        cwd: home,
        stdio: 'inherit',
        timeout: 40000,
        env: { ...process.env, HOME: home, USERPROFILE: home, CFFIXED_USER_HOME: home },
      },
    )
  } finally {
    rmSync(home, { recursive: true, force: true, maxRetries: 8, retryDelay: 200 })
  }
}
