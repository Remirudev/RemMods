import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef, useState } from 'react'
import { ipc } from '../../lib/ipc'
import { describeForLog, isIpcError } from '../../lib/ipc/ipc-error'
import type { Inspection, InstallOutcome, NameEncoding, RootKind } from '../../lib/ipc/types'
import { logError } from '../../lib/log/frontend-log'
import { storeModsSnapshot } from '../../shared/mods-cache'
import type { QueuedSource } from '../../shared/types'
import {
  buildStartRequest,
  carryChoices,
  DEFAULT_OPTIONS,
  initialChoices,
  startBlockers,
  toInspectRequest,
  withTypedNames,
} from './install-model'
import type {
  FlowStage,
  InspectOptions,
  InstallChoices,
  InstallFlow,
  PreviewNotice,
  TypedNames,
} from './types'
import { useInstallJob } from './use-install-job'

type Keep = 'reset' | 'carry'

// The source is read again with the typed names once typing pauses this long.
const NAME_EDIT_DELAY_MS = 300

// A refusal that means the disk or the inspected targets moved: inspect again and show the new
// preview, once per attempt.
function movedUnderneath(error: unknown): boolean {
  if (!isIpcError(error)) return false
  const appError = error.appError
  return (
    appError.kind === 'stale' ||
    (appError.kind === 'installBlocked' && appError.reason === 'targetChanged')
  )
}

// The install modal's state machine: inspect, preview, run, then done, cancelled or failed.
export function useInstallFlow(source: QueuedSource): InstallFlow {
  const client = useQueryClient()
  const job = useInstallJob()
  const [stage, setStage] = useState<FlowStage>('inspecting')
  const [options, setOptions] = useState<InspectOptions>(DEFAULT_OPTIONS)
  const [inspection, setInspection] = useState<Inspection | null>(null)
  const [choices, setChoices] = useState<InstallChoices | null>(null)
  const [notice, setNotice] = useState<PreviewNotice | null>(null)
  const [outcome, setOutcome] = useState<InstallOutcome | null>(null)
  const [error, setError] = useState<unknown>(null)
  const [reinspecting, setReinspecting] = useState(false)
  const [typedNames, setTypedNames] = useState<TypedNames>({})
  const [author, setAuthor] = useState('')
  const latest = useRef(0)
  const optionsRef = useRef<InspectOptions>(DEFAULT_OPTIONS)
  const typedRef = useRef<TypedNames>({})
  // Set while typed names wait to be read.
  const nameTimer = useRef<ReturnType<typeof setTimeout> | null>(null)

  // Only the newest request may change the state: options change while an earlier one is
  // still being read. Resolves with the inspection it showed, else null.
  const inspect = useCallback(
    async (next: InspectOptions, keep: Keep): Promise<Inspection | null> => {
      const ticket = ++latest.current
      optionsRef.current = next
      setOptions(next)
      setReinspecting(true)
      try {
        const result = await ipc.installInspect(toInspectRequest(source, next))
        if (ticket !== latest.current) return null
        setInspection(result)
        setChoices((previous) =>
          keep === 'carry' && previous ? carryChoices(previous, result) : initialChoices(result),
        )
        setStage('preview')
        return result
      } catch (reason) {
        if (ticket !== latest.current) return null
        logError(`install_inspect failed: ${describeForLog(reason)}`)
        setError(reason)
        setStage('failed')
        return null
      } finally {
        if (ticket === latest.current) setReinspecting(false)
      }
    },
    [source],
  )

  useEffect(() => {
    void inspect(DEFAULT_OPTIONS, 'reset')
  }, [inspect])

  // True when typed names were still waiting.
  const stopNameTimer = useCallback((): boolean => {
    if (nameTimer.current === null) return false
    clearTimeout(nameTimer.current)
    nameTimer.current = null
    return true
  }, [])

  useEffect(
    () => () => {
      stopNameTimer()
    },
    [stopNameTimer],
  )

  const readTypedNames = useCallback(
    () => inspect(withTypedNames(optionsRef.current, typedRef.current), 'carry'),
    [inspect],
  )

  const setName = useCallback(
    (id: number, name: string) => {
      typedRef.current = { ...typedRef.current, [id]: name }
      setTypedNames(typedRef.current)
      stopNameTimer()
      nameTimer.current = setTimeout(() => {
        nameTimer.current = null
        void readTypedNames()
      }, NAME_EDIT_DELAY_MS)
    },
    [readTypedNames, stopNameTimer],
  )

  // Root and encoding give new proposals, so the typed names go.
  const inspectAfresh = (next: InspectOptions) => {
    stopNameTimer()
    typedRef.current = {}
    setTypedNames({})
    void inspect(next, 'reset')
  }

  const handleStartFailure = useCallback(
    (reason: unknown) => {
      const kind = isIpcError(reason) ? reason.appError.kind : null
      if (kind === 'gameRunning') {
        setStage('confirmRunning')
      } else if (kind === 'gameRunningItems') {
        // Item files never move while the game runs, so there is no "install anyway" here.
        setNotice('gameRunningItems')
        setStage('preview')
      } else if (kind === 'installCancelled') {
        setStage('cancelled')
      } else if (kind === 'installBusy') {
        setNotice('busy')
        setStage('preview')
      } else if (movedUnderneath(reason)) {
        setNotice('stale')
        setStage('preview')
        void inspect(optionsRef.current, 'carry')
      } else {
        logError(`install_start failed: ${describeForLog(reason)}`)
        setError(reason)
        setStage('failed')
      }
    },
    [inspect],
  )

  // A name typed right before Install is read first; the install starts only when nothing
  // blocks it then, otherwise the preview shows why. A name typed while that read runs keeps
  // the preview: its own read follows, and Install is clicked again.
  const run = useCallback(
    async (applyWhileRunning: boolean) => {
      let current = inspection
      let decided = choices
      if (stopNameTimer()) {
        const result = await readTypedNames()
        if (nameTimer.current !== null || !result || !decided) return
        decided = carryChoices(decided, result)
        current = result
        if (startBlockers(result, decided).length > 0) return
      }
      if (!current || !decided) return
      setNotice(null)
      setStage('running')
      job.start(buildStartRequest(current, decided, author, applyWhileRunning)).then((result) => {
        storeModsSnapshot(client, result.snapshot)
        setOutcome(result)
        setStage('done')
      }, handleStartFailure)
    },
    [
      inspection,
      choices,
      author,
      stopNameTimer,
      readTypedNames,
      job.start,
      client,
      handleStartFailure,
    ],
  )

  const start = useCallback(
    (applyWhileRunning = false) => {
      void run(applyWhileRunning)
    },
    [run],
  )

  return {
    stage,
    options,
    inspection,
    choices,
    notice,
    outcome,
    error,
    reinspecting,
    progress: job.progress,
    typedNames,
    author,
    setRoot: (root: RootKind) => inspectAfresh({ ...optionsRef.current, root, names: [] }),
    setEncoding: (encoding: NameEncoding) =>
      inspectAfresh({ ...optionsRef.current, encoding, names: [] }),
    setName,
    setAuthor,
    setChoices,
    start,
    cancel: job.cancel,
    backToPreview: () => setStage('preview'),
  }
}
