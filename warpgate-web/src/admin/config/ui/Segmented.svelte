<script lang="ts" generics="T extends string | number | boolean | undefined">
    import type { LucideIcon } from 'common/ui/kinds'

    interface Option {
        value: T
        label: string
        icon?: LucideIcon
        count?: number
        disabled?: boolean
    }

    interface Props {
        options: Option[]
        value: T
        onchange?: (value: T) => void
        size?: 'sm' | 'md'
        /** Stretch the options to fill the available width */
        block?: boolean
        class?: string
        ariaLabel?: string
        disabled?: boolean
    }

    let {
        options,
        value = $bindable(),
        onchange,
        size = 'md',
        block = false,
        class: className = '',
        ariaLabel,
        disabled = false,
    }: Props = $props()
</script>

<fieldset
    class="segmented {size} {className}"
    class:block
    aria-label={ariaLabel}
>
    {#each options as option (option.value)}
        <button
            type="button"
            aria-pressed={value === option.value}
            class:active={value === option.value}
            disabled={disabled || option.disabled}
            onclick={() => {
                value = option.value
                onchange?.(option.value)
            }}
        >
            {#if option.icon}
                <option.icon size={14} />
            {/if}
            {option.label}
            {#if option.count !== undefined}
                <span class="count">{option.count}</span>
            {/if}
        </button>
    {/each}
</fieldset>

<style lang="scss">
    .segmented {
        margin: 0;
        border: 0;
        min-width: 0;
        display: inline-flex;
        flex-wrap: wrap;
        gap: 4px;
        padding: 4px;
        background: var(--wg-surface2);
        border-radius: 11px;
        align-self: flex-start;
        max-width: 100%;

        &.block {
            display: flex;
            align-self: stretch;

            button {
                flex: 1;
            }
        }
    }

    button {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        gap: 6px;
        height: 34px;
        padding: 0 14px;
        border-radius: 8px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        font: 500 13px var(--wg-sans);
        cursor: pointer;
        white-space: nowrap;

        &:hover:not(:disabled):not(.active) {
            color: var(--wg-text);
        }

        &.active {
            background: var(--wg-surface);
            color: var(--wg-text);
            box-shadow:
                0 1px 2px rgba(0, 0, 0, 0.08),
                0 0 0 1px var(--wg-line);
        }

        &:disabled {
            opacity: 0.5;
            cursor: not-allowed;
        }

        &:focus-visible {
            outline: none;
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }
    }

    .sm button {
        height: 28px;
        padding: 0 10px;
        border-radius: 7px;
        font-size: 12px;
    }

    .count {
        font: 500 11px var(--wg-mono);
        opacity: 0.6;
    }
</style>
