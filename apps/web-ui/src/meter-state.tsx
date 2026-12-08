// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useSyncExternalStore, type ReactNode } from 'react'
import { getMeters } from './api'
import type { MeterFrame } from './types'
import { isWindowVisible, pollWhileVisible } from './polling'

type MutableFlag = { current: boolean }

const emptyMeters: MeterFrame = {
  seq: 0,
  inputs: Array.from({ length: 8 }, () => ({ peakDb: -120, holdDb: -120 })),
  buses: Array.from({ length: 8 }, () => ({ peakDb: -120, holdDb: -120, lufsS: -120, grDb: 0 })),
  xruns: 0,
  cpuPct: 0,
}

let snapshot = emptyMeters
const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

function publish(next: MeterFrame) {
  if (next.seq === snapshot.seq) return
  snapshot = next
  listeners.forEach(listener => listener())
}

export function MeterPoller({ children, audioChanging }: { children: ReactNode; audioChanging: MutableFlag }) {
  useEffect(() => {
    let disposed = false
    const stop = pollWhileVisible(async () => {
      if (audioChanging.current) return
      const next = await getMeters()
      if (!disposed && !audioChanging.current && isWindowVisible()) publish(next)
    }, 1000 / 20, true)
    return () => {
      disposed = true
      stop()
    }
  }, [audioChanging])

  return children
}

export function useMeterSelector<T>(selector: (meters: MeterFrame) => T): T {
  return useSyncExternalStore(subscribe, () => selector(snapshot), () => selector(emptyMeters))
}
