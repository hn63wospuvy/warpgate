<script lang="ts">
    import {
        ArrowUp,
        ChevronDown,
        ChevronRight,
        ChevronUp,
        CircleAlert,
        CircleCheck,
        CloudUpload,
        CornerLeftUp,
        Download,
        Folder,
        FolderPlus,
        Info,
        Pencil,
        RefreshCw,
        Trash2,
        Upload,
        X,
    } from '@lucide/svelte'
    import { showToast } from 'common/ui/toast'
    import {
        joinPath,
        parentPath,
        type SftpClient,
        type SftpEntry,
        SftpError,
    } from 'gateway/lib/sftp'
    import { tick, untrack } from 'svelte'
    import { SvelteSet } from 'svelte/reactivity'
    import FilePreview from './FilePreview.svelte'
    import { entryIcon, formatModified, formatSize, shortPath } from './format'
    import type { Transfer, TransferManager } from './transfers.svelte'

    interface Props {
        client: SftpClient
        transfers: TransferManager
        /** Shell working directory from OSC 7, null until the shell reports one */
        terminalCwd: string | null
        /** Show a close button (drawer layout) */
        closable?: boolean
        onClose?: () => void
        /** The very first listing failed with 403/404: SFTP is not usable on this target */
        onUnavailable: (message: string) => void
        /** Called once the first listing attempt finished without making SFTP unavailable */
        onSettled?: () => void
        /** Current folder, for the terminal's drop zone */
        path?: string | null
        home?: string | null
    }

    let {
        client,
        transfers,
        terminalCwd,
        closable = false,
        onClose,
        onUnavailable,
        onSettled,
        path = $bindable(null),
        home = $bindable(null),
    }: Props = $props()

    const FOLLOW_KEY = 'warpgateWebSSHFollowTerminal'

    let entries: SftpEntry[] = $state([])
    let loading = $state(false)
    let error: string | null = $state(null)
    let loadedOnce = $state(false)
    let settled = false
    let requestSeq = 0

    const selected = new SvelteSet<string>()
    let confirmDelete = $state(false)
    let busy = $state(false)

    let newFolder = $state(false)
    let newFolderName = $state('')
    let renaming: string | null = $state(null)
    let renameValue = $state('')
    let committing = false

    let preview: { entry: SftpEntry; path: string } | null = $state(null)
    let dragOver = $state(false)
    let transfersOpen = $state(true)
    let showOscHelp = $state(false)

    let follow = $state(localStorage.getItem(FOLLOW_KEY) !== '0')
    const canFollow = $derived(terminalCwd !== null)
    const following = $derived(follow && canFollow)

    $effect(() => {
        localStorage.setItem(FOLLOW_KEY, follow ? '1' : '0')
    })

    const sorted = $derived(
        entries.slice().sort((a, b) => {
            const ad = a.kind === 'dir' ? 0 : 1
            const bd = b.kind === 'dir' ? 0 : 1
            return ad - bd || a.name.localeCompare(b.name)
        }),
    )

    const crumbs = $derived.by(() => {
        if (!path) {
            return []
        }
        const parts = path.split('/').filter(Boolean)
        return [
            { label: '/', path: '/' },
            ...parts.map((p, i) => ({
                label: p,
                path: `/${parts.slice(0, i + 1).join('/')}`,
            })),
        ]
    })

    const selectedEntries = $derived(sorted.filter(e => selected.has(e.name)))
    const allChecked = $derived(
        sorted.length > 0 && selected.size === sorted.length,
    )
    const someChecked = $derived(selected.size > 0 && !allChecked)

    function errorText(e: unknown): string {
        return e instanceof Error ? e.message : String(e)
    }

    function resetDirState() {
        selected.clear()
        confirmDelete = false
        newFolder = false
        renaming = null
        preview = null
    }

    async function load(target: string | null, keepState = false) {
        const seq = ++requestSeq
        loading = true
        if (!keepState) {
            error = null
        }
        try {
            const listing = await client.list(target ?? '')
            if (seq !== requestSeq) {
                return
            }
            if (!loadedOnce) {
                home = listing.path
                loadedOnce = true
            }
            if (listing.path !== path) {
                resetDirState()
            } else {
                // Drop selections of entries that disappeared
                const names = new Set(listing.entries.map(e => e.name))
                for (const name of [...selected]) {
                    if (!names.has(name)) {
                        selected.delete(name)
                    }
                }
            }
            path = listing.path
            entries = listing.entries
            error = null
        } catch (e) {
            if (seq !== requestSeq) {
                return
            }
            const status = e instanceof SftpError ? e.status : 0
            if (!loadedOnce && (status === 404 || status === 403)) {
                settled = true
                onUnavailable(
                    status === 403
                        ? 'File transfer is not permitted on this target.'
                        : 'File transfer is not available: the target has no SFTP subsystem.',
                )
                return
            }
            error =
                status === 404 && target
                    ? `${target} does not exist or is not a folder.`
                    : status === 403
                      ? `Permission denied: ${errorText(e)}`
                      : errorText(e)
        } finally {
            if (seq === requestSeq) {
                loading = false
            }
            if (!settled) {
                settled = true
                onSettled?.()
            }
        }
    }

    function navigate(target: string) {
        if (target !== path) {
            resetDirState()
        }
        load(target)
    }

    /** Navigation initiated from the panel detaches it from the terminal */
    function navigateManually(target: string) {
        if (following && target !== terminalCwd) {
            follow = false
        }
        navigate(target)
    }

    function refresh() {
        if (path) {
            load(path, true)
        }
    }

    // Initial listing: the terminal's folder if known and followed, home otherwise
    load(untrack(() => (follow && terminalCwd ? terminalCwd : null)))

    $effect(() => {
        const cwd = terminalCwd
        if (!follow || !cwd) {
            return
        }
        untrack(() => {
            if (cwd !== path) {
                navigate(cwd)
            }
        })
    })

    $effect(() =>
        transfers.onUploaded(dir => {
            if (dir === path) {
                refresh()
            }
        }),
    )

    function toggleFollow() {
        if (!canFollow) {
            showOscHelp = !showOscHelp
            return
        }
        follow = !follow
        if (follow && terminalCwd && terminalCwd !== path) {
            navigate(terminalCwd)
        }
    }

    function toggleAll() {
        if (allChecked) {
            selected.clear()
        } else {
            for (const e of sorted) {
                selected.add(e.name)
            }
        }
        confirmDelete = false
    }

    function toggleOne(name: string) {
        if (selected.has(name)) {
            selected.delete(name)
        } else {
            selected.add(name)
        }
        confirmDelete = false
    }

    function clearSelection() {
        selected.clear()
        confirmDelete = false
    }

    async function openEntry(entry: SftpEntry) {
        if (renaming === entry.name || !path) {
            return
        }
        const full = joinPath(path, entry.name)
        let resolved = entry
        if (entry.kind === 'symlink') {
            try {
                resolved = { ...(await client.stat(full)), name: entry.name }
            } catch (e) {
                showToast(`Couldn't follow link: ${errorText(e)}`)
                return
            }
        }
        if (resolved.kind === 'dir') {
            navigateManually(full)
        } else {
            preview = { entry: resolved, path: full }
        }
    }

    function downloadEntries(list: SftpEntry[]) {
        if (!path) {
            return
        }
        const files = list.filter(e => e.kind !== 'dir')
        const skipped = list.length - files.length
        const dir = path
        files.forEach((entry, i) => {
            // Stagger so that browsers don't drop all but the first download
            setTimeout(
                () => client.download(joinPath(dir, entry.name)),
                i * 400,
            )
        })
        if (files.length) {
            showToast(
                files.length === 1
                    ? `Downloading ${files[0]?.name}`
                    : `Downloading ${files.length} files`,
            )
        }
        if (skipped) {
            showToast(
                files.length
                    ? `Downloading ${files.length} file(s); folders can't be downloaded`
                    : "Folders can't be downloaded, select files instead",
            )
        }
    }

    function upload(files: FileList | File[] | null | undefined) {
        const list = Array.from(files ?? [])
        if (!list.length || !path) {
            return
        }
        transfers.upload(list, path)
        transfersOpen = true
        showToast(
            `Uploading ${list.length} file${list.length > 1 ? 's' : ''} to ${shortPath(path, home)}`,
        )
    }

    function onPick(e: Event) {
        const input = e.currentTarget as HTMLInputElement
        upload(input.files)
        input.value = ''
    }

    function hasFiles(e: DragEvent): boolean {
        return !!e.dataTransfer?.types.includes('Files')
    }

    function onDragOver(e: DragEvent) {
        if (!hasFiles(e) || !path) {
            return
        }
        e.preventDefault()
        e.stopPropagation()
        if (e.dataTransfer) {
            e.dataTransfer.dropEffect = 'copy'
        }
        dragOver = true
    }

    function onDragLeave(e: DragEvent) {
        const el = e.currentTarget as HTMLElement
        if (el.contains(e.relatedTarget as Node | null)) {
            return
        }
        dragOver = false
    }

    function onDrop(e: DragEvent) {
        if (!hasFiles(e)) {
            return
        }
        e.preventDefault()
        e.stopPropagation()
        dragOver = false
        upload(e.dataTransfer?.files)
    }

    function validName(name: string): string | null {
        if (!name || name === '.' || name === '..') {
            return 'Enter a name'
        }
        if (name.includes('/')) {
            return 'Names cannot contain "/"'
        }
        return null
    }

    function startNewFolder() {
        renaming = null
        newFolder = true
        newFolderName = ''
    }

    async function commitNewFolder(cancel = false) {
        if (committing || !newFolder) {
            return
        }
        const name = newFolderName.trim()
        if (cancel || !name) {
            newFolder = false
            return
        }
        const invalid = validName(name)
        if (invalid || !path) {
            showToast(invalid ?? 'No folder open')
            return
        }
        committing = true
        busy = true
        try {
            await client.mkdir(joinPath(path, name))
            newFolder = false
            showToast(`Created ${name}`)
            refresh()
        } catch (e) {
            error = `Couldn't create folder: ${errorText(e)}`
        } finally {
            committing = false
            busy = false
        }
    }

    function startRename() {
        const entry = selectedEntries[0]
        if (!entry) {
            return
        }
        newFolder = false
        renaming = entry.name
        renameValue = entry.name
    }

    async function commitRename(cancel = false) {
        if (committing || renaming === null) {
            return
        }
        const from = renaming
        const to = renameValue.trim()
        if (cancel || !to || to === from) {
            renaming = null
            return
        }
        const invalid = validName(to)
        if (invalid || !path) {
            showToast(invalid ?? 'No folder open')
            return
        }
        committing = true
        busy = true
        try {
            await client.rename(joinPath(path, from), joinPath(path, to))
            renaming = null
            selected.clear()
            showToast(`Renamed to ${to}`)
            refresh()
        } catch (e) {
            error = `Couldn't rename ${from}: ${errorText(e)}`
            renaming = null
        } finally {
            committing = false
            busy = false
        }
    }

    async function doDelete() {
        if (!path || !selected.size) {
            return
        }
        const dir = path
        const names = [...selected]
        busy = true
        try {
            await client.delete(names.map(n => joinPath(dir, n)))
            showToast(
                `Deleted ${names.length} item${names.length > 1 ? 's' : ''}`,
            )
            selected.clear()
        } catch (e) {
            error = `Couldn't delete: ${errorText(e)}`
        } finally {
            confirmDelete = false
            busy = false
            refresh()
        }
    }

    function indeterminate(node: HTMLInputElement, value: boolean) {
        node.indeterminate = value
        return {
            update(v: boolean) {
                node.indeterminate = v
            },
        }
    }

    function autofocus(node: HTMLInputElement) {
        tick().then(() => {
            node.focus()
            node.select()
        })
    }

    function inputKeys(commit: (cancel?: boolean) => void) {
        return (e: KeyboardEvent) => {
            if (e.key === 'Enter') {
                e.preventDefault()
                commit()
            } else if (e.key === 'Escape') {
                e.preventDefault()
                commit(true)
            }
        }
    }

    function transferMeta(x: Transfer): string {
        switch (x.status) {
            case 'active': {
                const pct = x.size
                    ? Math.min(100, Math.round((x.loaded / x.size) * 100))
                    : 0
                return x.speed
                    ? `${pct}% · ${formatSize(x.speed)}/s`
                    : `${pct}%`
            }
            case 'done':
                return `Uploaded to ${shortPath(x.dir, home)}`
            case 'cancelled':
                return 'Cancelled'
            case 'conflict':
                return 'Already exists'
            default:
                return x.error ?? 'Failed'
        }
    }

    function transferPct(x: Transfer): number {
        if (x.status === 'done') {
            return 100
        }
        return x.size ? Math.min(100, (x.loaded / x.size) * 100) : 0
    }

    const transferRows = $derived(transfers.transfers.slice().reverse())
    const transferSummary = $derived(
        transfers.activeCount
            ? `${transfers.activeCount} in progress`
            : 'all finished',
    )
</script>

<section
    class="files"
    aria-label="File browser"
    ondragover={onDragOver}
    ondragleave={onDragLeave}
    ondrop={onDrop}
>
    <div class="head">
        <div class="title">Files</div>
        <div class="follow-wrap">
            <button
                type="button"
                class="follow"
                class:disabled={!canFollow}
                role="switch"
                aria-checked={following}
                aria-disabled={!canFollow}
                title={canFollow
                    ? 'Keep this panel in the same folder as the terminal'
                    : 'Your shell does not report its folder (OSC 7). Click for setup instructions.'}
                onclick={toggleFollow}
            >
                Follow terminal
                <span class="track" class:on={following}
                    ><span class="knob"></span></span
                >
            </button>
            {#if !canFollow}
                <button
                    type="button"
                    class="info-btn"
                    aria-label="How to enable Follow terminal"
                    onclick={() => (showOscHelp = !showOscHelp)}
                >
                    <Info size={14} />
                </button>
            {/if}
            {#if showOscHelp && !canFollow}
                <div
                    class="osc-help"
                    role="dialog"
                    aria-label="Follow terminal setup"
                >
                    <div class="osc-title">Let the panel follow your shell</div>
                    <p>
                        Your shell must report its working directory with the
                        OSC 7 escape sequence. Add one line to your shell's
                        startup file on the target:
                    </p>
                    <div class="osc-label">bash (~/.bashrc)</div>
                    <code
                        >PROMPT_COMMAND='printf "\033]7;file://%s%s\007"
                        "$HOSTNAME" "$PWD"'</code
                    >
                    <div class="osc-label">zsh (~/.zshrc)</div>
                    <code
                        >precmd() {'{'} printf '\033]7;file://%s%s\007' "$HOST"
                        "$PWD" {'}'}</code
                    >
                    <p class="muted">
                        Then open a new shell. Many distributions already do
                        this (e.g. via vte.sh).
                    </p>
                    <button
                        type="button"
                        class="link-btn"
                        onclick={() => (showOscHelp = false)}
                    >
                        Got it
                    </button>
                </div>
            {/if}
        </div>
        {#if closable}
            <button
                type="button"
                class="icon-btn"
                aria-label="Close files"
                onclick={onClose}
            >
                <X size={16} />
            </button>
        {/if}
    </div>

    <div class="crumbs">
        {#each crumbs as crumb, i (crumb.path)}
            {#if i > 1}
                <ChevronRight size={12} class="sep" />
            {/if}
            <button
                type="button"
                class="crumb"
                class:last={i === crumbs.length - 1}
                onclick={() => navigateManually(crumb.path)}
            >
                {crumb.label}
            </button>
        {/each}
        <div class="grow"></div>
        <button
            type="button"
            class="icon-btn small"
            aria-label="Refresh"
            title="Refresh"
            disabled={!path || loading}
            onclick={refresh}
        >
            <RefreshCw size={13} class={loading ? 'spin' : ''} />
        </button>
    </div>

    <div class="toolbar">
        {#if !selected.size}
            <label class="accent-btn" class:disabled={!path}>
                <Upload size={14} />Upload
                <input
                    type="file"
                    multiple
                    disabled={!path}
                    onchange={onPick}
                    hidden
                >
            </label>
            <button
                type="button"
                class="outline-btn"
                disabled={!path || busy}
                onclick={startNewFolder}
            >
                <FolderPlus size={14} />New folder
            </button>
            <div class="grow"></div>
            <span class="count"
                >{sorted.length} {sorted.length === 1 ? 'item' : 'items'}</span
            >
        {:else}
            <button
                type="button"
                class="icon-btn"
                aria-label="Clear selection"
                onclick={clearSelection}
            >
                <X size={15} />
            </button>
            <span class="sel-count">{selected.size} selected</span>
            <div class="grow"></div>
            <button
                type="button"
                class="accent-btn"
                onclick={() => downloadEntries(selectedEntries)}
            >
                <Download size={14} />Download
            </button>
            {#if selected.size === 1}
                <button
                    type="button"
                    class="outline-btn square"
                    aria-label="Rename"
                    title="Rename"
                    disabled={busy}
                    onclick={startRename}
                >
                    <Pencil size={14} />
                </button>
            {/if}
            <button
                type="button"
                class="danger-btn square"
                aria-label="Delete"
                title="Delete"
                disabled={busy}
                onclick={() => (confirmDelete = true)}
            >
                <Trash2 size={14} />
            </button>
        {/if}
    </div>

    {#if confirmDelete && selected.size}
        <div class="confirm">
            <span
                >Delete {selected.size}
                {selected.size === 1 ? 'item' : 'items'}
                permanently?{selectedEntries.some(e => e.kind === 'dir')
                    ? ' Folders are deleted with their contents.'
                    : ''}</span
            >
            <button
                type="button"
                class="outline-btn tiny"
                onclick={() => (confirmDelete = false)}
            >
                Cancel
            </button>
            <button
                type="button"
                class="solid-danger tiny"
                disabled={busy}
                onclick={doDelete}
            >
                Delete
            </button>
        </div>
    {/if}

    {#if error}
        <div class="error" role="alert">
            <CircleAlert size={14} />
            <span>{error}</span>
            <button
                type="button"
                class="icon-btn small"
                aria-label="Dismiss error"
                onclick={() => (error = null)}
            >
                <X size={13} />
            </button>
        </div>
    {/if}

    <div class="list" class:stale={loading && loadedOnce}>
        {#if newFolder}
            <div class="new-folder">
                <Folder size={18} />
                <input
                    use:autofocus
                    bind:value={newFolderName}
                    onkeydown={inputKeys(commitNewFolder)}
                    onblur={() => commitNewFolder()}
                    placeholder="Folder name"
                    aria-label="New folder name"
                    spellcheck="false"
                    autocomplete="off"
                >
                <button
                    type="button"
                    class="accent-btn tiny"
                    onmousedown={e => e.preventDefault()}
                    onclick={() => commitNewFolder()}
                >
                    Create
                </button>
            </div>
        {/if}

        <div class="list-head">
            <input
                type="checkbox"
                checked={allChecked}
                use:indeterminate={someChecked}
                disabled={!sorted.length}
                onchange={toggleAll}
                aria-label="Select all"
            >
            <span class="h-name">Name</span>
            <span class="h-size">Size</span>
            <span class="h-action"></span>
        </div>

        {#if path && path !== '/'}
            {@const parent = parentPath(path)}
            <button
                type="button"
                class="up-row"
                onclick={() => navigateManually(parent)}
            >
                <span class="spacer"></span>
                <CornerLeftUp size={16} />..
            </button>
        {/if}

        {#each sorted as entry (entry.name)}
            {@const Icon = entryIcon(entry)}
            {@const checked = selected.has(entry.name)}
            <div class="entry" class:checked>
                <input
                    type="checkbox"
                    {checked}
                    onchange={() => toggleOne(entry.name)}
                    aria-label="Select {entry.name}"
                >
                <span class="icon" class:dir={entry.kind === 'dir'}
                    ><Icon size={18} /></span
                >
                {#if renaming === entry.name}
                    <input
                        class="rename"
                        use:autofocus
                        bind:value={renameValue}
                        onkeydown={inputKeys(commitRename)}
                        onblur={() => commitRename()}
                        aria-label="New name"
                        spellcheck="false"
                        autocomplete="off"
                    >
                {:else}
                    <button
                        type="button"
                        class="name-btn"
                        onclick={() => openEntry(entry)}
                        title={entry.name}
                    >
                        <span class="name">{entry.name}</span>
                        <span class="mod"
                            >{formatModified(entry.modified)}</span
                        >
                    </button>
                {/if}
                <span class="size"
                    >{entry.kind === 'dir' ? '—' : formatSize(entry.size)}</span
                >
                {#if entry.kind !== 'dir'}
                    <button
                        type="button"
                        class="row-dl"
                        aria-label="Download {entry.name}"
                        title="Download"
                        onclick={() => downloadEntries([entry])}
                    >
                        <Download size={14} />
                    </button>
                {:else}
                    <span class="h-action"></span>
                {/if}
            </div>
        {/each}

        {#if path && !sorted.length && !loading && !error}
            <div class="empty">
                <CloudUpload size={24} />
                This folder is empty. Drop files here to upload.
            </div>
        {:else if !path && loading}
            <div class="loading">Loading files…</div>
        {:else if !path && error}
            <div class="loading">
                <button
                    type="button"
                    class="link-btn"
                    onclick={() => load(null)}
                >
                    Retry
                </button>
            </div>
        {/if}
    </div>

    {#if transfers.transfers.length}
        <div class="tray">
            <div class="tray-head">
                <button
                    type="button"
                    class="tray-toggle"
                    aria-expanded={transfersOpen}
                    onclick={() => (transfersOpen = !transfersOpen)}
                >
                    {#if transfersOpen}
                        <ChevronDown size={14} />
                    {:else}
                        <ChevronUp size={14} />
                    {/if}
                    Transfers<span class="summary">{transferSummary}</span>
                </button>
                {#if transfers.hasFinished}
                    <button
                        type="button"
                        class="link-btn"
                        onclick={() => transfers.clearFinished()}
                    >
                        Clear finished
                    </button>
                {/if}
            </div>
            {#if transfersOpen}
                <div class="tray-list">
                    {#each transferRows as x (x.id)}
                        <div class="transfer">
                            <span
                                class="t-icon"
                                class:ok={x.status === 'done'}
                                class:bad={x.status === 'error' ||
                                    x.status === 'conflict' ||
                                    x.status === 'cancelled'}
                            >
                                {#if x.status === 'done'}
                                    <CircleCheck size={15} />
                                {:else if x.status === 'active'}
                                    <ArrowUp size={15} />
                                {:else}
                                    <CircleAlert size={15} />
                                {/if}
                            </span>
                            <div class="t-body">
                                <div class="t-line">
                                    <span class="t-name" title={x.name}
                                        >{x.name}</span
                                    >
                                    <span class="t-meta"
                                        >{transferMeta(x)}</span
                                    >
                                </div>
                                <div class="bar">
                                    <div
                                        class="fill"
                                        class:ok={x.status === 'done'}
                                        class:bad={x.status !== 'done' &&
                                            x.status !== 'active'}
                                        style:width="{transferPct(x)}%"
                                    ></div>
                                </div>
                            </div>
                            {#if x.status === 'conflict'}
                                <button
                                    type="button"
                                    class="link-btn"
                                    onclick={() => transfers.replace(x.id)}
                                >
                                    Replace
                                </button>
                            {/if}
                            <button
                                type="button"
                                class="icon-btn tiny"
                                aria-label={x.status === 'active'
                                    ? `Cancel upload of ${x.name}`
                                    : 'Dismiss'}
                                title={x.status === 'active'
                                    ? 'Cancel'
                                    : 'Dismiss'}
                                onclick={() => transfers.dismiss(x.id)}
                            >
                                <X size={13} />
                            </button>
                        </div>
                    {/each}
                </div>
            {/if}
        </div>
    {/if}

    {#if dragOver}
        <div class="drop">
            <div>
                <Upload size={28} />
                Drop to upload to
                <span class="drop-path">{shortPath(path ?? '', home)}</span>
            </div>
        </div>
    {/if}

    {#if preview}
        {@const pv = preview}
        <FilePreview
            {client}
            entry={pv.entry}
            path={pv.path}
            onClose={() => (preview = null)}
            onDownload={() => {
                client.download(pv.path)
                showToast(`Downloading ${pv.entry.name}`)
            }}
        />
    {/if}
</section>

<style lang="scss">
    .files {
        position: relative;
        display: flex;
        flex-direction: column;
        flex: 1;
        min-height: 0;
        min-width: 320px;
        height: 100%;
        background: var(--wg-surface);
        color: var(--wg-text);
        font-family: var(--wg-sans);
    }

    .grow {
        flex: 1;
    }

    button {
        font-family: var(--wg-sans);
    }

    .head {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 12px 14px 8px;

        .title {
            font: 600 15px var(--wg-sans);
            flex: 1;
        }
    }

    .follow-wrap {
        position: relative;
        display: flex;
        align-items: center;
        gap: 4px;
    }

    .follow {
        display: flex;
        align-items: center;
        gap: 8px;
        background: none;
        border: 0;
        padding: 4px 0;
        cursor: pointer;
        font: 500 12px var(--wg-sans);
        color: var(--wg-muted);

        &.disabled {
            opacity: 0.55;
        }
    }

    .track {
        position: relative;
        flex: none;
        width: 32px;
        height: 18px;
        border-radius: 99px;
        background: var(--wg-line-strong);
        transition: background 0.15s;

        .knob {
            position: absolute;
            top: 2px;
            left: 2px;
            width: 14px;
            height: 14px;
            border-radius: 99px;
            background: #fff;
            box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
            transition: left 0.15s;
        }

        &.on {
            background: var(--wg-accent);

            .knob {
                left: 16px;
            }
        }
    }

    .info-btn {
        display: grid;
        place-items: center;
        width: 24px;
        height: 24px;
        border-radius: 6px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }
    }

    .osc-help {
        position: absolute;
        top: calc(100% + 6px);
        right: 0;
        z-index: 8;
        width: min(330px, calc(100vw - 40px));
        padding: 12px 14px;
        border-radius: 10px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        box-shadow: var(--wg-shadow);
        font-size: 12.5px;
        color: var(--wg-text);

        .osc-title {
            font-weight: 600;
            font-size: 13px;
            margin-bottom: 6px;
        }

        p {
            margin: 0 0 8px;
            color: var(--wg-muted);
        }

        .osc-label {
            font: 500 11px var(--wg-sans);
            text-transform: uppercase;
            letter-spacing: 0.05em;
            color: var(--wg-muted);
            margin: 8px 0 4px;
        }

        code {
            display: block;
            padding: 6px 8px;
            border-radius: 6px;
            background: var(--wg-surface2);
            color: var(--wg-text);
            font: 400 11.5px/1.5 var(--wg-mono);
            word-break: break-all;
            user-select: all;
        }

        .muted {
            margin-top: 8px;
        }
    }

    .crumbs {
        display: flex;
        align-items: center;
        gap: 2px;
        padding: 0 10px 8px;
        overflow-x: auto;
        white-space: nowrap;

        :global(.sep) {
            flex: none;
            color: var(--wg-muted);
            opacity: 0.6;
        }
    }

    .crumb {
        flex: none;
        height: 28px;
        padding: 0 8px;
        border-radius: 6px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        font: 400 12.5px var(--wg-mono);
        cursor: pointer;

        &:hover {
            color: var(--wg-text);
        }

        &.last {
            background: var(--wg-surface2);
            color: var(--wg-text);
            font-weight: 600;
        }
    }

    .toolbar {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px;
        min-height: 52px;
        padding: 8px 12px;
        border-top: 1px solid var(--wg-line);
        border-bottom: 1px solid var(--wg-line);

        .count {
            font-size: 12px;
            color: var(--wg-muted);
        }

        .sel-count {
            font: 600 13px var(--wg-sans);
            margin-right: 4px;
        }
    }

    .accent-btn,
    .outline-btn,
    .danger-btn,
    .solid-danger {
        display: inline-flex;
        flex: none;
        align-items: center;
        justify-content: center;
        gap: 6px;
        height: 34px;
        padding: 0 12px;
        border-radius: 8px;
        white-space: nowrap;
        cursor: pointer;
        font: 500 13px var(--wg-sans);

        &:disabled {
            opacity: 0.55;
            cursor: default;
        }
    }

    .accent-btn.disabled {
        opacity: 0.55;
        cursor: default;
    }

    .outline-btn.square,
    .danger-btn.square {
        width: 34px;
        padding: 0;
    }

    .outline-btn.tiny,
    .accent-btn.tiny,
    .solid-danger.tiny {
        height: 30px;
        padding: 0 10px;
        border-radius: 7px;
        font-size: 12px;
    }

    .accent-btn {
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        font-weight: 600;
        margin: 0;
    }

    .outline-btn {
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        padding: 0 10px;

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
        }
    }

    .danger-btn {
        border: 0;
        background: var(--wg-danger-soft);
        color: var(--wg-danger);
    }

    .solid-danger {
        border: 0;
        background: var(--wg-danger);
        color: #fff;
        font-weight: 600;
    }

    .icon-btn {
        display: grid;
        place-items: center;
        flex: none;
        width: 30px;
        height: 30px;
        border-radius: 7px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }

        &:disabled {
            opacity: 0.5;
            cursor: default;
        }

        &.small {
            width: 26px;
            height: 26px;
        }

        &.tiny {
            width: 26px;
            height: 26px;
            border-radius: 6px;
        }

        :global(.spin) {
            animation: spin 0.9s linear infinite;
        }
    }

    @keyframes spin {
        to {
            transform: rotate(360deg);
        }
    }

    .link-btn {
        background: none;
        border: 0;
        padding: 0;
        cursor: pointer;
        font: 500 12px var(--wg-sans);
        color: var(--wg-accent-strong);
        white-space: nowrap;
    }

    .confirm {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px;
        padding: 10px 12px;
        background: var(--wg-danger-soft);

        span {
            flex: 1 1 160px;
            font: 500 13px var(--wg-sans);
            color: var(--wg-danger);
        }
    }

    .error {
        display: flex;
        align-items: flex-start;
        gap: 8px;
        padding: 8px 8px 8px 12px;
        background: var(--wg-danger-soft);
        color: var(--wg-danger);
        font-size: 12.5px;

        :global(svg) {
            flex: none;
            margin-top: 2px;
        }

        span {
            flex: 1;
            min-width: 0;
            word-break: break-word;
        }

        .icon-btn {
            color: var(--wg-danger);
        }
    }

    .list {
        flex: 1;
        min-height: 0;
        overflow: auto;
        transition: opacity 0.15s;

        &.stale {
            opacity: 0.6;
        }
    }

    input[type="checkbox"] {
        flex: none;
        width: 15px;
        height: 15px;
        margin: 0;
        accent-color: var(--wg-accent);
        cursor: pointer;
    }

    .new-folder {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 8px 12px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);

        input {
            flex: 1;
            min-width: 0;
            height: 32px;
            padding: 0 10px;
            border-radius: 7px;
            border: 1px solid var(--wg-accent);
            background: var(--wg-surface);
            color: var(--wg-text);
            font: 400 13px var(--wg-mono);
            outline: none;
        }
    }

    .list-head {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 6px 12px;
        border-bottom: 1px solid var(--wg-line);
        font: 500 11px var(--wg-sans);
        text-transform: uppercase;
        letter-spacing: 0.05em;
        color: var(--wg-muted);

        .h-name {
            flex: 1;
            padding-left: 28px;
        }
    }

    .h-size,
    .size {
        width: 70px;
        flex: none;
        text-align: right;
    }

    .h-action {
        width: 28px;
        flex: none;
    }

    .up-row {
        display: flex;
        align-items: center;
        gap: 10px;
        width: 100%;
        padding: 9px 12px;
        border: 0;
        border-bottom: 1px solid var(--wg-line);
        background: transparent;
        color: var(--wg-muted);
        font: 400 13px var(--wg-mono);
        text-align: left;
        cursor: pointer;

        .spacer {
            width: 15px;
        }

        &:hover {
            background: var(--wg-surface2);
        }
    }

    .entry {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 7px 12px;
        border-bottom: 1px solid var(--wg-line);

        &:hover {
            background: var(--wg-surface2);
        }

        &.checked {
            background: var(--wg-accent-soft);
        }

        .icon {
            display: grid;
            flex: none;
            width: 18px;
            color: var(--wg-muted);

            &.dir {
                color: var(--wg-accent-strong);
            }
        }

        .size {
            font: 400 12px var(--wg-mono);
            color: var(--wg-muted);
        }
    }

    .name-btn {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        padding: 0;
        border: 0;
        background: none;
        color: inherit;
        text-align: left;
        cursor: pointer;

        .name {
            max-width: 100%;
            font: 400 13px var(--wg-mono);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .mod {
            font-size: 11px;
            color: var(--wg-muted);
            min-height: 1em;
        }
    }

    .rename {
        flex: 1;
        min-width: 0;
        height: 28px;
        padding: 0 8px;
        border-radius: 6px;
        border: 1px solid var(--wg-accent);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 400 13px var(--wg-mono);
        outline: none;
    }

    .row-dl {
        display: grid;
        place-items: center;
        flex: none;
        width: 28px;
        height: 28px;
        border-radius: 7px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface);
            color: var(--wg-accent-strong);
        }
    }

    .empty {
        margin: 16px;
        padding: 28px 16px;
        border: 1.5px dashed var(--wg-line-strong);
        border-radius: 12px;
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 8px;
        text-align: center;
        color: var(--wg-muted);
        font-size: 13px;
    }

    .loading {
        padding: 24px 16px;
        text-align: center;
        color: var(--wg-muted);
        font-size: 13px;
    }

    .tray {
        flex: none;
        border-top: 1px solid var(--wg-line);
        background: var(--wg-surface);
    }

    .tray-head {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 8px 12px;
    }

    .tray-toggle {
        display: flex;
        align-items: center;
        gap: 8px;
        flex: 1;
        padding: 0;
        border: 0;
        background: none;
        color: var(--wg-text);
        font: 600 13px var(--wg-sans);
        text-align: left;
        cursor: pointer;

        :global(svg) {
            color: var(--wg-muted);
        }

        .summary {
            font: 400 12px var(--wg-sans);
            color: var(--wg-muted);
        }
    }

    .tray-list {
        max-height: 180px;
        overflow: auto;
        padding: 0 12px 10px;
        display: flex;
        flex-direction: column;
        gap: 8px;
    }

    .transfer {
        display: flex;
        align-items: center;
        gap: 10px;

        .t-icon {
            display: grid;
            flex: none;
            width: 16px;
            color: var(--wg-accent-strong);

            &.ok {
                color: var(--wg-ok);
            }

            &.bad {
                color: var(--wg-danger);
            }
        }

        .t-body {
            flex: 1;
            min-width: 0;
            display: flex;
            flex-direction: column;
            gap: 4px;
        }

        .t-line {
            display: flex;
            align-items: baseline;
            gap: 8px;
        }

        .t-name {
            flex: 1;
            min-width: 0;
            font: 400 12.5px var(--wg-mono);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .t-meta {
            font: 400 11px var(--wg-mono);
            color: var(--wg-muted);
            white-space: nowrap;
            max-width: 55%;
            overflow: hidden;
            text-overflow: ellipsis;
        }
    }

    .bar {
        height: 4px;
        border-radius: 99px;
        background: var(--wg-surface2);
        overflow: hidden;

        .fill {
            height: 100%;
            border-radius: 99px;
            background: var(--wg-accent);
            transition: width 0.2s linear;

            &.ok {
                background: var(--wg-ok);
            }

            &.bad {
                background: var(--wg-danger);
            }
        }
    }

    .drop {
        position: absolute;
        inset: 8px;
        z-index: 4;
        display: grid;
        place-items: center;
        border: 2px dashed var(--wg-accent);
        border-radius: 12px;
        background: color-mix(in oklch, var(--wg-surface) 88%, transparent);
        pointer-events: none;

        > div {
            display: flex;
            flex-direction: column;
            align-items: center;
            gap: 10px;
            padding: 20px;
            text-align: center;
            font: 500 15px var(--wg-sans);

            :global(svg) {
                color: var(--wg-accent-strong);
            }
        }

        .drop-path {
            font: 500 13px var(--wg-mono);
            color: var(--wg-muted);
        }
    }
</style>
