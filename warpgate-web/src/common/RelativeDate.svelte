<script lang="ts">
    import { Tooltip } from '@sveltestrap/sveltestrap'
    import { timeAgo } from 'admin/lib/time'

    interface Props {
        date: Date
    }

    let { date }: Props = $props()
    let element = $state<HTMLElement>()
</script>

<time bind:this={element} datetime={date.toISOString()}>{timeAgo(date)}</time>

<Tooltip target={element} placement="top" delay="500">
    {date.toLocaleString()}
</Tooltip>
