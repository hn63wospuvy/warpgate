<script lang="ts">
    import { initials } from 'common/shell/session'

    interface Props {
        name: string
        size?: number
        accent?: boolean
    }

    const { name, size = 36, accent = false }: Props = $props()
</script>

<div
    class="avatar"
    class:accent
    style="width: {size}px; height: {size}px; font-size: {Math.round(
        size * 0.36,
    )}px"
    aria-hidden="true"
>
    {initials(name || '?')}
</div>

<style lang="scss">
    .avatar {
        border-radius: 99px;
        background: var(--wg-surface2);
        color: var(--wg-text);
        display: grid;
        place-items: center;
        font-family: var(--wg-sans);
        font-weight: 600;
        flex: none;

        &.accent {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }
    }
</style>
