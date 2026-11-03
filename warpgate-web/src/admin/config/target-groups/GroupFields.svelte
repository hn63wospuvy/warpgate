<!-- Name / description / color fields shared by the create and edit pages -->
<script lang="ts">
    import { Check } from '@lucide/svelte'
    import { FormGroup } from '@sveltestrap/sveltestrap'
    import type { BootstrapThemeColor } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import GroupColorIcon from 'common/GroupColorIcon.svelte'
    import { VALID_CHOICES } from './common'

    interface Props {
        name: string
        description: string
        color: BootstrapThemeColor | ''
        disabled?: boolean
    }

    let {
        name = $bindable(),
        description = $bindable(),
        color = $bindable(),
        disabled = false,
    }: Props = $props()
</script>

<Section id="general" title="General">
    <FormGroup floating label="Name" class="mb-0">
        <input class="form-control" bind:value={name} required {disabled}>
    </FormGroup>

    <FormGroup floating label="Description" class="mb-0">
        <textarea
            class="form-control"
            bind:value={description}
            {disabled}
            rows="3"
        ></textarea>
    </FormGroup>
</Section>

<Section
    id="color"
    title="Color"
    description="Optional theme color for visual organization"
>
    <div class="color-picker">
        {#each VALID_CHOICES as value (value)}
            <button
                type="button"
                class="swatch"
                class:active={color === value}
                aria-pressed={color === value}
                {disabled}
                onclick={() => {
                    color = value
                }}
                title={value || 'None'}
            >
                <GroupColorIcon color={value} />
                <span>{value || 'None'}</span>
                {#if color === value}
                    <Check size={14} />
                {/if}
            </button>
        {/each}
    </div>
</Section>

<style lang="scss">
    .color-picker {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
    }

    .swatch {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        min-height: 34px;
        padding: 0 12px;
        border-radius: 999px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 500 13px var(--wg-sans);
        cursor: pointer;

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
        }

        &.active {
            border-color: var(--wg-accent);
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        &:disabled {
            opacity: 0.55;
            cursor: not-allowed;
        }

        &:focus-visible {
            outline: none;
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }
    }
</style>
