<script lang="ts">
    import {
        ArrowLeft,
        Check,
        FolderOpen,
        Keyboard,
        Minus,
        Plus,
        Power,
        Settings,
        Share2,
        Sparkles,
        Terminal,
        Upload,
        Users,
        X,
    } from '@lucide/svelte'
    import {
        Button,
        Dropdown,
        DropdownItem,
        DropdownMenu,
        DropdownToggle,
        Modal,
        ModalBody,
        ModalFooter,
    } from '@sveltestrap/sveltestrap'
    import ConnectionInstructions from 'common/ConnectionInstructions.svelte'
    import { stringifyError } from 'common/errors'
    import { handleReauthError } from 'common/reauth'
    import ThemeToggle from 'common/shell/ThemeToggle.svelte'
    import Toaster from 'common/ui/Toaster.svelte'
    import { showToast } from 'common/ui/toast'
    import { type AiAvailability, getAiModels } from 'gateway/lib/ai'
    import { joinPath, SftpClient } from 'gateway/lib/sftp'
    import { reloadServerInfo, serverInfo } from 'gateway/lib/store'
    import { onDestroy, onMount, tick } from 'svelte'
    import { SvelteMap } from 'svelte/reactivity'
    import { push } from 'svelte-spa-router'
    import {
        api,
        ResponseError,
        type WebClientSessionInfo,
        type WorkspaceSessionInfo,
    } from './lib/api'
    import {
        ReconnectingWebSocket,
        type SessionLiveness,
        SocketState,
    } from './lib/ReconnectingWebSocket.svelte'
    import { closeReasonText, type SessionPhase } from './lib/webClientSession'
    import SessionSettings from './SessionSettings.svelte'
    import SshTerminalTab, { THEME } from './WebSshTab.svelte'
    import AiPanel from './web-ssh/ai/AiPanel.svelte'
    import FilesPanel from './web-ssh/FilesPanel.svelte'
    import { formatDuration, shortPath } from './web-ssh/format'
    import { TransferManager } from './web-ssh/transfers.svelte'
    import VirtualKeyboard from './web-ssh/VirtualKeyboard.svelte'

    // Match both routes (start & viewer), or a workspace session
    interface Props {
        params: { sessionId?: string; targetId?: string }
        /** The saved session shown here: its shells run in tmux when possible */
        workspace?: WorkspaceSessionInfo
    }
    let { params, workspace }: Props = $props()

    interface TmuxShell {
        name: string
        attached: boolean
        created: number
        title: string
    }

    interface TmuxStatus {
        available: boolean
        version: string | null
        installable: boolean
        sessions: TmuxShell[]
        error: string | null
        installed: boolean
    }

    type ClientMessage =
        | {
              type: 'open_channel'
              cols?: number
              rows?: number
              /** `new`, or a shell of the workspace session */
              tmux?: string
          }
        | { type: 'probe_tmux' }
        | { type: 'install_tmux' }
        | { type: 'input'; channel_id: string; data: string }
        | { type: 'resize'; channel_id: string; cols: number; rows: number }
        | { type: 'close_channel'; channel_id: string }
        | { type: 'accept_host_key' }
        | { type: 'reject_host_key' }

    type ServerMessage =
        | ({ type: 'state' } & SessionPhase)
        | { type: 'output'; channel_id: string; data: string }
        | { type: 'channel_opened'; channel_id: string; tmux_session?: string }
        | { type: 'access'; view_only: boolean }
        | { type: 'shells_changed' }
        | ({ type: 'tmux_status' } & TmuxStatus)
        | { type: 'channel_closed'; channel_id: string }
        | { type: 'eof'; channel_id: string }
        | { type: 'exit_status'; channel_id: string; code: number }
        | { type: 'error'; message: string }
        | {
              type: 'host_key_unknown'
              host: string
              port: number
              key_type: string
              key_base64: string
          }

    interface ChannelState {
        id: string
        label: string
        terminalTitle: string | undefined
        /** Working directory reported by the shell via OSC 7 */
        cwd: string | null
        closed: boolean
        /** The tmux session the shell runs in */
        tmux: string | null
    }

    let channels = new SvelteMap<string, ChannelState>()
    let channelOrder: string[] = $state([])
    let activeChannelId: string | null = $state(null)
    let phase = $state<SessionPhase | null>(null)
    let notice: string | null = $state(null)
    let sessionNotFound = $state(false)
    let opening = $state(false)
    let pendingHostKey: Extract<
        ServerMessage,
        { type: 'host_key_unknown' }
    > | null = $state(null)
    const tabs: Record<string, SshTerminalTab> = {}

    // svelte-ignore state_referenced_locally
    let sessionId = $state(params.sessionId)

    let sessionInfo = $state<WebClientSessionInfo | null>(null)

    // --- Workspace session ---------------------------------------------------
    // svelte-ignore state_referenced_locally
    let wsInfo = $state<WorkspaceSessionInfo | null>(workspace ?? null)
    // svelte-ignore state_referenced_locally
    let viewOnly = $state(workspace ? !workspace.canControl : false)
    let settingsOpen = $state(false)
    /** The session dialog was opened by the End button */
    let endRequested = $state(false)
    let tmuxStatus = $state<TmuxStatus | null>(null)
    let firstProbe = true
    let installPrompt = $state(false)
    let installing = $state(false)
    const tmuxAvailable = $derived(!!tmuxStatus?.available)

    const DECLINED_KEY = 'warpgateWebSshTmuxDeclined'
    function installDeclined(targetId: string): boolean {
        try {
            const list = JSON.parse(localStorage.getItem(DECLINED_KEY) ?? '[]')
            return Array.isArray(list) && list.includes(targetId)
        } catch {
            return false
        }
    }
    function declineInstall(targetId: string) {
        try {
            const list = JSON.parse(localStorage.getItem(DECLINED_KEY) ?? '[]')
            const next = Array.isArray(list) ? list : []
            next.push(targetId)
            localStorage.setItem(DECLINED_KEY, JSON.stringify(next.slice(-200)))
        } catch {
            // private mode
        }
    }

    /** Find the workspace's shells (opened by others too) and show them */
    function probeShells() {
        send({ type: 'probe_tmux' })
    }

    function openShell(tmux?: string) {
        const size = activeChannelId ? tabs[activeChannelId]?.getSize() : null
        send({
            type: 'open_channel',
            cols: size?.cols ?? 80,
            rows: size?.rows ?? 24,
            tmux,
        })
    }

    function onTmuxStatus(st: TmuxStatus) {
        tmuxStatus = st
        const first = firstProbe
        firstProbe = false
        if (st.installed) {
            installing = false
            installPrompt = false
            if (st.error) {
                notice = `Couldn't install tmux: ${st.error}`
            } else if (st.available) {
                showToast(`Installed ${st.version ?? 'tmux'}`)
            }
        }
        if (st.available) {
            const open = new Set(
                [...channels.values()].map(c => c.tmux).filter(Boolean),
            )
            for (const shell of st.sessions) {
                if (!open.has(shell.name)) {
                    openShell(shell.name)
                }
            }
            if (!st.sessions.length && !channelOrder.length && !viewOnly) {
                openShell('new')
            }
            return
        }
        if (viewOnly) {
            if (!channelOrder.length) {
                notice = 'No shells are running in this session.'
            }
            return
        }
        if ((first || st.installed) && !channelOrder.length) {
            const targetId = wsInfo?.targetId
            if (
                st.installable &&
                !st.installed &&
                wsInfo?.persistent &&
                targetId &&
                !installDeclined(targetId)
            ) {
                installPrompt = true
                return
            }
            openShell()
            if (wsInfo?.persistent) {
                notice = st.error
                    ? `Background shells aren't available (${st.error}). Shells end if Warpgate restarts.`
                    : 'This host has no tmux, so shells end if Warpgate restarts (they survive closing the page).'
            }
        }
    }

    function installTmux() {
        installing = true
        send({ type: 'install_tmux' })
    }

    function skipInstall() {
        installPrompt = false
        if (wsInfo) {
            declineInstall(wsInfo.targetId)
        }
        openShell()
    }

    /** The session (or this user's access to it) is gone: show the target list */
    function onWorkspaceEnded() {
        settingsOpen = false
        transfers?.cancelAll()
        ws?.close()
        showToast('Session ended')
        push('/')
    }

    // --- Pasting images ------------------------------------------------------
    const PASTE_DIR = '.cache/warpgate-paste'

    function quotePath(path: string): string {
        return /^[A-Za-z0-9_./+@:-]+$/.test(path)
            ? path
            : `'${path.replace(/'/g, "'\\''")}'`
    }

    async function pasteImage(channelId: string, image: File) {
        if (!sftp || sftpUnavailable) {
            showToast(
                "Can't paste images: file transfer (SFTP) isn't available on this host",
            )
            return
        }
        const ext = (image.type.split('/')[1] ?? 'png').replace(
            /[^a-z0-9]/gi,
            '',
        )
        const stamp = new Date()
            .toISOString()
            .replace(/[-:]/g, '')
            .replace('T', '-')
            .slice(0, 15)
        const rand = Math.random().toString(16).slice(2, 6)
        showToast('Uploading image…')
        try {
            const home = filesHome ?? (await sftp.list('')).path
            const dir = joinPath(home, PASTE_DIR)
            if (!(await sftp.stat(dir).catch(() => null))) {
                let parent = home
                for (const part of PASTE_DIR.split('/')) {
                    parent = joinPath(parent, part)
                    await sftp.mkdir(parent).catch(() => {
                        // already there
                    })
                }
            }
            const path = joinPath(dir, `paste-${stamp}-${rand}.${ext || 'png'}`)
            await sftp.upload(path, image).done
            tabs[channelId]?.paste(quotePath(path))
            tabs[channelId]?.focus()
        } catch (e) {
            showToast(
                `Couldn't upload the image: ${e instanceof Error ? e.message : e}`,
            )
        }
    }

    const FONT_SIZE_MIN = 8
    const FONT_SIZE_MAX = 32
    const FONT_SIZE_STEP = 1
    let fontSize = $state(
        parseInt(localStorage.warpgateWebSSHFontSize ?? '14', 10),
    )

    $effect(() => {
        localStorage.warpgateWebSSHFontSize = String(fontSize)
    })

    function zoomIn() {
        fontSize = Math.min(FONT_SIZE_MAX, fontSize + FONT_SIZE_STEP)
    }
    function zoomOut() {
        fontSize = Math.max(FONT_SIZE_MIN, fontSize - FONT_SIZE_STEP)
    }

    // On-screen keyboard: replaces the phone's keyboard with one that has
    // Ctrl/Alt/Esc/Tab/arrows and supports key combinations
    let virtualKeyboard = $state(
        localStorage.warpgateWebSSHVirtualKeyboard === '1',
    )
    let keyboardVisible = $state(true)

    $effect(() => {
        localStorage.warpgateWebSSHVirtualKeyboard = virtualKeyboard ? '1' : '0'
    })

    function toggleVirtualKeyboard() {
        virtualKeyboard = !virtualKeyboard
        keyboardVisible = true
        menuOpen = false
        if (activeChannelId) {
            tabs[activeChannelId]?.focus()
        }
    }

    let menuOpen = $state(false)
    let showInstructions = $state(false)

    let ws = $state<ReconnectingWebSocket | undefined>()
    const connected = $derived(
        phase?.phase === 'connected' && ws?.state === SocketState.Connected,
    )
    const closed = $derived(phase?.phase === 'closed' || sessionNotFound)

    // --- Session timer ---------------------------------------------------
    let connectedAt: number | null = $state(null)
    let now = $state(Date.now())
    const clock = setInterval(() => {
        if (!closed) {
            now = Date.now()
        }
    }, 1000)
    const sessionTime = $derived(
        connectedAt ? formatDuration((now - connectedAt) / 1000) : '00:00:00',
    )

    const statusText = $derived.by(() => {
        if (opening) {
            return 'Starting session…'
        }
        if (sessionNotFound) {
            return everConnected ? 'Session ended' : 'Session not found'
        }
        if (phase?.phase === 'closed') {
            return 'Session closed'
        }
        if (ws?.superseded) {
            return 'Open in another window'
        }
        if (ws?.state === SocketState.Disconnected) {
            return 'Disconnected'
        }
        if (phase?.phase === 'awaiting_approval') {
            return 'Waiting for approval…'
        }
        if (everConnected && ws?.state !== SocketState.Connected) {
            return 'Reconnecting…'
        }
        return 'Connecting…'
    })

    const banner = $derived.by(() => {
        if (sessionNotFound) {
            return everConnected
                ? 'This session ended while you were away (it closes after a period with no browser attached). Start a new one to continue.'
                : 'Session not found. It may have expired or been closed.'
        }
        if (ws?.superseded) {
            return 'This session is now open in another tab or device.'
        }
        if (everConnected && ws && ws.attempt >= 2) {
            return 'Connection lost. Trying to reconnect…'
        }
        if (phase?.phase === 'closed') {
            return closeReasonText(phase)
        }
        if (phase?.phase === 'awaiting_approval') {
            return 'Waiting for an administrator to approve this session…'
        }
        return notice
    })

    // --- Files panel -----------------------------------------------------
    let viewportWidth = $state(window.innerWidth)
    const layout = $derived<'split' | 'drawer' | 'tab'>(
        viewportWidth <= 860
            ? 'tab'
            : viewportWidth < 1100
              ? 'drawer'
              : 'split',
    )
    // The side pane shows either the files panel or the AI assistant
    let sideView = $state<'files' | 'ai' | null>(
        window.innerWidth >= 1100 ? 'files' : null,
    )
    let mobileTab = $state<'terminal' | 'files' | 'ai'>('terminal')
    let everConnected = $state(false)
    let sftpUnavailable: string | null = $state(null)
    let sftpNoticeDismissed = $state(false)
    let sftpProbed = $state(false)
    let filesPath: string | null = $state(null)
    let filesHome: string | null = $state(null)
    let termDrag = $state(false)

    const sftp = $derived(sessionId ? new SftpClient(sessionId) : null)
    let transfers: TransferManager | null = null
    const getTransfers = (client: SftpClient) => {
        if (!transfers) {
            transfers = new TransferManager(client)
        }
        return transfers
    }

    const terminalCwd = $derived(
        activeChannelId ? (channels.get(activeChannelId)?.cwd ?? null) : null,
    )
    const filesMounted = $derived(
        !!sftp && everConnected && !sftpUnavailable && !closed,
    )
    const filesAvailable = $derived(filesMounted && connected && sftpProbed)
    const filesVisible = $derived(
        filesAvailable &&
            (layout === 'tab' ? mobileTab === 'files' : sideView === 'files'),
    )
    const dropDir = $derived(terminalCwd ?? filesPath)
    const activeTransfers = $derived(
        filesMounted && sftp ? getTransfers(sftp).activeCount : 0,
    )

    $effect(() => {
        if (!filesAvailable && mobileTab === 'files') {
            mobileTab = 'terminal'
        }
    })

    function toggleFiles() {
        sideView = sideView === 'files' ? null : 'files'
    }

    // --- AI assistant ----------------------------------------------------
    let aiInfo = $state<AiAvailability | null>(null)
    const aiMounted = $derived(
        !!aiInfo?.enabled &&
            !!aiInfo.models.length &&
            !!sessionId &&
            everConnected &&
            !closed,
    )
    const aiVisible = $derived(
        aiMounted &&
            (layout === 'tab' ? mobileTab === 'ai' : sideView === 'ai'),
    )

    $effect(() => {
        if (!aiMounted && mobileTab === 'ai') {
            mobileTab = 'terminal'
        }
    })

    function toggleAi() {
        sideView = sideView === 'ai' ? null : 'ai'
    }

    async function loadAi() {
        try {
            aiInfo = await getAiModels()
        } catch {
            // AI not configured or not supported by this server
            aiInfo = null
        }
    }

    /** The active shell tab, for the AI assistant to run commands in */
    function terminalOf(id: string) {
        const ch = channels.get(id)
        const tab = tabs[id]
        if (!ch || ch.closed || !tab) {
            return null
        }
        return { access: tab.terminalAccess(), cwd: ch.cwd }
    }

    function hasFiles(e: DragEvent): boolean {
        return !!e.dataTransfer?.types.includes('Files')
    }

    function onTermDragOver(e: DragEvent) {
        if (!filesAvailable || !dropDir || !hasFiles(e)) {
            return
        }
        e.preventDefault()
        if (e.dataTransfer) {
            e.dataTransfer.dropEffect = 'copy'
        }
        termDrag = true
    }

    function onTermDragLeave(e: DragEvent) {
        const el = e.currentTarget as HTMLElement
        if (el.contains(e.relatedTarget as Node | null)) {
            return
        }
        termDrag = false
    }

    function onTermDrop(e: DragEvent) {
        if (!hasFiles(e)) {
            return
        }
        e.preventDefault()
        termDrag = false
        const files = Array.from(e.dataTransfer?.files ?? [])
        if (!files.length || !sftp || !dropDir) {
            return
        }
        getTransfers(sftp).upload(files, dropDir)
        showToast(
            `Uploading ${files.length} file${files.length > 1 ? 's' : ''} to ${shortPath(dropDir, filesHome)}`,
        )
    }

    // --- Stream ----------------------------------------------------------
    function startStream() {
        if (!sessionId) {
            return
        }
        ws = new ReconnectingWebSocket({
            url: `wss://${location.host}/@warpgate/api/web-ssh/sessions/${sessionId}/stream`,
            onOpen: resyncSizes,
            onMessage: data =>
                onMessage(JSON.parse(data as string) as ServerMessage),
            checkSession,
        })
        ws.connect()
    }

    /** Asked by the socket after a failed reconnect: is there still a session? */
    async function checkSession(): Promise<SessionLiveness> {
        if (!sessionId) {
            return 'gone'
        }
        try {
            await api.getWebSshSession({ sessionId })
            return 'alive'
        } catch (e) {
            if (await handleReauthError(e)) {
                return 'auth'
            }
            if (e instanceof ResponseError && e.response.status === 404) {
                if (wsInfo && (await workspaceStillOpen())) {
                    // Warpgate restarted or the connection to the target ended:
                    // start a new connection to the saved session
                    reconnectWorkspace()
                    return 'alive'
                }
                sessionNotFound = true
                return 'gone'
            }
            // Offline or a server hiccup: keep trying
            return 'alive'
        }
    }

    async function workspaceStillOpen(): Promise<boolean> {
        if (!wsInfo) {
            return false
        }
        try {
            wsInfo = await api.getWorkspaceSession({ id: wsInfo.id })
            return true
        } catch {
            return false
        }
    }

    let reconnecting = false
    function reconnectWorkspace() {
        if (reconnecting) {
            return
        }
        reconnecting = true
        // the page state belongs to the old connection; tmux replays the shells
        location.reload()
    }

    /** The screen may have rotated or resized while the socket was down */
    function resyncSizes() {
        for (const id of channelOrder) {
            const size = tabs[id]?.getSize()
            if (size && !channels.get(id)?.closed) {
                send({ type: 'resize', channel_id: id, ...size })
            }
        }
    }

    /** Remembers which target a session was opened for, to offer starting a new one */
    const TARGET_KEY = (id: string) => `warpgateWebSshTarget:${id}`

    async function startNewSession() {
        let targetId =
            (sessionId && sessionStorage.getItem(TARGET_KEY(sessionId))) || null
        if (!targetId && sessionInfo) {
            const name = sessionInfo.targetName
            const targets = await api.getTargets({}).catch(() => [])
            targetId = targets.find(t => t.name === name)?.id ?? null
        }
        if (!targetId) {
            goToTargets()
            return
        }
        location.hash = `#/web-ssh/start/${targetId}`
        location.reload()
    }

    function send(msg: ClientMessage) {
        ws?.send(JSON.stringify(msg))
    }

    function bytesToBase64(bytes: Uint8Array): string {
        let binary = ''
        const chunkSize = 0x8000
        for (let i = 0; i < bytes.length; i += chunkSize) {
            const chunk = bytes.subarray(i, i + chunkSize)
            binary += String.fromCharCode(...chunk)
        }
        return btoa(binary)
    }

    function requestNewChannel() {
        openShell(wsInfo && tmuxAvailable ? 'new' : undefined)
    }

    function onMessage(msg: ServerMessage) {
        if (!ws) {
            return
        }
        switch (msg.type) {
            case 'state': {
                // the server replays the phase on every attach, so act on transitions only
                const wasConnected = phase?.phase === 'connected'
                phase = msg
                if (msg.phase === 'connected') {
                    everConnected = true
                    connectedAt ??= Date.now()
                }
                if (msg.phase === 'connected' && !wasConnected) {
                    if (wsInfo) {
                        // shells of the workspace session, possibly opened elsewhere
                        probeShells()
                    } else if (channelOrder.length === 0) {
                        requestNewChannel()
                    }
                }
                if (msg.phase === 'closed') {
                    ws.close()
                }
                break
            }
            case 'channel_opened':
                openChannel(msg.channel_id, msg.tmux_session ?? null)
                break
            case 'access':
                viewOnly = msg.view_only
                break
            case 'shells_changed':
                probeShells()
                break
            case 'tmux_status': {
                const { type: _, ...status } = msg
                onTmuxStatus(status)
                break
            }
            case 'output':
                tabs[msg.channel_id]?.write(
                    Uint8Array.from(atob(msg.data), c => c.charCodeAt(0)),
                )
                break
            case 'channel_closed':
            case 'eof': {
                const ch = channels.get(msg.channel_id)
                if (ch) {
                    ch.closed = true
                }
                break
            }
            case 'exit_status': {
                const ch = channels.get(msg.channel_id)
                if (ch) {
                    tabs[msg.channel_id]?.write(
                        Uint8Array.from(
                            `\r\n[Process exited with code ${msg.code}]\r\n`,
                            c => c.charCodeAt(0),
                        ),
                    )
                }
                break
            }
            case 'error':
                notice = msg.message
                break
            case 'host_key_unknown':
                pendingHostKey = msg
                break
        }
    }

    function openChannel(id: string, tmux: string | null = null) {
        // Replayed on every reattach; a page that already has the tab keeps it
        if (channels.has(id)) {
            return
        }
        if (notice === 'No shells are running in this session.') {
            notice = null
        }
        channels.set(id, {
            id,
            label: `Shell ${channelOrder.length + 1}`,
            terminalTitle: undefined,
            cwd: null,
            closed: false,
            tmux,
        })
        channelOrder = [...channelOrder, id]
        activeChannelId = id
    }

    function updateChannel(id: string, patch: Partial<ChannelState>) {
        const ch = channels.get(id)
        if (ch) {
            channels.set(id, { ...ch, ...patch })
        }
    }

    async function switchToChannel(id: string) {
        activeChannelId = id
        // wait until visible
        await tick()
        requestAnimationFrame(() => {
            tabs[id]?.fit()
        })
    }

    function closeTab(id: string) {
        send({ type: 'close_channel', channel_id: id })
        channels.delete(id)
        channelOrder = channelOrder.filter(x => x !== id)
        if (activeChannelId === id) {
            activeChannelId = channelOrder[channelOrder.length - 1] ?? null
        }
    }

    function observeResize(node: HTMLElement) {
        const resizeObserver = new ResizeObserver(() => {
            // A hidden terminal would be resized down to a single row
            if (!node.clientWidth || !node.clientHeight) {
                return
            }
            if (activeChannelId) {
                tabs[activeChannelId]?.fit()
            }
        })
        resizeObserver.observe(node)
        return {
            destroy() {
                resizeObserver.disconnect()
            },
        }
    }

    function goToTargets() {
        push('/')
    }

    async function disconnect() {
        if (wsInfo?.isOwner) {
            // ending the session is a decision: ask in the session dialog
            settingsOpen = true
            endRequested = true
            return
        }
        transfers?.cancelAll()
        ws?.close()
        if (sessionId) {
            await api.deleteWebSshSession({ sessionId })
        }
        window.close()
        // window.close() only works for windows opened by a script
        setTimeout(() => {
            if (!window.closed) {
                showToast(
                    sessionInfo
                        ? `Disconnected from ${sessionInfo.targetName}`
                        : 'Disconnected',
                )
                push('/')
            }
        }, 150)
    }

    async function startSession(targetId: string): Promise<void> {
        if (wsInfo) {
            // reattaches to this user's live session for it, if there is one
            const { sessionId: id } = await api.createWebSshSession({
                createWebSshSessionBody: {
                    targetId: wsInfo.targetId,
                    workspaceSessionId: wsInfo.id,
                },
            })
            sessionId = id
            return
        }
        const { sessionId: id } = await api.createWebSshSession({
            createWebSshSessionBody: { targetId },
        })
        sessionId = id
        sessionStorage.setItem(TARGET_KEY(id), targetId)
        history.replaceState(history.state, '', `#/web-ssh/${id}`)
    }

    onMount(async () => {
        reloadServerInfo()

        try {
            if (!sessionId && (params.targetId || wsInfo)) {
                opening = true
                try {
                    await startSession(
                        params.targetId ?? wsInfo?.targetId ?? '',
                    )
                } finally {
                    opening = false
                }
            }
            if (!sessionId) {
                sessionNotFound = true
                return
            }
            sessionInfo = await api.getWebSshSession({ sessionId })
            loadAi()
        } catch (e) {
            if (await handleReauthError(e)) {
                return
            }
            notice = await stringifyError(e)
            if (e instanceof ResponseError && e.response.status === 404) {
                sessionNotFound = true
            }
            return
        }
        startStream()
    })

    const originalTitle = document.title
    const windowTitle = $derived.by(() => {
        const activeTerminalTitle = activeChannelId
            ? channels.get(activeChannelId)?.terminalTitle
            : undefined
        const baseTitle = activeTerminalTitle ?? originalTitle
        const targetName = sessionInfo?.targetName
        return targetName ? `${targetName} - ${baseTitle}` : baseTitle
    })
    $effect(() => {
        document.title = windowTitle
    })

    onDestroy(() => {
        clearInterval(clock)
        transfers?.cancelAll()
        ws?.close()
        document.title = originalTitle
    })
</script>

<svelte:window bind:innerWidth={viewportWidth} />

<div class="wsh">
    <header class="bar">
        <button
            type="button"
            class="bar-icon ghost"
            aria-label="Back to targets"
            title="Back to targets"
            onclick={goToTargets}
        >
            <ArrowLeft size={18} />
        </button>
        <div class="target">
            <div class="target-name">
                {sessionInfo?.targetName ??
                    wsInfo?.targetName ??
                    (opening ? 'Starting…' : 'SSH')}
                {#if wsInfo}
                    <button
                        type="button"
                        class="session-name"
                        title="Session settings"
                        onclick={() => {
                            endRequested = false
                            settingsOpen = true
                        }}
                    >
                        {wsInfo.name}
                        {#if wsInfo.shared}
                            <Users size={12} />
                        {/if}
                    </button>
                    {#if !wsInfo.isOwner}
                        <span class="shared-by"
                            >{wsInfo.ownerUsername}
                            · {viewOnly ? 'view only' : 'shared'}</span
                        >
                    {/if}
                {/if}
            </div>
            {#if connected}
                <div
                    class="rec"
                    title="Session time. The session is recorded when recording is enabled on this Warpgate instance."
                >
                    <span class="dot"></span>REC {sessionTime}
                </div>
            {:else}
                <div class="status" class:warn={closed}>{statusText}</div>
            {/if}
        </div>

        {#if wsInfo?.isOwner && layout !== 'tab'}
            <button
                type="button"
                class="bar-btn"
                class:active={wsInfo.shared}
                title={wsInfo.shared
                    ? 'Shared with everyone who can access this target'
                    : 'Share this session'}
                onclick={() => {
                    endRequested = false
                    settingsOpen = true
                }}
            >
                <Share2 size={15} />{wsInfo.shared ? 'Shared' : 'Share'}
            </button>
        {/if}

        {#if filesAvailable && layout !== 'tab'}
            <button
                type="button"
                class="bar-btn"
                class:active={sideView === 'files'}
                aria-pressed={sideView === 'files'}
                onclick={toggleFiles}
            >
                <FolderOpen size={15} />Files
            </button>
        {/if}

        {#if aiMounted && layout !== 'tab'}
            <button
                type="button"
                class="bar-btn"
                class:active={sideView === 'ai'}
                aria-pressed={sideView === 'ai'}
                title="AI assistant"
                onclick={toggleAi}
            >
                <Sparkles size={15} />AI
            </button>
        {/if}

        {#if virtualKeyboard && !closed}
            <button
                type="button"
                class="bar-btn square"
                class:active={keyboardVisible}
                aria-pressed={keyboardVisible}
                aria-label={keyboardVisible ? 'Hide keyboard' : 'Show keyboard'}
                title={keyboardVisible ? 'Hide keyboard' : 'Show keyboard'}
                onclick={() => (keyboardVisible = !keyboardVisible)}
            >
                <Keyboard size={16} />
            </button>
        {/if}

        <Dropdown bind:isOpen={menuOpen}>
            <DropdownToggle
                class="wsh-bar-icon"
                color="link"
                caret={false}
                aria-label="Terminal settings"
            >
                <Settings size={16} />
            </DropdownToggle>
            <DropdownMenu end>
                <div
                    class="dropdown-item disabled font-size-row d-flex align-items-center gap-2"
                >
                    <button
                        type="button"
                        class="btn btn-sm btn-secondary"
                        disabled={fontSize <= FONT_SIZE_MIN}
                        onclick={() => {
                            zoomOut()
                            menuOpen = true
                        }}
                        aria-label="Zoom out"
                    >
                        <Minus size={14} />
                    </button>
                    <span class="text-nowrap ms-auto me-auto">
                        {fontSize}px
                    </span>
                    <button
                        type="button"
                        class="btn btn-sm btn-secondary"
                        disabled={fontSize >= FONT_SIZE_MAX}
                        onclick={() => {
                            zoomIn()
                            menuOpen = true
                        }}
                        aria-label="Zoom in"
                    >
                        <Plus size={14} />
                    </button>
                </div>
                <DropdownItem divider />
                <DropdownItem onclick={toggleVirtualKeyboard}>
                    <span class="menu-check">
                        {#if virtualKeyboard}
                            <Check size={14} />
                        {/if}
                    </span>
                    On-screen keyboard
                </DropdownItem>
                {#if sessionInfo}
                    <DropdownItem divider />
                    <DropdownItem
                        onclick={() => {
                            showInstructions = true
                            menuOpen = false
                        }}
                    >
                        Connect from your machine
                    </DropdownItem>
                {/if}
            </DropdownMenu>
        </Dropdown>

        <ThemeToggle dark />

        {#if !closed}
            <button
                type="button"
                class="disconnect"
                onclick={disconnect}
                title={wsInfo?.isOwner
                    ? 'End this session (its shells exit)'
                    : wsInfo
                      ? 'Leave this session (it keeps running)'
                      : 'Disconnect'}
            >
                <Power size={14} />
                <span class="label"
                    >{wsInfo?.isOwner
                        ? 'End'
                        : wsInfo
                          ? 'Leave'
                          : 'Disconnect'}</span
                >
            </button>
        {/if}
    </header>

    {#if layout === 'tab' && (filesAvailable || aiMounted)}
        <div class="mode-tabs" role="tablist">
            <button
                type="button"
                role="tab"
                aria-selected={mobileTab === 'terminal'}
                class:active={mobileTab === 'terminal'}
                onclick={() => (mobileTab = 'terminal')}
            >
                <Terminal size={15} />Terminal
            </button>
            {#if filesAvailable}
                <button
                    type="button"
                    role="tab"
                    aria-selected={mobileTab === 'files'}
                    class:active={mobileTab === 'files'}
                    onclick={() => (mobileTab = 'files')}
                >
                    <FolderOpen size={15} />Files
                    {#if activeTransfers}
                        <span class="badge-count">{activeTransfers}</span>
                    {/if}
                </button>
            {/if}
            {#if aiMounted}
                <button
                    type="button"
                    role="tab"
                    aria-selected={mobileTab === 'ai'}
                    class:active={mobileTab === 'ai'}
                    onclick={() => (mobileTab = 'ai')}
                >
                    <Sparkles size={15} />AI
                </button>
            {/if}
        </div>
    {/if}

    {#if banner}
        <div class="banner" class:closed role="status">
            <span>{banner}</span>
            {#if wsInfo && closed}
                <button
                    type="button"
                    class="banner-btn"
                    onclick={() => location.reload()}
                >
                    Reconnect
                </button>
            {:else if sessionNotFound && everConnected}
                <button
                    type="button"
                    class="banner-btn"
                    onclick={startNewSession}
                >
                    Start new session
                </button>
            {:else if closed}
                <button type="button" class="banner-btn" onclick={goToTargets}>
                    Back to targets
                </button>
            {:else if ws?.superseded}
                <button
                    type="button"
                    class="banner-btn"
                    onclick={() => ws?.reconnectNow()}
                >
                    Use here
                </button>
            {:else if everConnected && ws && ws.attempt >= 2}
                <button
                    type="button"
                    class="banner-btn"
                    onclick={() => ws?.reconnectNow()}
                >
                    Reconnect now
                </button>
            {:else if notice && banner === notice}
                <button
                    type="button"
                    class="banner-x"
                    aria-label="Dismiss"
                    onclick={() => (notice = null)}
                >
                    <X size={14} />
                </button>
            {/if}
        </div>
    {/if}

    {#if installPrompt && !closed}
        <div class="banner install" role="status">
            <span>
                {installing
                    ? 'Installing tmux on the host…'
                    : `${wsInfo?.targetName ?? 'This host'} has no tmux. Install a private copy in ~/.local/share/warpgate (no root needed) so shells keep running when Warpgate restarts?`}
            </span>
            {#if !installing}
                <button type="button" class="banner-btn" onclick={installTmux}>
                    Install
                </button>
                <button type="button" class="banner-btn" onclick={skipInstall}>
                    Not now
                </button>
            {/if}
        </div>
    {/if}

    {#if sftpUnavailable && !sftpNoticeDismissed && everConnected && !closed}
        <div class="banner subtle" role="status">
            <span>{sftpUnavailable}</span>
            <button
                type="button"
                class="banner-x"
                aria-label="Dismiss"
                onclick={() => (sftpNoticeDismissed = true)}
            >
                <X size={14} />
            </button>
        </div>
    {/if}

    <div class="body layout-{layout}">
        <section
            class="term-pane"
            aria-label="Terminal"
            style:background-color={THEME.background}
            ondragover={onTermDragOver}
            ondragleave={onTermDragLeave}
            ondrop={onTermDrop}
        >
            {#if channelOrder.length > 1 || connected}
                <div class="channel-bar">
                    {#each channelOrder as id (id)}
                        {@const ch = channels.get(id)}
                        {#if ch}
                            <div
                                class="channel"
                                class:active={id === activeChannelId}
                                class:ended={ch.closed}
                            >
                                <button
                                    type="button"
                                    class="channel-label"
                                    onclick={() => switchToChannel(id)}
                                    title={ch.terminalTitle ?? ch.label}
                                >
                                    <Terminal size={13} />
                                    <span>{ch.terminalTitle ?? ch.label}</span>
                                </button>
                                {#if !viewOnly}
                                    <button
                                        type="button"
                                        class="channel-close"
                                        aria-label="Close {ch.label}"
                                        title={ch.tmux && wsInfo?.shared
                                            ? 'Close this shell (for everyone)'
                                            : 'Close this shell'}
                                        onclick={() => closeTab(id)}
                                    >
                                        <X size={12} />
                                    </button>
                                {/if}
                            </div>
                        {/if}
                    {/each}
                    {#if connected && !viewOnly}
                        <button
                            type="button"
                            class="channel-add"
                            aria-label="New shell"
                            title="New shell"
                            onclick={requestNewChannel}
                        >
                            <Plus size={14} />
                        </button>
                    {/if}
                </div>
            {/if}

            <div class="terminal-area" use:observeResize>
                {#each channelOrder as id (id)}
                    {#if channels.has(id)}
                        <SshTerminalTab
                            bind:this={tabs[id]}
                            active={id === activeChannelId}
                            {fontSize}
                            readOnly={!connected || viewOnly}
                            nativeKeyboard={!virtualKeyboard}
                            onPasteImage={image => pasteImage(id, image)}
                            onInput={data =>
                                send({
                                    type: 'input',
                                    channel_id: id,
                                    data: bytesToBase64(data),
                                })}
                            onResize={(cols, rows) =>
                                send({
                                    type: 'resize',
                                    channel_id: id,
                                    cols,
                                    rows,
                                })}
                            onTitleChange={title =>
                                updateChannel(id, { terminalTitle: title })}
                            onCwdChange={cwd => {
                                if (channels.get(id)?.cwd !== cwd) {
                                    updateChannel(id, { cwd })
                                }
                            }}
                        />
                    {/if}
                {/each}
            </div>

            {#if virtualKeyboard && keyboardVisible && !closed}
                <VirtualKeyboard
                    disabled={!connected}
                    target={activeChannelId}
                    onSend={data => {
                        if (activeChannelId) {
                            tabs[activeChannelId]?.sendInput(data)
                        }
                    }}
                    onPaste={text => {
                        if (activeChannelId) {
                            tabs[activeChannelId]?.paste(text)
                        }
                    }}
                    onHide={() => (keyboardVisible = false)}
                    applicationCursor={() =>
                        activeChannelId
                            ? (tabs[activeChannelId]?.applicationCursor() ??
                              false)
                            : false}
                />
            {/if}

            {#if termDrag && dropDir}
                <div class="term-drop">
                    <div>
                        <Upload size={26} />
                        <span
                            >Drop to upload to
                            <span class="mono"
                                >{shortPath(dropDir, filesHome)}</span
                            ></span
                        >
                    </div>
                </div>
            {/if}
        </section>

        {#if filesMounted && sftp}
            <aside
                class="side-pane files-pane"
                class:open={filesVisible}
                inert={!filesVisible}
                aria-label="Files"
            >
                <FilesPanel
                    client={sftp}
                    transfers={getTransfers(sftp)}
                    {terminalCwd}
                    closable={layout === 'drawer'}
                    onClose={() => (sideView = null)}
                    onUnavailable={message => {
                        sftpUnavailable = message
                        showToast(message)
                    }}
                    onSettled={() => (sftpProbed = true)}
                    bind:path={filesPath}
                    bind:home={filesHome}
                />
            </aside>
        {/if}

        {#if aiMounted && aiInfo && sessionId}
            <aside
                class="side-pane ai-pane"
                class:open={aiVisible}
                inert={!aiVisible}
                aria-label="AI assistant"
            >
                <AiPanel
                    availability={aiInfo}
                    {sessionId}
                    targetName={sessionInfo?.targetName ?? null}
                    shellId={activeChannelId}
                    shellLabel={activeChannelId
                        ? (channels.get(activeChannelId)?.terminalTitle ??
                          channels.get(activeChannelId)?.label ??
                          null)
                        : null}
                    shellIds={channelOrder}
                    getTerminal={terminalOf}
                    {connected}
                    visible={aiVisible}
                    closable={layout === 'drawer'}
                    onClose={() => (sideView = null)}
                />
            </aside>
        {/if}
    </div>
</div>

<Toaster />

{#if sessionInfo}
    <Modal
        isOpen={showInstructions}
        toggle={() => (showInstructions = false)}
        size="lg"
    >
        <ModalBody>
            <ConnectionInstructions
                targetName={sessionInfo.targetName}
                targetKind={sessionInfo.targetKind}
                username={$serverInfo?.username}
            />
        </ModalBody>
        <ModalFooter>
            <Button
                color="secondary"
                class="modal-button"
                onclick={() => (showInstructions = false)}
            >
                Close
            </Button>
        </ModalFooter>
    </Modal>
{/if}

{#if wsInfo}
    <SessionSettings
        session={wsInfo}
        isOpen={settingsOpen}
        confirmEndInitially={endRequested}
        onClose={() => (settingsOpen = false)}
        onUpdated={info => (wsInfo = info)}
        onEnded={onWorkspaceEnded}
    />
{/if}

{#if pendingHostKey}
    <Modal isOpen={true} backdrop="static" keyboard={false}>
        <ModalBody>
            <div class="mb-3">
                There is currently no trusted {pendingHostKey.key_type} key for
                the SSH server at {pendingHostKey.host}:{pendingHostKey.port}.
                Trust this key?
            </div>
            <code class="host-key"
                >{pendingHostKey.key_type} {pendingHostKey.key_base64}</code
            >
        </ModalBody>
        <ModalFooter>
            <Button
                color="danger"
                class="modal-button"
                onclick={() => {
                    send({ type: 'reject_host_key' })
                    pendingHostKey = null
                    disconnect()
                }}
            >
                Reject and disconnect
            </Button>
            <Button
                color="primary"
                class="modal-button"
                onclick={() => {
                    send({ type: 'accept_host_key' })
                    pendingHostKey = null
                }}
            >
                Accept and connect
            </Button>
        </ModalFooter>
    </Modal>
{/if}

<style lang="scss">
    :global(body) {
        margin: 0;
        overflow: hidden;
    }

    .wsh {
        display: flex;
        flex-direction: column;
        height: 100vh;
        height: 100dvh;
        background: var(--wg-term-bg);
        font-family: var(--wg-sans);
    }

    // Terminal chrome stays dark in both themes
    .bar {
        flex: none;
        display: flex;
        align-items: center;
        gap: 8px;
        height: 56px;
        padding: 0 12px;
        padding-top: env(safe-area-inset-top, 0px);
        box-sizing: content-box;
        background: var(--wg-term-bar);
        border-bottom: 1px solid rgba(255, 255, 255, 0.07);
        color: #e9eaeb;
    }

    .bar-icon,
    :global(.wsh-bar-icon.btn) {
        display: grid;
        place-items: center;
        flex: none;
        width: 38px;
        height: 38px;
        padding: 0;
        border-radius: 9px;
        border: 1px solid rgba(255, 255, 255, 0.14);
        background: transparent;
        color: #9a9fa6;
        cursor: pointer;

        &:hover {
            color: #e9eaeb;
            background: rgba(255, 255, 255, 0.06);
        }
    }

    .bar-icon.ghost {
        border-color: transparent;
    }

    .target {
        flex: 1;
        min-width: 0;
    }

    .target-name {
        display: flex;
        align-items: center;
        gap: 8px;
        min-width: 0;
        font: 600 14px var(--wg-mono);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .session-name {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        min-width: 0;
        max-width: 220px;
        padding: 1px 8px;
        border-radius: 99px;
        border: 1px solid rgba(255, 255, 255, 0.16);
        background: transparent;
        color: #b9bec5;
        font: 500 12px var(--wg-sans);
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        cursor: pointer;

        &:hover {
            color: #e8eaed;
            border-color: rgba(255, 255, 255, 0.3);
        }
    }

    .shared-by {
        font: 400 11px var(--wg-sans);
        color: #8b9098;
    }

    .rec,
    .status {
        display: flex;
        align-items: center;
        gap: 6px;
        font: 500 11px var(--wg-mono);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .rec {
        color: oklch(0.7 0.17 25);

        .dot {
            flex: none;
            width: 6px;
            height: 6px;
            border-radius: 99px;
            background: currentColor;
            animation: wsh-pulse 1.4s infinite;
        }
    }

    .status {
        color: #9a9fa6;

        &.warn {
            color: oklch(0.8 0.13 80);
        }
    }

    @keyframes wsh-pulse {
        0%,
        100% {
            opacity: 1;
        }
        50% {
            opacity: 0.35;
        }
    }

    .bar-btn {
        display: inline-flex;
        align-items: center;
        flex: none;
        gap: 6px;
        height: 38px;
        padding: 0 12px;
        border-radius: 9px;
        border: 1px solid rgba(255, 255, 255, 0.14);
        background: transparent;
        color: #e9eaeb;
        font: 500 13px var(--wg-sans);
        cursor: pointer;

        &:hover {
            background: rgba(255, 255, 255, 0.06);
        }

        &.active {
            border-color: var(--wg-term-accent);
            background: rgba(127, 209, 185, 0.12);
            color: var(--wg-term-accent);
        }

        &.square {
            width: 38px;
            padding: 0;
            justify-content: center;
        }
    }

    .menu-check {
        display: inline-flex;
        width: 16px;
    }

    .disconnect {
        display: inline-flex;
        align-items: center;
        flex: none;
        gap: 6px;
        height: 38px;
        padding: 0 12px;
        border-radius: 9px;
        border: 0;
        background: oklch(0.28 0.06 25);
        color: oklch(0.75 0.16 25);
        font: 500 13px var(--wg-sans);
        cursor: pointer;

        &:hover {
            background: oklch(0.32 0.08 25);
        }
    }

    @media (max-width: 779px) {
        .disconnect .label {
            display: none;
        }
    }

    .mode-tabs {
        flex: none;
        display: flex;
        gap: 4px;
        padding: 6px 10px;
        background: var(--wg-term-bar);
        border-bottom: 1px solid rgba(255, 255, 255, 0.07);

        button {
            flex: 1;
            display: inline-flex;
            align-items: center;
            justify-content: center;
            gap: 6px;
            height: 34px;
            border-radius: 8px;
            border: 0;
            background: transparent;
            color: #9a9fa6;
            font: 500 13px var(--wg-sans);
            cursor: pointer;

            &.active {
                background: rgba(255, 255, 255, 0.08);
                color: #e9eaeb;
            }
        }

        .badge-count {
            font: 600 10px var(--wg-mono);
            padding: 1px 6px;
            border-radius: 99px;
            background: var(--wg-term-accent);
            color: #06201b;
        }
    }

    .banner {
        flex: none;
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 8px 14px;
        background: oklch(0.3 0.05 80);
        color: oklch(0.88 0.1 80);
        font-size: 13px;

        span {
            flex: 1;
            min-width: 0;
        }

        &.closed {
            background: oklch(0.28 0.06 25);
            color: oklch(0.85 0.1 25);
        }

        &.subtle {
            background: #1c1f23;
            color: #9a9fa6;
        }

        &.install {
            background: oklch(0.28 0.05 250);
            color: oklch(0.9 0.05 250);
        }
    }

    .banner-btn {
        flex: none;
        height: 28px;
        padding: 0 10px;
        border-radius: 7px;
        border: 1px solid rgba(255, 255, 255, 0.2);
        background: transparent;
        color: inherit;
        font: 500 12px var(--wg-sans);
        cursor: pointer;
    }

    .banner-x {
        display: grid;
        place-items: center;
        flex: none;
        width: 26px;
        height: 26px;
        border-radius: 6px;
        border: 0;
        background: transparent;
        color: inherit;
        cursor: pointer;
    }

    .body {
        flex: 1;
        min-height: 0;
        display: flex;
        position: relative;
    }

    .term-pane {
        position: relative;
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
    }

    .channel-bar {
        flex: none;
        display: flex;
        align-items: center;
        gap: 4px;
        padding: 6px 8px 0;
        overflow-x: auto;
        scrollbar-width: none;
    }

    .channel {
        display: flex;
        align-items: center;
        flex: none;
        max-width: 220px;
        height: 28px;
        border-radius: 7px;
        color: #7d837c;

        &:hover {
            background: rgba(255, 255, 255, 0.04);
        }

        &.active {
            background: rgba(255, 255, 255, 0.08);
            color: var(--wg-term-fg);
        }

        &.ended .channel-label span {
            text-decoration: line-through;
            opacity: 0.7;
        }
    }

    .channel-label {
        display: flex;
        align-items: center;
        gap: 6px;
        min-width: 0;
        height: 100%;
        padding: 0 4px 0 10px;
        border: 0;
        background: transparent;
        color: inherit;
        font: 500 12px var(--wg-mono);
        cursor: pointer;

        span {
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }
    }

    .channel-close,
    .channel-add {
        display: grid;
        place-items: center;
        flex: none;
        width: 22px;
        height: 22px;
        margin-right: 3px;
        border-radius: 5px;
        border: 0;
        background: transparent;
        color: inherit;
        cursor: pointer;

        &:hover {
            background: rgba(255, 255, 255, 0.1);
            color: #e9eaeb;
        }
    }

    .channel-add {
        width: 28px;
        height: 28px;
        color: #7d837c;
    }

    .terminal-area {
        position: relative;
        flex: 1;
        min-height: 0;
        overflow: hidden;
    }

    .term-drop {
        position: absolute;
        inset: 10px;
        z-index: 3;
        display: grid;
        place-items: center;
        padding: 20px;
        border: 2px dashed var(--wg-term-accent);
        border-radius: 12px;
        background: rgba(12, 14, 15, 0.85);
        color: #eef0ec;
        font: 500 15px var(--wg-sans);
        text-align: center;
        pointer-events: none;

        > div {
            display: flex;
            flex-direction: column;
            align-items: center;
            gap: 10px;

            :global(svg) {
                color: var(--wg-term-accent);
            }
        }

        .mono {
            font-family: var(--wg-mono);
        }
    }

    .side-pane {
        display: flex;
        flex-direction: column;
        min-height: 0;
        background: var(--wg-surface);
        color: var(--wg-text);
    }

    .layout-split .side-pane {
        flex: none;
        width: 0;
        overflow: hidden;
        border-left: 0 solid var(--wg-line);
        transition: width 0.2s ease;

        &.open {
            width: 380px;
            border-left-width: 1px;
        }

        &.ai-pane.open {
            width: 420px;
        }
    }

    .layout-drawer .side-pane {
        position: absolute;
        top: 12px;
        right: 12px;
        bottom: 12px;
        z-index: 5;
        width: 460px;
        max-width: calc(100% - 24px);
        overflow: hidden;
        border-radius: 14px;
        border: 1px solid var(--wg-line-strong);
        box-shadow: 0 24px 60px -12px rgba(0, 0, 0, 0.55);
        transform: translateX(calc(100% + 24px));
        visibility: hidden;
        transition:
            transform 0.25s ease,
            visibility 0s linear 0.25s;

        &.open {
            transform: none;
            visibility: visible;
            transition: transform 0.25s ease;
        }
    }

    // Side panels cover the terminal instead of hiding it, so xterm keeps its size
    .layout-tab .side-pane {
        position: absolute;
        inset: 0;
        z-index: 5;
        display: none;

        &.open {
            display: flex;
        }
    }

    .font-size-row {
        padding: 0.25rem 1rem;
        min-width: 220px;
        pointer-events: none;

        button {
            pointer-events: initial;
        }
    }

    .host-key {
        word-break: break-all;
    }
</style>
