// SPDX-License-Identifier: GPL-3.0-or-later

/** One request at a time; hidden windows keep no polling timer alive. */
let nativeVisible = true
const visibilityListeners = new Set<() => void>()

export function setNativeWindowVisible(visible: boolean): void {
  if (nativeVisible === visible) return
  nativeVisible = visible
  visibilityListeners.forEach(listener => listener())
}

export function isWindowVisible(): boolean {
  return nativeVisible && !document.hidden
}

export function pollWhileVisible(task: () => Promise<unknown>, intervalMs: number, immediate = false): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined
  let pending = false
  let disposed = false

  const schedule = () => {
    if (!disposed && isWindowVisible() && !pending && timer === undefined) {
      timer = setTimeout(() => { timer = undefined; void run() }, intervalMs)
    }
  }
  const run = async () => {
    if (disposed || !isWindowVisible() || pending) return
    pending = true
    try { await task() } catch { /* Transient status failures retry on the next tick. */ }
    finally { pending = false; schedule() }
  }
  const onVisibility = () => {
    if (timer !== undefined) { clearTimeout(timer); timer = undefined }
    if (isWindowVisible()) void run()
  }

  document.addEventListener('visibilitychange', onVisibility)
  visibilityListeners.add(onVisibility)
  if (immediate) void run()
  else schedule()
  return () => {
    disposed = true
    if (timer !== undefined) clearTimeout(timer)
    document.removeEventListener('visibilitychange', onVisibility)
    visibilityListeners.delete(onVisibility)
  }
}
