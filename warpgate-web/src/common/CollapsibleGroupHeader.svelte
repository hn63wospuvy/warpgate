<script lang="ts">
    import { ChevronDown } from '@lucide/svelte'
    import GroupColorIcon from './GroupColorIcon.svelte'
    import type { ResolvedGroup } from './groups'
    import type { GroupState } from './ItemList.svelte'

    interface Props {
        group: ResolvedGroup
        state: GroupState
    }

    const { group, state }: Props = $props()
</script>

{#snippet label()}
    <GroupColorIcon color={group.color} collapsed={state.collapsed} />
    <span class="name">{group.name}</span>
{/snippet}

{#if state.collapsible}
    <button
        type="button"
        class="group-header"
        aria-expanded={!state.collapsed}
        onclick={state.toggle}
    >
        {@render label()}
        {#if !state.collapsed}
            <span class="toggle" aria-hidden="true">
                <ChevronDown size={14} />
            </span>
        {/if}
    </button>
{:else}
    <div class="group-header">{@render label()}</div>
{/if}

<style lang="scss">
    .group-header {
        display: flex;
        align-items: center;
        gap: 8px;
        width: 100%;
        padding: 9px 18px;
        border: 0;
        border-bottom: 1px solid var(--wg-line);
        background: var(--wg-surface2);
        color: var(--wg-text);
        text-align: left;
        font: 600 12px var(--wg-sans);
        letter-spacing: 0.04em;
        text-transform: uppercase;
    }

    button.group-header {
        cursor: pointer;

        &:hover .toggle {
            opacity: 1;
        }

        &:focus-visible {
            outline: none;
            box-shadow: inset 0 0 0 2px var(--wg-accent);
        }
    }

    .name {
        flex: 1;
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .toggle {
        display: grid;
        place-items: center;
        color: var(--wg-muted);
        opacity: 0.6;
    }
</style>
