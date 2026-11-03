<script lang="ts">
    import {
        ArrowLeft,
        ArrowLeftRight,
        Hand,
        List,
        LogOut,
        Monitor,
        Play,
        Plug,
        Power,
        Square,
        Terminal,
        UserRound,
    } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import {
        ApprovalRequestStatus,
        api,
        type Recording,
        type TargetSessionSnapshot,
        type UserSessionSnapshot,
    } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import TargetBadge from 'admin/log-viewer/TargetBadge.svelte'
    import UserBadge from 'admin/log-viewer/UserBadge.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import DelayedSpinner from 'common/DelayedSpinner.svelte'
    import { stringifyError } from 'common/errors'
    import { PROTOCOL_PROPERTIES } from 'common/protocols'
    import RelativeDate from 'common/RelativeDate.svelte'
    import {
        type RecordingMetadata,
        recordingMetadataToFieldSet,
        recordingTypeLabel,
    } from 'common/recordings'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { showToast } from 'common/ui/toast'
    import { onDestroy } from 'svelte'
    import { link } from 'svelte-spa-router'
    import firstBy from 'thenby'
    import LogViewer from '../log-viewer/LogViewer.svelte'
    import {
        displayedTargetSessions,
        formatSpan,
        recordingLink,
        sessionDuration,
        targetKind,
    } from './sessionHelpers'

    interface Props {
        params: { id: string }
    }

    let { params = { id: '' } }: Props = $props()

    let error: string | null = $state(null)
    let session: UserSessionSnapshot | null = $state(null)
    let recordings: Recording[] | null = $state(null)
    let now = $state(new Date())

    async function load() {
        session = await api.getSession(params)
        session.targetSessions.sort(firstBy(x => x.started, 'desc'))
        recordings = await api.getSessionRecordings(params)
        now = new Date()
    }

    async function close() {
        if (!session) return
        await api.closeSession(session)
        showToast('Session ended')
    }

    function getRecordingsForSession(s: TargetSessionSnapshot) {
        return recordings?.filter(x => x.sessionId === s.id) ?? []
    }

    function parseMetadata(recording: Recording): RecordingMetadata | null {
        try {
            return JSON.parse(recording.metadata)
        } catch {
            return null
        }
    }

    function recordingIcon(recording: Recording) {
        switch (parseMetadata(recording)?.type) {
            case 'kubernetes-api':
                return List
            case 'kubernetes-exec':
            case 'kubernetes-attach':
            case 'ssh-shell':
            case 'ssh-exec':
                return Terminal
            case 'ssh-direct-tcpip':
            case 'ssh-direct-socket':
            case 'ssh-forwarded-tcpip':
            case 'ssh-forwarded-socket':
                return ArrowLeftRight
            case 'desktop':
                return Monitor
        }
        return Square
    }

    const title = $derived.by(() => {
        if (!session) {
            return 'Session'
        }
        const target = session
            ? displayedTargetSessions(session)[0]?.target?.name
            : undefined
        const user = session.username
        if (user && target) {
            return `${user} → ${target}`
        }
        return user ?? `${session.protocol} session`
    })

    const subtitle = $derived.by(() => {
        if (!session) {
            return undefined
        }
        const parts = [
            `${session.protocol} session`,
            `started ${session.started.toLocaleString()}`,
            session.ended
                ? `lasted ${sessionDuration(session)}`
                : `live for ${sessionDuration(session, now)}`,
        ]
        if (session.nodeHostname) {
            parts.push(`on ${session.nodeHostname}`)
        }
        return parts.join(' · ')
    })

    load().catch(async e => {
        error = await stringifyError(e)
    })

    const interval = setInterval(load, 1000)
    onDestroy(() => clearInterval(interval))
</script>

<PageHeader {title} {subtitle}>
    {#snippet back()}
        <a href="/status/sessions" use:link><ArrowLeft size={16} />Sessions</a>
    {/snippet}
    {#snippet actions()}
        {#if session &&
            !session.ended &&
            $adminPermissions.sessionsTerminate &&
            PROTOCOL_PROPERTIES[session.protocol]?.sessionsCanBeClosed}
            <AsyncButton color="danger" click={close}>
                <Power size={15} />
                End session
            </AsyncButton>
        {/if}
    {/snippet}
    {#if session}
        <div class="status-line">
            {#if session.ended}
                <span class="ended">Ended</span>
            {:else}
                <span class="live"><span class="dot wg-pulse"></span>Live</span>
            {/if}
        </div>
    {/if}
</PageHeader>

{#if !session && !error}
    <DelayedSpinner />
{/if}

{#if error}
    <Alert color="danger">{error}</Alert>
{/if}

{#if session}
    <div class="timeline wg-surface">
        <div class="row-item">
            <div class="icon"><Plug size={16} /></div>
            <div class="body">
                <span class="label">Connected from</span>
                <span class="mono">{session.remoteAddress}</span>
            </div>
            <span class="when"><RelativeDate date={session.started} /></span>
        </div>

        <div class="row-item">
            <div class="icon"><UserRound size={16} /></div>
            <div class="body">
                {#if session.username}
                    <span class="label">Authenticated as</span>
                    <UserBadge id={session.userId} name={session.username} />
                {:else}
                    <span class="label">
                        {#if session.ended}
                            Not authenticated
                        {:else}
                            Not authenticated yet
                        {/if}
                    </span>
                {/if}
            </div>
        </div>

        {#each session.adminApprovals as approval (approval)}
            <div class="row-item">
                <div
                    class="icon"
                    class:pending={approval.status ===
                        ApprovalRequestStatus.Pending}
                >
                    <Hand size={16} />
                </div>
                <div class="body">
                    <span class="label">
                        {#if approval.status === ApprovalRequestStatus.Pending}
                            Requesting approval for
                        {:else if approval.status ===
                            ApprovalRequestStatus.Approved}
                            Approved for
                        {:else if approval.status ===
                            ApprovalRequestStatus.Rejected}
                            Rejected for
                        {:else if approval.status ===
                            ApprovalRequestStatus.TimedOut}
                            Request timed out for
                        {/if}
                    </span>
                    <TargetBadge
                        id={approval.targetId}
                        name={approval.target}
                    />
                    {#if approval.resolvedAt && approval.resolvedByUsername}
                        <span class="label">by</span>
                        <UserBadge
                            id={approval.resolvedByUserId}
                            name={approval.resolvedByUsername}
                        />
                    {/if}
                </div>
                {#if approval.resolvedAt}
                    <span class="when">
                        <RelativeDate date={approval.resolvedAt} />
                    </span>
                {/if}
            </div>
        {/each}

        {#each session.targetSessions as targetSession (targetSession.id)}
            {@const kind = targetKind(targetSession.target)}
            <div class="row-item">
                <div class="icon" class:live={!targetSession.ended}>
                    <Monitor size={16} />
                </div>
                <div class="body">
                    <span class="label">Connected to</span>
                    {#if targetSession.target}
                        <TargetBadge
                            id={targetSession.targetId}
                            name={targetSession.target.name}
                        />
                        {#if kind}
                            <KindBadge {kind} />
                        {/if}
                    {:else}
                        <span class="label">a now deleted target</span>
                    {/if}
                    {#if targetSession.ended}
                        <span class="label">
                            ·
                            {formatSpan(
                                targetSession.ended.getTime() -
                                    targetSession.started.getTime(),
                            )}
                        </span>
                    {/if}
                </div>
                <span class="when">
                    {#if targetSession.nodeHostname}
                        via {targetSession.nodeHostname} ·
                    {/if}
                    <RelativeDate date={targetSession.started} />
                </span>
            </div>

            {#each getRecordingsForSession(
                targetSession,
            ) as recording (recording.id)}
                {@const metadata = parseMetadata(recording)}
                {@const Icon = recordingIcon(recording)}
                {@const isLive = !session.ended && !recording.ended}
                {@const canView = $adminPermissions.recordingsView}
                <svelte:element
                    this={canView ? 'a' : 'div'}
                    class="row-item recording"
                    class:clickable={canView}
                    href={canView
                        ? `#${recordingLink(recording, session.id)}`
                        : undefined}
                >
                    <div class="play-tile" class:live={isLive}>
                        <Play size={15} />
                    </div>
                    <div class="body">
                        <span class="rec-label">
                            <Icon size={14} />
                            {recordingTypeLabel(recording)}
                        </span>
                        {#if isLive}
                            <span class="live-tag">
                                <span class="dot wg-pulse"></span>Recording
                            </span>
                        {/if}
                        {#if metadata}
                            {#each recordingMetadataToFieldSet(
                                metadata,
                            ) as item (item[0])}
                                <span class="field">
                                    <span class="label">{item[0]}:</span>
                                    <span class="mono">{item[1]}</span>
                                </span>
                            {/each}
                        {/if}
                    </div>
                    <span class="when">
                        <RelativeDate date={recording.started} />
                    </span>
                </svelte:element>
            {/each}
        {/each}

        {#if session.ended && session.protocol !== 'HTTP'}
            <div class="row-item">
                <div class="icon"><LogOut size={16} /></div>
                <div class="body">
                    <span class="label">Disconnected</span>
                </div>
                <span class="when"><RelativeDate date={session.ended} /></span>
            </div>
        {/if}
    </div>

    <h2 class="section-title">Log</h2>
    <LogViewer
        filters={{
            sessionId: session.id,
        }}
    />
{/if}

<style lang="scss">
    .status-line {
        display: flex;
        gap: 8px;
        font: 500 12px var(--wg-sans);
    }

    .live {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        color: var(--wg-ok);
    }

    .ended {
        color: var(--wg-muted);
    }

    .dot {
        width: 7px;
        height: 7px;
        border-radius: 99px;
        background: currentColor;
        animation: wgpulse 1.6s infinite;
    }

    .timeline {
        overflow: hidden;
        margin-bottom: 2rem;
    }

    .row-item {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 14px;
        padding: 12px 18px;
        border-bottom: 1px solid var(--wg-line);
        color: var(--wg-text);
        text-decoration: none !important;

        &:last-child {
            border-bottom: 0;
        }

        &.recording {
            padding-left: 34px;
        }

        &.clickable:hover {
            background: var(--wg-surface2);
        }
    }

    .icon {
        width: 32px;
        height: 32px;
        border-radius: 9px;
        background: var(--wg-surface2);
        color: var(--wg-muted);
        display: grid;
        place-items: center;
        flex: none;

        &.live {
            color: var(--wg-ok);
        }

        &.pending {
            color: var(--wg-warn);
            background: var(--wg-warn-soft);
            animation: wgpulse 1.6s infinite;
        }
    }

    .play-tile {
        width: 32px;
        height: 32px;
        border-radius: 9px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
        display: grid;
        place-items: center;
        flex: none;

        &.live {
            animation: wgpulse 1.6s infinite;
        }
    }

    .body {
        flex: 1 1 240px;
        min-width: 0;
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 8px;
        font-size: 14px;
    }

    .label {
        color: var(--wg-muted);
    }

    .mono {
        font-family: var(--wg-mono);
        font-size: 13px;
        overflow-wrap: anywhere;
    }

    .rec-label {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        font-weight: 500;
    }

    .live-tag {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        color: var(--wg-ok);
        font: 500 12px var(--wg-sans);
    }

    .field {
        font-size: 13px;
    }

    .when {
        margin-left: auto;
        font-size: 12px;
        color: var(--wg-muted);
        white-space: nowrap;
    }

    .section-title {
        font: 600 18px var(--wg-sans);
        margin: 0 0 12px;
    }
</style>
