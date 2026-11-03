import { joinPath, type SftpClient, SftpError } from 'gateway/lib/sftp'

export type TransferStatus =
    | 'active'
    | 'done'
    | 'error'
    | 'cancelled'
    | 'conflict'

export interface Transfer {
    id: number
    name: string
    /** Destination directory */
    dir: string
    size: number
    loaded: number
    /** Bytes per second, smoothed */
    speed: number
    status: TransferStatus
    error: string | null
    file: File
    cancel: (() => void) | null
}

let nextId = 1

/** Upload queue of one web SSH session, shared by the files panel and the terminal drop zone */
export class TransferManager {
    transfers: Transfer[] = $state([])
    readonly activeCount = $derived(
        this.transfers.filter(x => x.status === 'active').length,
    )
    readonly hasFinished = $derived(
        this.transfers.some(x => x.status !== 'active'),
    )

    private listeners = new Set<(dir: string) => void>()

    constructor(private client: SftpClient) {}

    /** Called with the destination directory whenever an upload finishes */
    onUploaded(listener: (dir: string) => void): () => void {
        this.listeners.add(listener)
        return () => this.listeners.delete(listener)
    }

    upload(files: Iterable<File>, dir: string): void {
        for (const file of files) {
            const transfer: Transfer = {
                id: nextId++,
                name: file.name,
                dir,
                size: file.size,
                loaded: 0,
                speed: 0,
                status: 'active',
                error: null,
                file,
                cancel: null,
            }
            this.transfers.push(transfer)
            // Work on the reactive proxy, not the plain object
            const proxied = this.transfers.at(-1)
            if (proxied) {
                this.start(proxied, false)
            }
        }
    }

    /** Retries a conflicting upload, replacing the existing file */
    replace(id: number): void {
        const transfer = this.transfers.find(x => x.id === id)
        if (transfer && transfer.status === 'conflict') {
            this.start(transfer, true)
        }
    }

    /** Cancels an active transfer, or dismisses a finished one */
    dismiss(id: number): void {
        const transfer = this.transfers.find(x => x.id === id)
        if (!transfer) {
            return
        }
        if (transfer.status === 'active') {
            transfer.cancel?.()
            return
        }
        this.transfers = this.transfers.filter(x => x.id !== id)
    }

    clearFinished(): void {
        this.transfers = this.transfers.filter(x => x.status === 'active')
    }

    cancelAll(): void {
        for (const transfer of this.transfers) {
            if (transfer.status === 'active') {
                transfer.cancel?.()
            }
        }
    }

    private start(transfer: Transfer, overwrite: boolean): void {
        transfer.status = 'active'
        transfer.error = null
        transfer.loaded = 0
        transfer.speed = 0
        let lastTime = performance.now()
        let lastLoaded = 0
        let cancelled = false
        const handle = this.client.upload(
            joinPath(transfer.dir, transfer.name),
            transfer.file,
            {
                overwrite,
                onProgress: loaded => {
                    const now = performance.now()
                    const dt = (now - lastTime) / 1000
                    if (dt >= 0.25) {
                        const instant = (loaded - lastLoaded) / dt
                        transfer.speed = transfer.speed
                            ? transfer.speed * 0.6 + instant * 0.4
                            : instant
                        lastTime = now
                        lastLoaded = loaded
                    }
                    transfer.loaded = loaded
                },
            },
        )
        transfer.cancel = () => {
            cancelled = true
            handle.cancel()
        }
        handle.done.then(
            () => {
                transfer.loaded = transfer.size
                transfer.status = 'done'
                transfer.cancel = null
                for (const listener of this.listeners) {
                    listener(transfer.dir)
                }
            },
            (e: unknown) => {
                transfer.cancel = null
                if (cancelled) {
                    transfer.status = 'cancelled'
                } else if (e instanceof SftpError && e.status === 409) {
                    transfer.status = 'conflict'
                    transfer.error = 'A file with this name already exists'
                } else {
                    transfer.status = 'error'
                    transfer.error = e instanceof Error ? e.message : String(e)
                }
            },
        )
    }
}
