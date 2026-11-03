<script lang="ts">
    import { LogOut, Moon, Search } from '@lucide/svelte'
    import { kindIcon, type LucideIcon } from 'common/ui/kinds'
    import { api, type TargetSnapshot } from 'gateway/lib/api'
    import { serverInfo } from 'gateway/lib/store'
    import { currentThemeFile, setCurrentTheme } from 'theme'
    import { buildNav, navHref } from './nav'
    import { logout } from './session'

    interface Props {
        open: boolean
    }

    let { open = $bindable() }: Props = $props()

    interface Row {
        key: string
        label: string
        group: string
        icon: LucideIcon
        run: () => void
    }

    let query = $state('')
    let selected = $state(0)
    let targets: TargetSnapshot[] = $state([])
    let input: HTMLInputElement | undefined = $state()

    $effect(() => {
        if (open) {
            query = ''
            selected = 0
            queueMicrotask(() => input?.focus())
            api.getTargets({}).then(
                t => (targets = t),
                () => (targets = []),
            )
        }
    })

    function go(href: string) {
        open = false
        location.href = href
    }

    const rows: Row[] = $derived.by(() => {
        const all: Row[] = [
            ...targets.map(t => ({
                key: `t:${t.id}`,
                label: t.name,
                group: 'Target',
                icon: kindIcon(t.kind),
                run: () =>
                    go(`/@warpgate#/?target=${encodeURIComponent(t.name)}`),
            })),
            ...buildNav($serverInfo).map(n => ({
                key: `n:${n.id}`,
                label: n.label,
                group: 'Page',
                icon: n.icon,
                run: () => go(navHref(n)),
            })),
            {
                key: 'a:theme',
                label: 'Toggle theme',
                group: 'Action',
                icon: Moon,
                run: () => {
                    open = false
                    setCurrentTheme(
                        $currentThemeFile === 'dark' ? 'light' : 'dark',
                    )
                },
            },
            {
                key: 'a:logout',
                label: 'Sign out',
                group: 'Action',
                icon: LogOut,
                run: () => {
                    open = false
                    logout()
                },
            },
        ]
        const q = query.trim().toLowerCase()
        const filtered = q
            ? all.filter(r => `${r.label} ${r.group}`.toLowerCase().includes(q))
            : all.slice(0, 8)
        return filtered.slice(0, 12)
    })

    $effect(() => {
        // keep the highlight inside the list as it shrinks
        if (selected >= rows.length) {
            selected = Math.max(0, rows.length - 1)
        }
    })

    function onKeydown(e: KeyboardEvent) {
        if (e.key === 'Escape') {
            open = false
        } else if (e.key === 'ArrowDown') {
            e.preventDefault()
            selected = Math.min(rows.length - 1, selected + 1)
        } else if (e.key === 'ArrowUp') {
            e.preventDefault()
            selected = Math.max(0, selected - 1)
        } else if (e.key === 'Enter') {
            rows[selected]?.run()
        }
    }
</script>

{#if open}
    <!-- biome-ignore lint/a11y/noStaticElementInteractions: backdrop click closes the overlay; Esc is handled too -->
    <div class="backdrop" onclick={() => (open = false)} role="presentation">
        <div
            class="palette"
            role="dialog"
            aria-modal="true"
            aria-label="Command palette"
            tabindex="-1"
            onclick={e => e.stopPropagation()}
            onkeydown={e => e.stopPropagation()}
        >
            <div class="search">
                <Search size={17} />
                <input
                    bind:this={input}
                    bind:value={query}
                    onkeydown={onKeydown}
                    placeholder="Search targets, users, settings…"
                    aria-label="Search"
                >
                <kbd>esc</kbd>
            </div>
            <div class="rows" role="listbox">
                {#each rows as row, i (row.key)}
                    {@const Icon = row.icon}
                    <button
                        type="button"
                        class="row"
                        class:active={i === selected}
                        role="option"
                        aria-selected={i === selected}
                        onmouseenter={() => (selected = i)}
                        onclick={row.run}
                    >
                        <Icon size={16} />
                        <span class="label">{row.label}</span>
                        <span class="group">{row.group}</span>
                    </button>
                {/each}
                {#if !rows.length}
                    <div class="empty">Nothing found.</div>
                {/if}
            </div>
        </div>
    </div>
{/if}

<style>
    .backdrop {
        position: fixed;
        inset: 0;
        z-index: 1500;
        background: var(--wg-backdrop);
        display: flex;
        justify-content: center;
        align-items: flex-start;
        padding: 12vh 16px 16px;
    }

    .palette {
        width: 100%;
        max-width: 560px;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-xl);
        box-shadow: var(--wg-shadow);
        overflow: hidden;
    }

    .search {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 0 16px;
        height: 54px;
        border-bottom: 1px solid var(--wg-line);
        color: var(--wg-muted);

        input {
            flex: 1;
            min-width: 0;
            border: 0;
            outline: none;
            background: transparent;
            font: 400 16px var(--wg-sans);
            color: var(--wg-text);
        }
    }

    kbd {
        font: 500 11px var(--wg-mono);
        padding: 2px 6px;
        border: 1px solid var(--wg-line-strong);
        border-radius: 5px;
        background: transparent;
        color: var(--wg-muted);
    }

    .rows {
        max-height: min(420px, 60vh);
        overflow: auto;
        padding: 6px;
    }

    .row {
        display: flex;
        align-items: center;
        gap: 12px;
        width: 100%;
        padding: 10px 12px;
        border: 0;
        border-radius: 9px;
        background: transparent;
        color: var(--wg-text);
        font: 500 14px var(--wg-sans);
        text-align: left;
        cursor: pointer;

        &.active {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        .label {
            flex: 1;
            min-width: 0;
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }

        .group {
            font: 400 12px var(--wg-mono);
            color: var(--wg-muted);
        }
    }

    .empty {
        padding: 28px;
        text-align: center;
        color: var(--wg-muted);
    }
</style>
