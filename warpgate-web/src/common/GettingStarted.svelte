<script lang="ts">
    import { Circle, CircleCheck, ExternalLink, X } from '@lucide/svelte'
    import { api, type SetupState } from 'gateway/lib/api'
    import { reloadServerInfo } from 'gateway/lib/store'

    interface Props {
        setupState: SetupState
    }

    const { setupState }: Props = $props()

    async function dismiss() {
        await api.dismissTutorial()
        await reloadServerInfo()
    }
</script>

<section class="getting-started">
    <div class="head">
        <div class="title">
            <h2>Getting started</h2>
            <p>A few steps to make Warpgate useful for your team.</p>
        </div>
        <button type="button" class="btn btn-ghost btn-sm" onclick={dismiss}>
            <X size={14} />
            Dismiss
        </button>
    </div>

    <a
        class="step"
        href="https://warpgate.null.page/docs/?utm_source=app&utm_content=getting-started"
        target="_blank"
        rel="noopener"
    >
        <span class="check"><Circle size={18} /></span>
        <span class="text">
            <span class="t1">Check out the documentation</span>
        </span>
        <ExternalLink size={16} class="trailing" />
    </a>

    <a class="step" href="/@warpgate/admin#/config/targets/create">
        <span class="check" class:done={setupState.hasTargets}>
            {#if setupState.hasTargets}
                <CircleCheck size={18} />
            {:else}
                <Circle size={18} />
            {/if}
        </span>
        <span class="text">
            <span class="t1">Add a target</span>
            <span class="t2">
                Targets are the servers and services that your users will
                connect to through Warpgate
            </span>
        </span>
    </a>

    <a class="step" href="/@warpgate/admin#/config/users/create">
        <span class="check" class:done={setupState.hasUsers}>
            {#if setupState.hasUsers}
                <CircleCheck size={18} />
            {:else}
                <Circle size={18} />
            {/if}
        </span>
        <span class="text">
            <span class="t1">Add a non-admin user</span>
            <span class="t2">
                Create separate non-admin user accounts for your users
            </span>
        </span>
    </a>
</section>

<style lang="scss">
    .getting-started {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        overflow: hidden;
        margin-bottom: 24px;
    }

    .head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 12px;
        padding: 18px 20px;
    }

    .title {
        flex: 1 1 220px;

        h2 {
            margin: 0;
            font: 600 15px var(--wg-sans);
        }

        p {
            margin: 0;
            font-size: 13px;
            color: var(--wg-muted);
        }
    }

    .step {
        display: flex;
        align-items: center;
        gap: 14px;
        padding: 14px 20px;
        border-top: 1px solid var(--wg-line);
        color: var(--wg-text);
        text-decoration: none !important;

        &:hover {
            background: var(--wg-surface2);
        }

        :global(.trailing) {
            color: var(--wg-muted);
            flex: none;
        }
    }

    .check {
        color: var(--wg-muted);
        display: grid;
        flex: none;

        &.done {
            color: var(--wg-ok);
        }
    }

    .text {
        flex: 1;
        min-width: 0;
    }

    .t1 {
        display: block;
        font: 600 14px var(--wg-sans);
    }

    .t2 {
        display: block;
        font-size: 13px;
        color: var(--wg-muted);
    }
</style>
