<script lang="ts">
    import { Moon, Sun } from '@lucide/svelte'
    import { currentThemeFile, setCurrentTheme } from 'theme'

    interface Props {
        /** Use the terminal's dark chrome instead of the page surface */
        dark?: boolean
    }

    const { dark = false }: Props = $props()

    function toggle() {
        setCurrentTheme($currentThemeFile === 'dark' ? 'light' : 'dark')
    }
</script>

<button
    type="button"
    class="theme-toggle"
    class:dark
    onclick={toggle}
    aria-label="Toggle theme"
    title="Toggle theme"
>
    {#if $currentThemeFile === 'dark'}
        <Sun size={16} />
    {:else}
        <Moon size={16} />
    {/if}
</button>

<style>
    .theme-toggle {
        display: grid;
        place-items: center;
        width: 38px;
        height: 38px;
        flex: none;
        border-radius: 9px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-muted);
        cursor: pointer;

        &:hover {
            color: var(--wg-text);
        }

        &.dark {
            border-color: rgba(255, 255, 255, 0.14);
            background: transparent;
            color: #9a9fa6;

            &:hover {
                color: #e9eaeb;
            }
        }
    }
</style>
