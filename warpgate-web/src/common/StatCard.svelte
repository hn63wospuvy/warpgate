<script lang="ts">
    interface Props {
        value: string | number
        label: string
        color?: string
        class?: string
    }

    let { value, label, color, class: className = '' }: Props = $props()
</script>

<div class="stat-card {color ? `tone-${color}` : ''} {className}">
    <div class="stat-value">{value}</div>
    <div class="stat-label">{label}</div>
</div>

<style lang="scss">
    .stat-card {
        min-width: 140px;
        padding: 16px 18px;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        display: flex;
        flex-direction: column;
        gap: 6px;
    }

    .stat-value {
        font: 600 28px / 1 var(--wg-sans);
        letter-spacing: -0.02em;
        font-variant-numeric: tabular-nums;
    }

    .stat-label {
        font-size: 13px;
        color: var(--wg-muted);
    }

    .tone-danger .stat-value {
        color: var(--wg-danger);
    }

    .tone-warning .stat-value {
        color: var(--wg-warn);
    }

    .tone-success .stat-value {
        color: var(--wg-ok);
    }
</style>
