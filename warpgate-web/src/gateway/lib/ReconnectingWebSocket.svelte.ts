export enum SocketState {
    Connecting = 'Connecting',
    Connected = 'Connected',
    Disconnected = 'Disconnected',
    Error = 'Error',
}

/**
 * Result of asking the server whether the session behind the socket still exists.
 * `alive`: keep retrying; `gone`: the session ended; `auth`: the user must sign in
 * again (the caller has already redirected).
 */
export type SessionLiveness = 'alive' | 'gone' | 'auth'

export interface ReconnectingWebSocketOptions {
    url: string
    onOpen: () => void
    onMessage: (data: string | ArrayBuffer) => void
    /**
     * Called after a connection attempt fails. A browser can't see why a WebSocket
     * upgrade was refused, so this lets the caller ask the API whether to keep trying.
     */
    checkSession?: () => Promise<SessionLiveness>
}

/** Max delay between attempts while the page is visible */
const MAX_BACKOFF_MS = 10_000
/**
 * After the page was hidden this long, a socket that still claims to be open is
 * replaced: mobile browsers suspend background tabs and the old one is often dead
 * without having fired `close`.
 */
const STALE_AFTER_HIDDEN_MS = 5_000
/** Server close code: another connection (tab, device) took over the session */
const SUPERSEDED_CLOSE_CODE = 4000

/**
 * A WebSocket that reconnects on its own, built for phones: it keeps retrying while
 * the page is visible, pauses while it's in the background, reconnects immediately
 * when the user comes back or the network returns, and stops once the server says
 * the session is gone.
 */
export class ReconnectingWebSocket {
    state = $state(SocketState.Connecting)
    attempt = $state(0)
    /** The session was taken over by another tab; we stay off it until asked */
    superseded = $state(false)

    private socket: WebSocket | null = null
    private timer: ReturnType<typeof setTimeout> | null = null
    private closed = false
    private hiddenAt: number | null = null
    private readonly url: string
    private readonly onOpen: () => void
    private readonly onMessage: (data: string | ArrayBuffer) => void
    private readonly checkSession?: () => Promise<SessionLiveness>

    constructor(opts: ReconnectingWebSocketOptions) {
        this.url = opts.url
        this.onOpen = opts.onOpen
        this.onMessage = opts.onMessage
        this.checkSession = opts.checkSession
        document.addEventListener('visibilitychange', this.onVisibilityChange)
        window.addEventListener('online', this.onResume)
        window.addEventListener('pageshow', this.onResume)
    }

    connect(): void {
        if (this.closed) {
            return
        }
        this.cancelTimer()
        // Never leave a previous socket open behind us
        const previous = this.socket
        this.socket = null
        previous?.close()
        const socket = new WebSocket(this.url)
        this.socket = socket
        // Framebuffer frames arrive as binary; get them as ArrayBuffer, not Blob.
        socket.binaryType = 'arraybuffer'
        this.state = SocketState.Connecting

        // Events from a socket that has since been replaced are ignored
        socket.addEventListener('open', () => {
            if (this.socket !== socket) {
                return
            }
            this.attempt = 0
            this.state = SocketState.Connected
            this.onOpen()
        })

        socket.addEventListener('message', e => {
            if (this.socket === socket) {
                this.onMessage(e.data as string | ArrayBuffer)
            }
        })

        socket.addEventListener('error', () => {
            if (this.socket === socket) {
                this.state = SocketState.Error
            }
        })

        socket.addEventListener('close', e => {
            if (this.socket !== socket) {
                return
            }
            this.socket = null
            if (e.code === SUPERSEDED_CLOSE_CODE) {
                this.superseded = true
                this.state = SocketState.Disconnected
                return
            }
            if (this.closed) {
                this.state = SocketState.Disconnected
                return
            }
            this.scheduleReconnect()
        })
    }

    send(data: string): void {
        if (this.socket?.readyState === WebSocket.OPEN) {
            this.socket.send(data)
        }
    }

    /** Reconnect right away, e.g. from a "Reconnect" button */
    reconnectNow(): void {
        if (this.closed) {
            return
        }
        this.attempt = 0
        this.superseded = false
        this.connect()
    }

    close(): void {
        this.closed = true
        this.cancelTimer()
        document.removeEventListener(
            'visibilitychange',
            this.onVisibilityChange,
        )
        window.removeEventListener('online', this.onResume)
        window.removeEventListener('pageshow', this.onResume)
        this.socket?.close()
    }

    private async scheduleReconnect() {
        this.state = SocketState.Connecting
        if (this.attempt > 0 && this.checkSession) {
            // Repeated failures: find out whether there is anything to reconnect to
            const liveness = await this.checkSession().catch(
                () => 'alive' as const,
            )
            if (liveness !== 'alive') {
                this.closed = true
                this.state = SocketState.Disconnected
                return
            }
        }
        if (this.closed || this.socket) {
            return
        }
        if (document.visibilityState === 'hidden') {
            // Don't burn attempts in the background; onResume reconnects
            return
        }
        const delay = Math.min(1000 * 2 ** this.attempt, MAX_BACKOFF_MS)
        this.attempt++
        this.cancelTimer()
        this.timer = setTimeout(() => {
            this.timer = null
            this.connect()
        }, delay)
    }

    private readonly onVisibilityChange = () => {
        if (document.visibilityState === 'hidden') {
            this.hiddenAt = Date.now()
            this.cancelTimer()
            return
        }
        this.onResume()
    }

    private readonly onResume = () => {
        if (
            this.closed ||
            this.superseded ||
            document.visibilityState === 'hidden'
        ) {
            return
        }
        const hiddenFor = this.hiddenAt ? Date.now() - this.hiddenAt : 0
        this.hiddenAt = null
        const open = this.socket?.readyState === WebSocket.OPEN
        if (!open || hiddenFor > STALE_AFTER_HIDDEN_MS) {
            // The server lets the new socket take over the session from the old one
            this.attempt = 0
            this.connect()
        }
    }

    private cancelTimer() {
        if (this.timer !== null) {
            clearTimeout(this.timer)
            this.timer = null
        }
    }
}
