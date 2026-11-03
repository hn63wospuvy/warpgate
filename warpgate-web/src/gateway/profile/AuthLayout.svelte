<script lang="ts">
    import { logoUrl } from 'common/helpers'
    import ThemeToggle from 'common/shell/ThemeToggle.svelte'
    import { serverInfo } from 'gateway/lib/store'
    import type { Snippet } from 'svelte'

    interface Props {
        /** Wider card for content that needs it, e.g. QR enrollment */
        wide?: boolean
        children: Snippet
    }

    const { wide = false, children }: Props = $props()
</script>

<div class="auth-page">
    <div class="column" class:wide>
        <div class="brand-row">
            {#if $serverInfo?.logoEtag}
                <img
                    class="custom-logo"
                    src={logoUrl($serverInfo.logoEtag)}
                    alt="Logo"
                >
            {:else}
                <div class="brand-tile" aria-hidden="true">W</div>
                <div class="brand-name">Warpgate</div>
            {/if}
            <div class="spacer"></div>
            <ThemeToggle />
        </div>
        <div class="auth-card">
            {@render children()}
        </div>
        <div class="host">{location.host}</div>
    </div>
</div>

<style lang="scss">
    .auth-page {
        flex: 1;
        min-height: 100vh;
        display: grid;
        place-items: center;
        padding: 24px 18px;
        background: radial-gradient(
            1200px 500px at 50% -10%,
            var(--wg-accent-soft),
            transparent 70%
        );
    }

    .column {
        width: 100%;
        max-width: 400px;
        display: flex;
        flex-direction: column;
        gap: 20px;

        &.wide {
            max-width: 520px;
        }
    }

    .brand-row {
        display: flex;
        align-items: center;
        gap: 10px;
    }

    .brand-tile {
        width: 34px;
        height: 34px;
        border-radius: 10px;
        background: var(--wg-text);
        color: var(--wg-bg);
        display: grid;
        place-items: center;
        font: 600 16px var(--wg-mono);
        flex: none;
    }

    .brand-name {
        font: 600 18px var(--wg-sans);
        letter-spacing: -0.01em;
    }

    .custom-logo {
        display: block;
        height: 34px;
        width: auto;
        max-width: 220px;
        object-fit: contain;
        object-position: left center;
    }

    .spacer {
        flex: 1;
    }

    .auth-card {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-xl);
        padding: 28px;
        box-shadow: var(--wg-shadow);
        display: flex;
        flex-direction: column;
        gap: 18px;
        min-width: 0;

        @media (max-width: 420px) {
            padding: 22px 18px;
        }

        // Shared typography for the pages rendered inside the card
        :global(.auth-title) {
            display: flex;
            flex-direction: column;
            gap: 6px;

            :global(h1) {
                margin: 0;
                font: 600 24px / 1.2 var(--wg-sans);
                letter-spacing: -0.015em;
            }

            :global(p) {
                margin: 0;
                color: var(--wg-muted);
                font-size: 14px;
                line-height: 1.5;
                text-wrap: pretty;
            }
        }

        :global(.auth-icon) {
            width: 44px;
            height: 44px;
            border-radius: 12px;
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
            display: grid;
            place-items: center;
        }

        :global(.auth-field) {
            display: flex;
            flex-direction: column;
            gap: 6px;
            font: 500 13px var(--wg-sans);
            margin: 0;
        }

        :global(.auth-input) {
            height: 42px;
            padding: 0 12px;
            border-radius: 9px;
            font-size: 15px;
        }

        :global(.auth-submit) {
            height: 44px;
            border-radius: 10px;
            font: 600 15px var(--wg-sans);
            width: 100%;
        }

        :global(.auth-secondary) {
            height: 42px;
            border-radius: 10px;
            font: 500 14px var(--wg-sans);
            width: 100%;
            gap: 10px;
        }

        :global(.auth-link) {
            background: none;
            border: 0;
            padding: 0;
            color: var(--wg-muted);
            font: 500 13px var(--wg-sans);
            cursor: pointer;
            display: flex;
            align-items: center;
            gap: 6px;
            justify-content: center;

            &:hover {
                color: var(--wg-text);
            }
        }

        :global(.alert) {
            margin: 0;
        }
    }

    .host {
        text-align: center;
        color: var(--wg-muted);
        font: 400 12px var(--wg-mono);
    }
</style>
