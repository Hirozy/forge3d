;(async () => {
  const { invoke, convertFileSrc } = window.__TAURI_INTERNALS__
  const call = (op, fields = {}) => invoke('dispatch', { request: { op, ...fields }, locale: 'en' })
  const library = await call('models')
  const preview = await call('agent_preview', { force: false })
  if (
    library.indexed ||
    library.models[0].number !== '034' ||
    !preview.executable.endsWith(navigator.userAgent.includes('Windows') ? 'forge3d.exe' : 'forge3d')
  )
    throw Error('Unexpected library or Forge3D executable')
  const setup = await call('agent_init', { force: false, revision: preview.revision })
  if (setup.executable !== preview.executable || !setup.files.some((f) => f.status === 'created'))
    throw Error('Agent setup failed')
  const handler = window.__TAURI_INTERNALS__.transformCallback(() => {})
  const event = 'files-dropped'
  const eventId = await invoke('plugin:event|listen', { event, target: { kind: 'Any' }, handler })
  await invoke('plugin:event|unlisten', { event, eventId })
  for (let n = 0; n < 60 && !document.querySelector('.tile img'); n++)
    await new Promise((r) => setTimeout(r, 50))
  const img = document.querySelector('.tile img')
  if (!img) throw Error(document.body.innerText)
  await img.decode()
  if (img.naturalWidth !== 1) throw Error('Invalid image')
  const clip = library.models[0].files.find((f) => f.group === 'video')
  if (clip) {
    const video = document.createElement('video')
    video.muted = true
    video.playsInline = true
    video.src = convertFileSrc('video', 'forge-media') + '?number=034&path=assets%2Fclip.mp4'
    document.body.appendChild(video)
    await video.play()
    if (!video.videoWidth) throw Error('No video frame')
    await new Promise((resolve, reject) => {
      video.onseeked = resolve
      video.onerror = () => reject(Error('Video seek failed'))
      video.currentTime = video.duration * 0.75
    })
  }
  window.smokeResult =
    'PASS native webview, IPC, agent setup, event permissions, model gallery, image' +
    (clip ? ', video playback and seek' : '')
})().catch((error) => {
  window.smokeResult = 'FAIL ' + (error.message ?? String(error))
})
