<script lang="ts">
    import { ArrowLeft, Download, ExternalLink } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import {
        api,
        type Recording,
        type RecordingDetail,
        RecordingKind,
        type TargetSessionSnapshot,
        type UserSessionSnapshot,
    } from 'admin/lib/api'
    import DesktopRecordingPlayer from 'admin/player/DesktopRecordingPlayer.svelte'
    import TerminalRecordingPlayer from 'admin/player/TerminalRecordingPlayer.svelte'
    import DelayedSpinner from 'common/DelayedSpinner.svelte'
    import { stringifyError } from 'common/errors'
    import {
        type RecordingMetadata,
        recordingMetadataToFieldSet,
        recordingTypeLabel,
    } from 'common/recordings'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { formatSize } from 'gateway/web-ssh/format'
    import { onDestroy } from 'svelte'
    import { link, router } from 'svelte-spa-router'
    import { adminPermissions } from '../lib/store'
    import KubernetesRecording from './KubernetesRecording.svelte'
    import {
        type DetectedCommand,
        findUserSessionForTargetSession,
        formatClock,
        formatSpan,
        loadRecordingCommands,
        targetKind,
    } from './sessionHelpers'

    interface Props {
        params: { id: string }
    }

    let { params = { id: '' } }: Props = $props()

    const COMMANDS_POLL_MS = 5000

    let error: string | null = $state(null)
    let recording: RecordingDetail | null = $state(null)
    let session: UserSessionSnapshot | null = $state(null)
    let targetSession: TargetSessionSnapshot | undefined = $state()
    let commands: DetectedCommand[] = $state([])
    let currentTime = $state(0)
    let terminalPlayer: TerminalRecordingPlayer | undefined = $state()
    let commandsTimer: ReturnType<typeof setInterval> | undefined

    const sessionParam = $derived(
        new URLSearchParams(router.querystring ?? '').get('session') ??
            undefined,
    )

    const metadata = $derived.by(() => {
        try {
            return recording
                ? (JSON.parse(recording.metadata) as RecordingMetadata | null)
                : null
        } catch {
            return null
        }
    })

    const title = $derived.by(() => {
        if (!recording) {
            return 'Recording'
        }
        const user = session?.username
        const target = targetSession?.target?.name
        if (user && target) {
            return `${user} → ${target}`
        }
        return user ?? target ?? recordingTypeLabel(recording)
    })

    const meta = $derived.by(() => {
        if (!recording) {
            return undefined
        }
        const parts = [
            recording.started.toLocaleString(),
            recordingTypeLabel(recording),
            recording.ended
                ? formatSpan(
                      recording.ended.getTime() - recording.started.getTime(),
                  )
                : 'Live now',
        ]
        if (recording.sizeBytes !== undefined) {
            parts.push(formatSize(recording.sizeBytes))
        }
        for (const [key, value] of metadata
            ? recordingMetadataToFieldSet(metadata)
            : []) {
            parts.push(`${key}: ${value}`)
        }
        return parts.join(' · ')
    })

    const activeCommandIndex = $derived.by(() => {
        let active = -1
        for (const [i, c] of commands.entries()) {
            if (c.time <= currentTime + 0.05) {
                active = i
            }
        }
        return active
    })

    async function load() {
        if (!$adminPermissions.recordingsView) {
            error = 'You do not have permission to view recordings.'
            return
        }
        const rec = await api.getRecording(params)
        recording = rec
        void loadContext(rec)
    }

    // Who/what the recording belongs to, and the commands detected in it. All of
    // it is optional decoration: a failure leaves the player working.
    async function loadContext(rec: Recording) {
        let userSessionId = sessionParam
        try {
            userSessionId ??= await findUserSessionForTargetSession(
                rec.sessionId,
            )
        } catch {
            // no log access
        }
        if (!userSessionId) {
            return
        }
        if ($adminPermissions.sessionsView) {
            try {
                session = await api.getSession({ id: userSessionId })
                targetSession = session.targetSessions.find(
                    t => t.id === rec.sessionId,
                )
            } catch {
                session = null
            }
        }
        if (rec.kind === RecordingKind.Terminal) {
            const id = userSessionId
            await refreshCommands(rec, id)
            if (!rec.ended) {
                commandsTimer = setInterval(
                    () => refreshCommands(rec, id),
                    COMMANDS_POLL_MS,
                )
            }
        }
    }

    async function refreshCommands(rec: Recording, userSessionId: string) {
        try {
            commands = await loadRecordingCommands(rec, userSessionId)
        } catch {
            // Logs are not readable: leave the panel out
        }
    }

    function seekToCommand(command: DetectedCommand) {
        // Land just before the detected command so its entry is visible
        terminalPlayer?.jumpTo(Math.max(0, command.time - 0.5))
    }

    function getTCPDumpURL() {
        return `/@warpgate/admin/api/recordings/${recording?.id}/tcpdump`
    }

    onDestroy(() => clearInterval(commandsTimer))

    load().catch(async e => {
        error = await stringifyError(e)
    })
</script>

<PageHeader {title} subtitle={meta}>
    {#snippet back()}
        <a href="/recordings" use:link><ArrowLeft size={16} />Recordings</a>
    {/snippet}
    {#snippet actions()}
        {#if session}
            <a
                class="btn btn-secondary"
                href="/status/sessions/{session.id}"
                use:link
            >
                <ExternalLink size={15} />
                Session details
            </a>
        {/if}
    {/snippet}
    {#if targetSession?.target}
        {@const kind = targetKind(targetSession.target)}
        {#if kind}
            <div><KindBadge {kind} /></div>
        {/if}
    {/if}
</PageHeader>

{#if !recording && !error}
    <DelayedSpinner />
{/if}

{#if error}
    <Alert color="danger">{error}</Alert>
{/if}

{#if recording?.kind === RecordingKind.Traffic}
    <div class="wg-surface traffic">
        <div>
            <strong>Network traffic capture</strong>
            <p>
                This recording holds raw traffic. Download it and open it in
                Wireshark or tcpdump.
            </p>
        </div>
        <a class="btn btn-primary" href={getTCPDumpURL()}>
            <Download size={16} />
            Download tcpdump file
        </a>
    </div>
{/if}

{#if recording?.kind === RecordingKind.Terminal}
    <div class="player-layout" class:with-commands={commands.length > 0}>
        <div class="player-col">
            <TerminalRecordingPlayer
                {recording}
                bind:this={terminalPlayer}
                bind:currentTime
            />
        </div>
        {#if commands.length}
            <div class="commands wg-surface">
                <div class="commands-title">
                    Commands
                    <span class="count">{commands.length}</span>
                </div>
                <div class="commands-list">
                    {#each commands as command, i (command.id)}
                        <button
                            type="button"
                            class="command"
                            class:active={i === activeCommandIndex}
                            title={command.command}
                            onclick={() => seekToCommand(command)}
                        >
                            <span class="t">{formatClock(command.time)}</span>
                            <span class="cmd">{command.command}</span>
                        </button>
                    {/each}
                </div>
            </div>
        {/if}
    </div>
{/if}

{#if recording?.kind === RecordingKind.Desktop}
    <div class="player-col desktop">
        <DesktopRecordingPlayer {recording} />
    </div>
{/if}

{#if recording?.kind === RecordingKind.Kubernetes}
    <KubernetesRecording {recording} />
{/if}

<style lang="scss">
    $player-height: clamp(380px, 64vh, 640px);

    .player-layout {
        display: flex;
        flex-wrap: wrap;
        gap: 16px;
        align-items: stretch;
    }

    .player-col {
        flex: 1 1 520px;
        min-width: 0;
        height: $player-height;
        display: flex;
        flex-direction: column;

        &.desktop {
            height: clamp(420px, 72vh, 820px);
        }
    }

    .commands {
        flex: 1 1 260px;
        max-width: 100%;
        height: $player-height;
        display: flex;
        flex-direction: column;
        overflow: hidden;
    }

    .with-commands .commands {
        flex: 0 1 320px;
    }

    @media (max-width: 860px) {
        .with-commands .commands {
            flex: 1 1 100%;
            height: auto;
            max-height: 320px;
        }
    }

    .commands-title {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 14px 16px;
        font: 600 14px var(--wg-sans);
        border-bottom: 1px solid var(--wg-line);

        .count {
            font: 500 12px var(--wg-mono);
            padding: 1px 7px;
            border-radius: 99px;
            background: var(--wg-surface2);
            color: var(--wg-muted);
        }
    }

    .commands-list {
        overflow-y: auto;
        min-height: 0;
    }

    .command {
        display: flex;
        align-items: center;
        gap: 10px;
        width: 100%;
        padding: 10px 16px;
        border: 0;
        border-bottom: 1px solid var(--wg-line);
        background: transparent;
        color: var(--wg-text);
        text-align: left;
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
        }

        &.active {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        .t {
            font: 400 12px var(--wg-mono);
            color: var(--wg-muted);
            width: 48px;
            flex: none;
        }

        .cmd {
            font: 500 13px var(--wg-mono);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
            min-width: 0;
        }
    }

    .traffic {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: 12px 20px;
        padding: 18px;

        p {
            margin: 4px 0 0;
            color: var(--wg-muted);
            font-size: 14px;
        }
    }
</style>
