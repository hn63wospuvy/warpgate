<script lang="ts">
    import { Input } from '@sveltestrap/sveltestrap'
    import { type Tls, TlsMode } from 'admin/lib/api'
    import { uuid } from 'common/helpers'

    interface Props {
        value: Tls
        class?: string
    }

    let { value = $bindable(), class: className = '' }: Props = $props()

    const id = uuid()
</script>

<div class="tls-config {className}">
    <div class="field">
        <label for="tls-mode-{id}">TLS mode</label>
        <select id="tls-mode-{id}" bind:value={value.mode} class="form-select">
            <option value={TlsMode.Required}>Required</option>
            <option value={TlsMode.Preferred}>Preferred</option>
            <option value={TlsMode.Disabled}>Disabled</option>
        </select>
    </div>
    {#if value.mode !== TlsMode.Disabled}
        <div class="switch">
            <Input
                id="tls-verify-{id}"
                type="switch"
                label="Verify certificate"
                bind:checked={value.verify}
            />
        </div>
    {/if}
</div>

<style lang="scss">
    .tls-config {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-end;
        gap: 12px 20px;
        margin-bottom: 1rem;
    }

    .field {
        flex: 1 1 200px;
        display: flex;
        flex-direction: column;
        gap: 6px;
        min-width: 0;

        label {
            font: 500 13px var(--wg-sans);
            color: var(--wg-text);
        }

        select {
            height: 40px;
        }
    }

    .switch {
        flex: 0 1 auto;
        min-height: 40px;
        display: flex;
        align-items: center;

        :global(.form-check) {
            margin-bottom: 0;
        }
    }
</style>
