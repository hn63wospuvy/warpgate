<script lang="ts">
    import type { Recording } from 'admin/lib/api'
    import { onMount } from 'svelte'
    import { firstBy } from 'thenby'

    interface Props {
        recording: Recording
    }

    let { recording }: Props = $props()

    // Parsed from the raw NDJSON recording (served like every other recording).
    // The stored bodies are JSON payloads: the request base64-encoded, the
    // response a raw byte array; both are decoded here for display.
    interface KubernetesItem {
        timestamp: Date
        requestMethod: string
        requestPath: string
        responseStatus?: number
        requestBody: { kind?: string } | null
        responseBody: {
            kind?: string
            columnDefinitions?: { name: string }[]
            items?: {
                metadata: {
                    name: string
                    namespace: string
                }
            }[]
            rows?: { cells: unknown[] }[]
        } | null
    }

    let items: KubernetesItem[] = $state([])
    let loaded = $state(false)

    function decodeJson<T>(bytes: Uint8Array): T | null {
        try {
            return JSON.parse(new TextDecoder().decode(bytes))
        } catch {
            return null
        }
    }

    onMount(async () => {
        const url = `/@warpgate/admin/api/recordings/${recording.id}/data`
        const text = await fetch(url).then(r => r.text())
        const parsed: KubernetesItem[] = []
        for (const line of text.split('\n')) {
            if (!line.trim()) {
                continue
            }
            const raw = JSON.parse(line)
            const requestBytes = Uint8Array.from(atob(raw.request_body), c =>
                c.charCodeAt(0),
            )
            const responseBytes = raw.response_body
                ? Uint8Array.from(raw.response_body)
                : new Uint8Array()
            parsed.push({
                timestamp: new Date(raw.timestamp),
                requestMethod: raw.request_method,
                requestPath: raw.request_path,
                responseStatus: raw.response_status ?? undefined,
                requestBody: decodeJson(requestBytes),
                responseBody: decodeJson(responseBytes),
            })
        }
        items = parsed
        loaded = true
    })

    const sortedItems = $derived(
        items
            .slice()
            .sort(firstBy(x => x.timestamp))
            .reverse(),
    )

    function isSuccessStatus(status: number) {
        return status >= 200 && status < 300
    }
</script>

<div class="k8s-list wg-surface">
    {#if loaded && !sortedItems.length}
        <div class="empty">No API requests were recorded.</div>
    {/if}
    {#each sortedItems as item (item)}
        <div class="item">
            <div class="request">
                {#if item.responseStatus}
                    <span
                        class="tag"
                        class:ok={isSuccessStatus(item.responseStatus)}
                        class:bad={!isSuccessStatus(item.responseStatus)}
                    >
                        {item.responseStatus}
                    </span>
                {/if}
                <span
                    class="tag method"
                    class:ok={item.requestMethod === 'GET'}
                    class:warn={item.requestMethod !== 'GET'}
                >
                    {item.requestMethod}
                </span>
                <code class="path">{item.requestPath}</code>
                <time class="when">{item.timestamp.toLocaleString()}</time>
            </div>

            {#if item.requestBody || item.responseBody}
                <div class="contents">
                    {#if item.requestBody}
                        <details>
                            <summary>
                                Request body ({item.requestBody.kind})
                            </summary>
                            <pre
                            >{JSON.stringify(item.requestBody, undefined, 2)}</pre>
                        </details>
                    {/if}

                    {#if item.responseBody}
                        <details>
                            <summary>
                                Response body ({item.responseBody.kind})
                            </summary>
                            {#if item.responseBody.kind === 'Table'}
                                <div class="table-scroll">
                                    <table class="table table-sm">
                                        <thead>
                                            <tr>
                                                {#each item.responseBody
                                                    .columnDefinitions as colDef (colDef)}
                                                    <th>{colDef.name}</th>
                                                {/each}
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {#each item.responseBody
                                                .rows as row (row)}
                                                <tr>
                                                    {#each row.cells as cell}
                                                        <td>{cell}</td>
                                                    {/each}
                                                </tr>
                                            {/each}
                                        </tbody>
                                    </table>
                                </div>
                            {:else if item.responseBody.kind?.endsWith('List')}
                                {#if item.responseBody.items?.length === 0}
                                    <div class="text-muted no-items">
                                        No items
                                    </div>
                                {:else}
                                    <div class="table-scroll">
                                        <table class="table table-sm">
                                            <thead>
                                                <tr>
                                                    <th>Name</th>
                                                    <th>Namespace</th>
                                                    <th></th>
                                                </tr>
                                            </thead>
                                            <tbody>
                                                {#each item.responseBody
                                                    .items as row (row)}
                                                    <tr>
                                                        <td>
                                                            {row.metadata.name}
                                                        </td>
                                                        <td>
                                                            {row.metadata
                                                                .namespace}
                                                        </td>
                                                        <td>
                                                            <details>
                                                                <summary>
                                                                    Full entry
                                                                </summary>
                                                                <pre
                                                                >{JSON.stringify(row, undefined, 2)}</pre>
                                                            </details>
                                                        </td>
                                                    </tr>
                                                {/each}
                                            </tbody>
                                        </table>
                                    </div>
                                {/if}
                            {:else}
                                <pre
                                >{JSON.stringify(item.responseBody, undefined, 2)}</pre>
                            {/if}
                        </details>
                    {/if}
                </div>
            {/if}
        </div>
    {/each}
</div>

<style lang="scss">
    .k8s-list {
        overflow: hidden;
    }

    .empty {
        padding: 32px;
        text-align: center;
        color: var(--wg-muted);
    }

    .item {
        padding: 12px 18px;
        border-bottom: 1px solid var(--wg-line);

        &:last-child {
            border-bottom: 0;
        }
    }

    .request {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 10px;
    }

    .tag {
        font: 600 11px var(--wg-mono);
        padding: 2px 7px;
        border-radius: 5px;
        flex: none;
        color: var(--wg-muted);
        background: var(--wg-surface2);

        &.ok {
            color: var(--wg-accent-strong);
            background: var(--wg-accent-soft);
        }

        &.warn {
            color: var(--wg-warn);
            background: var(--wg-warn-soft);
        }

        &.bad {
            color: var(--wg-danger);
            background: var(--wg-danger-soft);
        }
    }

    .path {
        background: none;
        padding: 0;
        font: 500 13px var(--wg-mono);
        overflow-wrap: anywhere;
        min-width: 0;
        flex: 1 1 200px;
    }

    .when {
        margin-left: auto;
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
    }

    .contents {
        margin-top: 8px;
        display: flex;
        flex-direction: column;
        gap: 6px;
    }

    summary {
        font-size: 13px;
        color: var(--wg-muted);
        cursor: pointer;
    }

    pre {
        margin: 8px 0 0;
        padding: 12px 14px;
        max-height: 420px;
        overflow: auto;
        background: var(--wg-surface2);
        border-radius: var(--wg-radius);
        font: 400 12px / 1.5 var(--wg-mono);
    }

    .table-scroll {
        overflow-x: auto;
        margin-top: 8px;
    }

    .table {
        font-size: 13px;
        margin: 0;
    }

    .no-items {
        padding: 8px 0;
        font-size: 13px;
    }
</style>
