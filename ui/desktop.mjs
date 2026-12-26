// Use one build entry point for the desktop app and its installers.
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const desktop = join(root, 'crates', 'desktop')
const windows = process.platform === 'win32'
const target = process.argv[2] ?? 'build'
if (!['build', 'package', 'smoke', 'native'].includes(target))
  throw new Error('Use build, package, smoke or native')
const profile = target === 'build' ? (process.argv[3] ?? 'release') : 'release'
if (!['release', 'debug'].includes(profile)) throw new Error('Use build release or build debug')
const output = resolve(root, process.env.CARGO_TARGET_DIR || 'target', profile)
const cargo = process.env.CARGO || 'cargo'
const args = ['build', '--locked', '--bin', 'forge3d']
if (profile === 'release') args.push('--release')
if (target === 'smoke' || target === 'native') args.push('--example', target)
// Node closes Make's jobserver pipes when spawning Cargo.
for (const name of ['MAKEFLAGS', 'MFLAGS', 'CARGO_MAKEFLAGS']) {
  if (/--jobserver-(auth|fds)=\d+,\d+/.test(process.env[name])) delete process.env[name]
}
execFileSync(cargo, args, { cwd: root, stdio: 'inherit' })
if (target === 'package') {
  const tauri = join(root, 'ui', 'node_modules', '@tauri-apps', 'cli', 'tauri.js')
  execFileSync(process.execPath, [tauri, 'bundle', '--ci', '--bundles', windows ? 'nsis' : 'app,dmg'], {
    cwd: desktop,
    stdio: 'inherit',
    env: {
      ...process.env,
      CARGO_TARGET_DIR: resolve(output, '..'),
      // Ad-hoc sign local macOS builds when no distribution identity is configured.
      ...(windows ? {} : { APPLE_SIGNING_IDENTITY: process.env.APPLE_SIGNING_IDENTITY || '-' }),
    },
  })
  if (process.platform === 'darwin') {
    const bundle = join(output, 'bundle')
    const app = join(bundle, 'macos', 'Forge3D.app')
    const version = execFileSync(
      'plutil',
      ['-extract', 'CFBundleShortVersionString', 'raw', join(app, 'Contents', 'Info.plist')],
      { encoding: 'utf8' },
    ).trim()
    const arch = execFileSync('lipo', ['-archs', join(app, 'Contents', 'MacOS', 'forge3d')], {
      encoding: 'utf8',
    })
      .trim()
      .replace('arm64', 'aarch64')
      .replace('x86_64', 'x64')
    const zip = join(bundle, 'zip', `Forge3D_${version}_${arch}.zip`)
    mkdirSync(join(bundle, 'zip'), { recursive: true })
    // Preserve the signed app, symlinks, and resource forks in the archive.
    execFileSync('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', app, zip], { stdio: 'inherit' })
    console.log('Created ' + zip)
  }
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
      join(output, 'examples', 'native' + ext),
      ['--root', join(home, 'models'), join(output, 'forge3d' + ext)],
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
