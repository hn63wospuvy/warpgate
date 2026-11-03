<script lang="ts">
    import { Plus, X } from '@lucide/svelte'

    type Headers = Record<string, string>

    interface Props {
        value: Headers
    }

    interface HeaderRow {
        id: number
        name: string
        value: string
    }

    let { value = $bindable() }: Props = $props()

    let nextHeaderId = 1
    let headerRows: HeaderRow[] = $state([])
    let lastSerializedValue = $state('')

    function serializeHeaders(headers: Headers): string {
        return JSON.stringify(Object.entries(headers).sort())
    }

    function syncRowsFromValue() {
        const serializedValue = serializeHeaders(value)
        if (serializedValue === lastSerializedValue) {
            return
        }

        lastSerializedValue = serializedValue
        headerRows = Object.entries(value).map(([name, headerValue]) => ({
            id: nextHeaderId++,
            name,
            value: headerValue,
        }))
    }

    function syncValueFromRows() {
        const headers = Object.fromEntries(
            headerRows
                .map(({ name, value }) => [name.trim(), value] as const)
                .filter(([name]) => name.length > 0),
        )

        const serializedValue = serializeHeaders(headers)
        if (serializedValue === lastSerializedValue) {
            return
        }

        lastSerializedValue = serializedValue
        value = headers
    }

    function addHeaderRow() {
        headerRows = [
            ...headerRows,
            { id: nextHeaderId++, name: '', value: '' },
        ]
        syncValueFromRows()
    }

    function removeHeaderRow(id: number) {
        headerRows = headerRows.filter(header => header.id !== id)
        syncValueFromRows()
    }

    $effect(() => {
        syncRowsFromValue()
    })
</script>

<div class="hint">
    Headers are added to all requests forwarded to the target.
    <a
        href="https://warpgate.null.page/targets/http/#built-in-headers"
        target="_blank"
        rel="noopener noreferrer"
    >
        Some headers
    </a>
    are automatically set by Warpgate.
</div>

<div class="headers">
    {#each headerRows as header (header.id)}
        <div class="header-row">
            <input
                class="form-control mono"
                type="text"
                placeholder="Header name"
                aria-label="Header name"
                bind:value={header.name}
                oninput={syncValueFromRows}
            >
            <input
                class="form-control mono"
                type="text"
                placeholder="Header value"
                aria-label="Header value"
                bind:value={header.value}
                oninput={syncValueFromRows}
            >
            <button
                type="button"
                class="btn btn-ghost btn-icon"
                onclick={() => removeHeaderRow(header.id)}
                title="Remove"
                aria-label="Remove header"
            >
                <X size={16} />
            </button>
        </div>
    {/each}

    <button
        type="button"
        class="btn btn-secondary btn-sm add"
        onclick={addHeaderRow}
    >
        <Plus size={14} />
        Add custom header
    </button>
</div>

<style lang="scss">
    .hint {
        font-size: 14px;
        color: var(--wg-muted);
    }

    .headers {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }

    .header-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px;

        input {
            flex: 1 1 160px;
            min-width: 0;
        }

        .btn {
            flex: none;
        }
    }

    .add {
        align-self: flex-start;
    }
</style>
