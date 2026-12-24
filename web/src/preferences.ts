export function recall(key: string, fallback = '') {
  try {
    return localStorage.getItem('forge3d.' + key) ?? fallback
  } catch {
    return fallback
  }
}
export function remember(key: string, value: string) {
  try {
    localStorage.setItem('forge3d.' + key, value)
  } catch {}
}
