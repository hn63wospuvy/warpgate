<script lang="ts">
    import {
        ArrowRight,
        ExternalLink,
        Monitor,
        Pencil,
        Table2,
        Terminal,
        X,
    } from '@lucide/svelte'
    import ConnectionInstructions from 'common/ConnectionInstructions.svelte'
    import KindIcon from 'common/ui/KindIcon.svelte'
    import { TargetKind, type TargetSnapshot } from 'gateway/lib/api'
    import { openTargetsInNewTab, serverInfo } from 'gateway/lib/store'
    import { onMount } from 'svelte'
    import {
        isDatabase,
        isDesktop,
        targetAddress,
        urlForTarget,
        webDbUrl,
    } from './targetActions'

    interface Props {
        target: TargetSnapshot
        close: () => void
        openWebSsh: (target: TargetSnapshot) => void
        openWebDesktop: (target: TargetSnapshot) => void
        openWebDb: (target: TargetSnapshot) => void
        openHttp: (target: TargetSnapshot) => void
    }

    const {
        target,
        close,
        openWebSsh,
        openWebDesktop,
        openWebDb,
        openHttp,
    }: Props = $props()

    const webClientsEnabled = $derived($serverInfo?.webClientsEnabled ?? true)
    const canEditTargets = $derived(
        $serverInfo?.adminPermissions?.targetsEdit ?? false,
    )
    const url = $derived(urlForTarget(target))
    const hasWebAction = $derived(
        target.kind === TargetKind.Http ||
            (webClientsEnabled &&
                (target.kind === TargetKind.Ssh ||
                    isDesktop(target.kind) ||
                    isDatabase(target.kind))),
    )
    const meta = $derived(
        [target.description, target.group?.name].filter(Boolean).join(' · '),
    )

    let panel: HTMLDivElement | undefined

    // Runs once: lock page scroll, move focus in, and give it back on close
    onMount(() => {
        const previous = document.activeElement as HTMLElement | null
        panel?.focus()
        const overflow = document.body.style.overflow
        document.body.style.overflow = 'hidden'
        return () => {
            document.body.style.overflow = overflow
            previous?.focus?.()
        }
    })

    function onKeydown(e: KeyboardEvent) {
        if (e.key === 'Escape') {
            e.preventDefault()
            close()
        }
    }

    // Plain clicks run the action in-app; modified clicks keep the link's
    // native behaviour (new tab / window)
    function intercept(e: MouseEvent, action: () => void) {
        if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) {
            return
        }
        e.preventDefault()
        action()
    }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="sheet-backdrop">
    <button
        type="button"
        class="scrim"
        tabindex="-1"
        aria-label="Close"
        onclick={close}
    ></button>
    <div
        class="sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="connection-sheet-title"
        tabindex="-1"
        bind:this={panel}
    >
        <div class="grabber" aria-hidden="true"></div>
        <div class="head">
            <KindIcon kind={target.kind} />
            <div class="title">
                <div class="name" id="connection-sheet-title">
                    {target.name}
                </div>
                <div class="address">{targetAddress(target, $serverInfo)}</div>
            </div>
            <button
                type="button"
                class="close"
                aria-label="Close"
                onclick={close}
            >
                <X size={18} />
            </button>
        </div>

        <div class="body">
            {#if meta}
                <p class="meta">{meta}</p>
            {/if}

            {#if target.kind === TargetKind.Ssh && webClientsEnabled && url}
                <a
                    class="primary"
                    href={url}
                    onclick={e => intercept(e, () => openWebSsh(target))}
                >
                    <Terminal size={20} />
                    <span class="text">
                        <span class="t1">Open web terminal</span>
                        <span class="t2"
                            >Runs in your browser, with file upload &amp;
                            download</span
                        >
                    </span>
                    <ArrowRight size={18} />
                </a>
            {:else if target.kind === TargetKind.Http && url}
                <a
                    class="primary"
                    href={url}
                    target={$openTargetsInNewTab ? '_blank' : undefined}
                    rel="noopener"
                    onclick={e => intercept(e, () => openHttp(target))}
                >
                    <ExternalLink size={20} />
                    <span class="text">
                        <span class="t1"
                            >{$openTargetsInNewTab
                                ? 'Open in new tab'
                                : 'Open'}</span
                        >
                        <span class="t2">You're already signed in</span>
                    </span>
                    <ArrowRight size={18} />
                </a>
            {:else if isDatabase(target.kind) && webClientsEnabled}
                <a
                    class="primary"
                    href={webDbUrl(target)}
                    onclick={e => intercept(e, () => openWebDb(target))}
                >
                    <Table2 size={20} />
                    <span class="text">
                        <span class="t1">Open SQL console</span>
                        <span class="t2"
                            >Browse tables and run queries in your browser</span
                        >
                    </span>
                    <ArrowRight size={18} />
                </a>
            {:else if isDesktop(target.kind) && webClientsEnabled && url}
                <a
                    class="primary"
                    href={url}
                    onclick={e => intercept(e, () => openWebDesktop(target))}
                >
                    <Monitor size={20} />
                    <span class="text">
                        <span class="t1">Open web desktop</span>
                        <span class="t2">Runs in your browser</span>
                    </span>
                    <ArrowRight size={18} />
                </a>
            {/if}

            <div class="client">
                <div class="section-label">
                    {#if target.kind === TargetKind.Http}
                        Direct link
                    {:else if hasWebAction}
                        Or use your own client
                    {:else}
                        Connect with your client
                    {/if}
                </div>
                <ConnectionInstructions
                    targetName={target.name}
                    username={$serverInfo?.username}
                    targetKind={target.kind ?? TargetKind.Ssh}
                    targetExternalHost={target.kind === TargetKind.Http
                        ? target.externalHost
                        : undefined}
                    targetDefaultDatabaseName={isDatabase(target.kind)
                        ? target.defaultDatabaseName
                        : undefined}
                />
            </div>

            {#if canEditTargets}
                <a
                    class="edit-link"
                    href={`/@warpgate/admin#/config/targets/${target.id}`}
                >
                    <Pencil size={14} />
                    Edit target
                </a>
            {/if}
        </div>
    </div>
</div>

<style lang="scss">
    .sheet-backdrop {
        position: fixed;
        inset: 0;
        z-index: 1050;
        background: var(--wg-backdrop);
        display: flex;
        align-items: center;
        justify-content: center;
        padding: 24px;
        animation: fade-in 0.15s ease;

        @media (max-width: 640px) {
            align-items: flex-end;
            padding: 0;
        }
    }

    .scrim {
        position: absolute;
        inset: 0;
        border: 0;
        padding: 0;
        background: transparent;
        cursor: default;
    }

    .sheet {
        position: relative;
        width: 100%;
        max-width: 560px;
        max-height: 92vh;
        overflow: auto;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-xl);
        box-shadow: 0 30px 80px -20px rgba(0, 0, 0, 0.5);
        outline: none;
        animation: rise 0.18s ease;

        @media (max-width: 640px) {
            max-width: 100%;
            border-radius: 18px 18px 0 0;
            border-bottom: 0;
            padding-bottom: env(safe-area-inset-bottom, 0px);
        }
    }

    .grabber {
        display: none;

        @media (max-width: 640px) {
            display: block;
            width: 38px;
            height: 4px;
            border-radius: 99px;
            background: var(--wg-line-strong);
            margin: 10px auto 0;
        }
    }

    .head {
        display: flex;
        align-items: center;
        gap: 12px;
        padding: 20px 20px 0;
    }

    .title {
        flex: 1;
        min-width: 0;
    }

    .name {
        font: 600 17px var(--wg-mono);
        overflow-wrap: anywhere;
    }

    .address {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .close {
        display: grid;
        place-items: center;
        width: 36px;
        height: 36px;
        flex: none;
        border-radius: 9px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }
    }

    .body {
        padding: 16px 20px 22px;
        display: flex;
        flex-direction: column;
        gap: 16px;
    }

    .meta {
        margin: 0;
        font-size: 14px;
        color: var(--wg-muted);
    }

    .primary {
        display: flex;
        align-items: center;
        gap: 12px;
        padding: 14px 16px;
        border-radius: 12px;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        text-decoration: none !important;
        transition: background-color 0.15s;

        &:hover {
            background: var(--wg-accent-strong);
            color: var(--wg-accent-ink);
        }

        .text {
            flex: 1;
            min-width: 0;
        }

        .t1 {
            display: block;
            font: 600 15px var(--wg-sans);
        }

        .t2 {
            display: block;
            font: 400 13px var(--wg-sans);
            opacity: 0.85;
        }
    }

    .client {
        display: flex;
        flex-direction: column;
        gap: 10px;
        min-width: 0;
    }

    .section-label {
        font: 600 11px var(--wg-sans);
        letter-spacing: 0.06em;
        text-transform: uppercase;
        color: var(--wg-muted);
    }

    .edit-link {
        align-self: flex-start;
        display: inline-flex;
        align-items: center;
        gap: 6px;
        font: 500 13px var(--wg-sans);
        color: var(--wg-muted);

        &:hover {
            color: var(--wg-text);
        }
    }

    @keyframes fade-in {
        from {
            opacity: 0;
        }
    }

    @keyframes rise {
        from {
            transform: translateY(12px);
            opacity: 0;
        }
    }
</style>
