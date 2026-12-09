import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Inspection, InspectRequest, ModRow, StartRequest } from '../../lib/ipc/types'
import { queryKeys } from '../../shared/query-keys'
import type { QueuedSource } from '../../shared/types'
import { makeModRow, makeSnapshot, TEST_INFO } from '../../test/fixtures'
import { makeCandidate, makeInspection, makeIssue, makeOutcome } from '../../test/install-fixtures'
import { installIpcMock } from '../../test/ipc-mock'
import { renderWithProviders } from '../../test/render'
import { InstallModal } from './InstallModal'

const SOURCE: QueuedSource = { kind: 'token', id: 'src-1', name: 'cool-mod.zip', sourceKind: 'zip' }

const EXISTING = {
  modRef: 'm:cool',
  key: 'Standard:Cool',
  rel: 'Mods/Cool',
  relation: 'sameName' as const,
  ambiguous: false,
}

type Answer = (request: InspectRequest) => Inspection | Promise<Inspection>

// `rows` are the installed mods in the cached list, read once the preview shows.
function renderPreview(answer: Answer, rows: ModRow[] = []) {
  const ipc = installIpcMock(undefined, {
    handlers: {
      install_inspect: (payload) => answer((payload as { request: InspectRequest }).request),
      install_start: () => makeOutcome(['STG']),
    },
  })
  const { queryClient } = renderWithProviders(
    <InstallModal source={SOURCE} remaining={0} onClose={vi.fn()} onStop={vi.fn()} />,
  )
  queryClient.setQueryData(queryKeys.mods, makeSnapshot(rows))
  return ipc
}

function requests(ipc: ReturnType<typeof installIpcMock>): InspectRequest[] {
  return ipc
    .callsOf('install_inspect')
    .map((call) => (call.payload as { request: InspectRequest }).request)
}

function startRequests(ipc: ReturnType<typeof installIpcMock>): StartRequest[] {
  return ipc
    .callsOf('install_start')
    .map((call) => (call.payload as { request: StartRequest }).request)
}

function byAuthor(name: string, author: string): ModRow {
  return makeModRow(name, {
    info: { ...TEST_INFO, author, defaulted: { ...TEST_INFO.defaulted, author: false } },
  })
}

// One inspection per name, so a start shows which one it used.
function inspectionNamed(name: string, overrides: Partial<Inspection> = {}): Inspection {
  return makeInspection([makeCandidate(0, name)], {
    id: `insp-${name.toLowerCase().padEnd(32, '0')}`,
    ...overrides,
  })
}

const installButton = () => screen.getByRole('button', { name: 'Install' })

describe('InstallPreview', () => {
  beforeEach(() => vi.restoreAllMocks())

  it('shows the source, the root with its reason and the candidates', async () => {
    renderPreview(() =>
      makeInspection([makeCandidate(0, 'Cool', { inner: 'Cool', shippedOff: 1 })]),
    )
    expect(await screen.findByText('cool-mod.zip')).toBeVisible()
    expect(screen.getByText('ZIP')).toBeVisible()
    expect(screen.getByRole('combobox', { name: 'Install into' })).toHaveValue('Mods')
    expect(screen.getByText('The usual folder for pak mods.')).toBeVisible()
    expect(screen.getByRole('checkbox', { name: 'Install Cool' })).toBeChecked()
    expect(screen.getByText(/Ships switched off: 1/)).toBeVisible()
    expect(screen.queryByRole('combobox', { name: 'File name encoding' })).not.toBeInTheDocument()
    expect(installButton()).toBeEnabled()
  })

  it('offers the encoding only for legacy names and inspects again when it changes', async () => {
    const user = userEvent.setup()
    const ipc = renderPreview((request) =>
      makeInspection([makeCandidate(0, 'Cool')], {
        legacyNames: true,
        encoding: request.encoding,
        issues: [makeIssue('legacyNames', 'info')],
      }),
    )
    await user.click(await screen.findByRole('combobox', { name: 'File name encoding' }))
    await user.click(await screen.findByRole('option', { name: 'Shift_JIS (Japanese)' }))
    await waitFor(() => expect(requests(ipc)).toHaveLength(2))
    expect(requests(ipc)[1]).toMatchObject({ encoding: 'shiftJis', root: null, names: [] })
  })

  it('inspects again with the chosen root', async () => {
    const user = userEvent.setup()
    const ipc = renderPreview((request) =>
      makeInspection([makeCandidate(0, 'Cool')], {
        root: request.root ?? 'standard',
        rootReason: request.root ? 'chosen' : 'default',
      }),
    )
    await user.click(await screen.findByRole('combobox', { name: 'Install into' }))
    await user.click(await screen.findByRole('option', { name: 'LogicMods' }))
    await waitFor(() => expect(requests(ipc)[1]).toMatchObject({ root: 'logic' }))
    expect(await screen.findByText('You chose this folder.')).toBeVisible()
  })

  it('inspects again with the edited name', async () => {
    const user = userEvent.setup()
    const ipc = renderPreview((request) => {
      const name = request.names[0]?.name ?? 'Cool'
      return makeInspection([makeCandidate(0, name)])
    })
    const box = await screen.findByRole('textbox', { name: 'Folder name of Cool' })
    await user.clear(box)
    await user.type(box, 'Better')
    await waitFor(() => expect(requests(ipc)).toHaveLength(2), { timeout: 3000 })
    expect(requests(ipc)[1]?.names).toEqual([{ id: 0, name: 'Better' }])
    expect(await screen.findByRole('textbox', { name: 'Folder name of Better' })).toHaveValue(
      'Better',
    )
  })

  it('asks who made the mod, suggests the authors already installed and installs with it', async () => {
    const user = userEvent.setup()
    const ipc = renderPreview(
      () => makeInspection([makeCandidate(0, 'Cool')]),
      [byAuthor('Knit', 'Finemod'), byAuthor('Zhuyuan', 'PRD'), makeModRow('Plain')],
    )
    const author = await screen.findByRole('combobox', { name: 'Author' })
    expect(author).toHaveValue('')
    await user.click(author)
    expect(await screen.findByRole('option', { name: 'Finemod' })).toBeVisible()
    expect(screen.queryByRole('option', { name: 'Unknown' })).not.toBeInTheDocument()
    await user.click(screen.getByRole('option', { name: 'PRD' }))
    expect(author).toHaveValue('PRD')
    await user.click(installButton())
    await waitFor(() => expect(startRequests(ipc)).toHaveLength(1))
    expect(startRequests(ipc)[0]?.author).toBe('PRD')
  })

  it('keeps the author when the folder changes', async () => {
    const user = userEvent.setup()
    const ipc = renderPreview((request) =>
      makeInspection([makeCandidate(0, 'Cool')], {
        root: request.root ?? 'standard',
        rootReason: request.root ? 'chosen' : 'default',
      }),
    )
    await user.type(await screen.findByRole('combobox', { name: 'Author' }), 'Finemod')
    await user.click(screen.getByRole('combobox', { name: 'Install into' }))
    await user.click(await screen.findByRole('option', { name: 'LogicMods' }))
    expect(await screen.findByText('You chose this folder.')).toBeVisible()
    expect(screen.getByRole('combobox', { name: 'Author' })).toHaveValue('Finemod')
    await user.click(installButton())
    await waitFor(() => expect(startRequests(ipc)).toHaveLength(1))
    expect(startRequests(ipc)[0]?.author).toBe('Finemod')
  })

  it('labels the name box and reads a name typed right before Install first', async () => {
    const ipc = renderPreview((request) => inspectionNamed(request.names[0]?.name ?? 'Mods'))
    const box = await screen.findByRole('textbox', { name: 'Folder name of Mods' })
    expect(screen.getByText('Name')).toBeVisible()
    fireEvent.change(box, { target: { value: 'CombatKnit' } })
    fireEvent.click(installButton())
    await waitFor(() => expect(startRequests(ipc)).toHaveLength(1))
    expect(requests(ipc).at(-1)?.names).toEqual([{ id: 0, name: 'CombatKnit' }])
    expect(startRequests(ipc)[0]?.inspection).toBe(inspectionNamed('CombatKnit').id)
  })

  it('waits for the next read when a name is typed while Install reads the last one', async () => {
    const held: Array<() => void> = []
    const ipc = renderPreview((request) => {
      const result = inspectionNamed(request.names[0]?.name ?? 'Mods')
      if (request.names[0]?.name !== 'Knit') return result
      return new Promise((resolve) => held.push(() => resolve(result)))
    })
    const box = await screen.findByRole('textbox', { name: 'Folder name of Mods' })
    fireEvent.change(box, { target: { value: 'Knit' } })
    fireEvent.click(installButton())
    await waitFor(() => expect(held).toHaveLength(1))
    fireEvent.change(box, { target: { value: 'CombatKnit' } })
    held[0]?.()
    await waitFor(() =>
      expect(requests(ipc).at(-1)?.names).toEqual([{ id: 0, name: 'CombatKnit' }]),
    )
    await waitFor(() => expect(installButton()).toBeEnabled())
    expect(startRequests(ipc)).toHaveLength(0)
    expect(box).toHaveValue('CombatKnit')
    fireEvent.click(installButton())
    await waitFor(() => expect(startRequests(ipc)).toHaveLength(1))
    expect(startRequests(ipc)[0]?.inspection).toBe(inspectionNamed('CombatKnit').id)
  })

  it('stays in the preview when the name typed right before Install needs a decision', async () => {
    const ipc = renderPreview((request) => {
      const name = request.names[0]?.name ?? 'Mods'
      return inspectionNamed(name, {
        candidates: [makeCandidate(0, name, name === 'Cool' ? { existing: EXISTING } : {})],
      })
    })
    const box = await screen.findByRole('textbox', { name: 'Folder name of Mods' })
    fireEvent.change(box, { target: { value: 'Cool' } })
    fireEvent.click(installButton())
    expect(await screen.findByText('Confirm which installed mods to replace.')).toBeVisible()
    expect(box).toHaveValue('Cool')
    expect(startRequests(ipc)).toHaveLength(0)
  })

  it('offers variants as radios with the first selected', async () => {
    const user = userEvent.setup()
    renderPreview(() =>
      makeInspection(
        [
          makeCandidate(0, 'Cool A', { group: 0 }),
          makeCandidate(1, 'Cool B', { group: 0, selected: false }),
        ],
        { groups: [{ id: 0, candidates: [0, 1] }] },
      ),
    )
    const first = await screen.findByRole('radio', { name: 'Install Cool A' })
    const second = screen.getByRole('radio', { name: 'Install Cool B' })
    expect(first).toBeChecked()
    expect(second).not.toBeChecked()
    await user.click(second)
    expect(second).toBeChecked()
    expect(first).not.toBeChecked()
  })

  it('needs the replace switch before it can start', async () => {
    const user = userEvent.setup()
    renderPreview(() => makeInspection([makeCandidate(0, 'Cool', { existing: EXISTING })]))
    const replace = await screen.findByRole('switch', { name: /Replaces “Mods\/Cool”/ })
    expect(installButton()).toBeDisabled()
    expect(screen.getByText('Confirm which installed mods to replace.')).toBeVisible()
    await user.click(replace)
    expect(installButton()).toBeEnabled()
  })

  it('lists the item files and asks before replacing one RemMods did not install', async () => {
    const user = userEvent.setup()
    const ipc = renderPreview(() =>
      makeInspection([
        makeCandidate(0, 'CombatKnit_finemod', {
          itemFiles: [
            { name: '(Finemod)CombatKnit.tkmod', state: 'foreign', owner: null },
            { name: '(Finemod)CombatKnitACC1.tkmod', state: 'new', owner: null },
          ],
        }),
      ]),
    )
    const items = await screen.findByTestId('item-files')
    expect(within(items).getByText(/2 item files \(\.tkmod\)/)).toBeVisible()
    expect(within(items).getByText('(Finemod)CombatKnit.tkmod')).toBeVisible()
    expect(within(items).getByText(/a file with this name is already there/)).toBeVisible()
    expect(within(items).getByText(/goes into the item folder/)).toBeVisible()
    expect(installButton()).toBeDisabled()
    expect(
      screen.getByText('Decide whether to replace the item files already in the item folder.'),
    ).toBeVisible()

    await user.click(within(items).getByRole('switch', { name: /Replace the files already there/ }))
    await user.click(installButton())

    await waitFor(() => expect(startRequests(ipc)).toHaveLength(1))
    expect(startRequests(ipc)[0]?.picks).toEqual([{ id: 0, replace: false, replaceItems: true }])
  })

  it('names the mod that owns an item file', async () => {
    renderPreview(() =>
      makeInspection(
        [
          makeCandidate(0, 'Other', {
            itemFiles: [
              {
                name: '(Finemod)CombatKnit.tkmod',
                state: 'owned',
                owner: 'Standard:CombatKnit_finemod',
              },
            ],
          }),
        ],
        { blocked: true, issues: [makeIssue('itemFileOwned', 'block')] },
      ),
    )
    const items = await screen.findByTestId('item-files')
    expect(within(items).getByText(/belongs to CombatKnit_finemod/)).toBeVisible()
    expect(within(items).queryByRole('switch')).not.toBeInTheDocument()
    expect(installButton()).toBeDisabled()
  })

  it('points an ambiguous match to Repair and stays blocked', async () => {
    renderPreview(() =>
      makeInspection([makeCandidate(0, 'Cool', { existing: { ...EXISTING, ambiguous: true } })]),
    )
    expect(await screen.findByText(/Resolve that in Repair first/)).toBeVisible()
    expect(screen.queryByRole('switch')).not.toBeInTheDocument()
    expect(installButton()).toBeDisabled()
  })

  it('asks which file of a case clash to keep', async () => {
    const user = userEvent.setup()
    renderPreview(() =>
      makeInspection([makeCandidate(0, 'Cool')], {
        clashes: [{ id: 0, paths: ['Cool/A.pak', 'Cool/a.pak'] }],
        issues: [makeIssue('caseClash', 'warn')],
      }),
    )
    const picker = await screen.findByTestId('case-clashes')
    expect(installButton()).toBeDisabled()
    await user.click(within(picker).getByRole('radio', { name: 'Cool/a.pak' }))
    expect(installButton()).toBeEnabled()
  })

  it('lists the issues by severity, blocks first', async () => {
    renderPreview(() =>
      makeInspection([makeCandidate(0, 'Cool')], {
        blocked: true,
        issues: [
          makeIssue('link', 'info', { count: 2 }),
          makeIssue('noPayload', 'block'),
          makeIssue('pathTooLong', 'warn', { count: 3 }),
        ],
      }),
    )
    const list = await screen.findByTestId('install-issues')
    const headings = within(list).getAllByText(/Blocking|Check these|For your information/)
    expect(headings.map((heading) => heading.textContent)).toEqual([
      'Blocking',
      'Check these',
      'For your information',
    ])
    expect(within(list).getByText('Links in the archive are skipped: 2')).toBeVisible()
    expect(installButton()).toBeDisabled()
  })

  it('shows the automatic rename switch only when names need fixing', async () => {
    const user = userEvent.setup()
    renderPreview(() =>
      makeInspection(
        [makeCandidate(0, 'Co:ol', { nameIssue: 'forbidden_char', fixedName: 'Co_ol' })],
        {
          issues: [makeIssue('invalidName', 'warn')],
        },
      ),
    )
    expect(await screen.findByText('Will be renamed to “Co_ol”.')).toBeVisible()
    const rename = screen.getByRole('switch', { name: /Rename automatically/ })
    expect(rename).toBeChecked()
    await user.click(rename)
    expect(installButton()).toBeDisabled()
    expect(
      screen.getByText('Turn on automatic renaming, or rename the mods yourself.'),
    ).toBeVisible()
  })
  it('shows each part with its folder and no root picker when the archive names several', async () => {
    const user = userEvent.setup()
    const ipc = renderPreview(() =>
      makeInspection(
        [
          makeCandidate(0, 'STG', { files: 3, payload: 3 }),
          makeCandidate(1, 'SM5_THE_MOON_Ver2', { root: 'legacy', files: 1 }),
        ],
        {
          rootReason: 'pathSegment',
          roots: ['standard', 'legacy'],
          issues: [
            makeIssue('outsideRoot', 'info', { count: 5, path: 'SM5_THE_MOON/Preview.png' }),
          ],
        },
      ),
    )
    const roots = await screen.findByTestId('install-roots')
    expect(within(roots).getByText('Mods and ~mods')).toBeVisible()
    expect(within(roots).getByText(/each part goes into its own folder/)).toBeVisible()
    expect(screen.queryByRole('combobox', { name: 'Install into' })).not.toBeInTheDocument()
    const rows = screen.getAllByTestId('candidate')
    expect(within(rows[0] as HTMLElement).getByText('into Mods')).toBeVisible()
    expect(within(rows[1] as HTMLElement).getByText('into ~mods')).toBeVisible()
    expect(screen.getByText('Files outside the mod folders are skipped: 5')).toBeVisible()
    await user.click(installButton())
    await waitFor(() => expect(ipc.callsOf('install_start')).toHaveLength(1))
    const [request] = startRequests(ipc)
    expect(request?.picks).toEqual([
      { id: 0, replace: false, replaceItems: false },
      { id: 1, replace: false, replaceItems: false },
    ])
  })

  it('shows no folder per part for an archive with one root', async () => {
    renderPreview(() => makeInspection([makeCandidate(0, 'Cool'), makeCandidate(1, 'Other')]))
    expect(await screen.findByRole('combobox', { name: 'Install into' })).toBeVisible()
    expect(screen.queryByTestId('install-roots')).not.toBeInTheDocument()
    expect(screen.queryByText('into Mods')).not.toBeInTheDocument()
  })

  it('names the folders found when paks lie both inside and outside them', async () => {
    renderPreview(() =>
      makeInspection([makeCandidate(0, 'A')], {
        blocked: true,
        rootReason: 'pathSegment',
        roots: ['standard', 'legacy'],
        issues: [makeIssue('mixedRoots', 'block', { path: 'Extra/b.pak' })],
      }),
    )
    const list = await screen.findByTestId('install-issues')
    expect(
      within(list).getByText(
        /Some pak files are in Mods and ~mods, others in no mod folder.*install each folder on its own/,
      ),
    ).toBeVisible()
    expect(within(list).getByText('Extra/b.pak')).toBeVisible()
    expect(installButton()).toBeDisabled()
  })

  it('names the folder in the archive, not the chosen one, when paks lie outside it', async () => {
    renderPreview(() =>
      makeInspection([makeCandidate(0, 'A', { root: 'logic' })], {
        blocked: true,
        detectedRoot: 'standard',
        rootReason: 'chosen',
        root: 'logic',
        issues: [makeIssue('mixedRoots', 'block', { path: 'Extra/b.pak' })],
      }),
    )
    const list = await screen.findByTestId('install-issues')
    expect(
      within(list).getByText(/Some pak files are in Mods, others in no mod folder/),
    ).toBeVisible()
  })
})
