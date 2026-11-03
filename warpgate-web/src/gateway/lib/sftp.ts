// Typed client for the SFTP endpoints of a web SSH session. The generated
// OpenAPI client does not have them yet, and the upload/download endpoints are
// raw streaming handlers anyway, so this is a small hand-written wrapper.

const API_BASE = '/@warpgate/api'

export type SftpEntryKind = 'file' | 'dir' | 'symlink' | 'other'

export interface SftpEntry {
    name: string
    kind: SftpEntryKind
    size: number
    modified: string | null
    permissions: number | null
}

export interface SftpListing {
    /** Canonical absolute path */
    path: string
    entries: SftpEntry[]
}

export class SftpError extends Error {
    constructor(
        readonly status: number,
        message: string,
    ) {
        super(message)
        this.name = 'SftpError'
    }
}

async function errorFromResponse(response: Response): Promise<SftpError> {
    let text = ''
    try {
        text = await response.text()
    } catch {
        // ignore
    }
    return new SftpError(response.status, messageFromBody(text, response))
}

function messageFromBody(
    text: string,
    response: { status: number; statusText: string },
): string {
    if (text) {
        try {
            const parsed = JSON.parse(text)
            if (parsed && typeof parsed.message === 'string') {
                return parsed.message
            }
        } catch {
            // plain text body
        }
        return text
    }
    return `${response.status} ${response.statusText || 'Request failed'}`
}

export function joinPath(dir: string, name: string): string {
    if (name.startsWith('/')) {
        return name
    }
    return dir.endsWith('/') ? `${dir}${name}` : `${dir}/${name}`
}

export function parentPath(path: string): string {
    const trimmed = path.replace(/\/+$/, '')
    const idx = trimmed.lastIndexOf('/')
    if (idx <= 0) {
        return '/'
    }
    return trimmed.slice(0, idx)
}

export function baseName(path: string): string {
    const trimmed = path.replace(/\/+$/, '')
    return trimmed.slice(trimmed.lastIndexOf('/') + 1) || '/'
}

export interface UploadHandle {
    /** Resolves on success, rejects with SftpError (status 0 for network errors / abort) */
    done: Promise<void>
    cancel: () => void
}

export interface UploadOptions {
    overwrite?: boolean
    onProgress?: (loaded: number, total: number) => void
}

/**
 * How long the hidden frame of a zip download is kept. Removing it before the
 * response headers arrive would cancel the download; once the browser has
 * taken the download over, the frame no longer matters.
 */
const ZIP_FRAME_LIFETIME = 10 * 60 * 1000
let zipFrameCounter = 0

export class SftpClient {
    constructor(readonly sessionId: string) {}

    private url(op: string, query?: Record<string, string>): string {
        const qs = query ? `?${new URLSearchParams(query)}` : ''
        return `${API_BASE}/web-ssh/sessions/${encodeURIComponent(this.sessionId)}/sftp/${op}${qs}`
    }

    private async request<T>(
        method: 'GET' | 'POST',
        op: string,
        options: { query?: Record<string, string>; body?: unknown } = {},
    ): Promise<T> {
        const response = await fetch(this.url(op, options.query), {
            method,
            credentials: 'same-origin',
            headers:
                options.body !== undefined
                    ? {
                          'Content-Type': 'application/json',
                          Accept: 'application/json',
                      }
                    : { Accept: 'application/json' },
            body:
                options.body !== undefined
                    ? JSON.stringify(options.body)
                    : undefined,
        })
        if (!response.ok) {
            throw await errorFromResponse(response)
        }
        const text = await response.text()
        return (text ? JSON.parse(text) : undefined) as T
    }

    /** Lists a directory; an empty path lists the home directory */
    list(path = ''): Promise<SftpListing> {
        return this.request('GET', 'list', { query: { path } })
    }

    stat(path: string): Promise<SftpEntry> {
        return this.request('GET', 'stat', { query: { path } })
    }

    async mkdir(path: string): Promise<void> {
        await this.request('POST', 'mkdir', { body: { path } })
    }

    async rename(from: string, to: string): Promise<void> {
        await this.request('POST', 'rename', { body: { from, to } })
    }

    /** Directories are removed recursively */
    async delete(paths: string[]): Promise<void> {
        await this.request('POST', 'delete', { body: { paths } })
    }

    downloadUrl(path: string, inline = false): string {
        return this.url('download', { path, inline: inline ? '1' : '0' })
    }

    /**
     * Starts a browser-managed download (Content-Disposition: attachment).
     * Nothing is buffered in JS, so this works for files of any size.
     */
    download(path: string): void {
        const link = document.createElement('a')
        link.href = this.downloadUrl(path)
        link.download = baseName(path)
        link.rel = 'noopener'
        link.style.display = 'none'
        document.body.appendChild(link)
        link.click()
        setTimeout(() => link.remove(), 1000)
    }

    /**
     * Downloads files and folders as one zip archive, built on the fly by the
     * server and streamed by the browser straight to disk.
     *
     * The paths are POSTed as a form (so large selections don't hit URL length
     * limits) into a hidden frame: a download leaves the page alone, while an
     * error response is rendered in the frame, from where its message is passed
     * to `onError`.
     */
    downloadZip(
        paths: string[],
        onError: (message: string) => void,
        name?: string,
    ): void {
        zipFrameCounter += 1
        const frameName = `wg-sftp-zip-${zipFrameCounter}`
        const frame = document.createElement('iframe')
        frame.name = frameName
        frame.title = 'Download'
        frame.tabIndex = -1
        frame.setAttribute('aria-hidden', 'true')
        frame.style.display = 'none'
        document.body.appendChild(frame)

        // Downloads load nothing into the frame, but its initial blank document
        // may fire a load event too, so only a non-empty document is an error.
        const removeLater = setTimeout(() => frame.remove(), ZIP_FRAME_LIFETIME)
        frame.addEventListener('load', () => {
            let text = ''
            try {
                text = frame.contentDocument?.body?.textContent?.trim() ?? ''
            } catch {
                // not readable: not one of our error responses
            }
            if (text) {
                clearTimeout(removeLater)
                frame.remove()
                onError(
                    messageFromBody(text, {
                        status: 0,
                        statusText: '',
                    }).slice(0, 300),
                )
            }
        })

        const form = document.createElement('form')
        form.method = 'POST'
        form.enctype = 'application/x-www-form-urlencoded'
        form.action = this.url('download-zip')
        form.target = frameName
        form.style.display = 'none'
        const field = (fieldName: string, value: string) => {
            const input = document.createElement('input')
            input.type = 'hidden'
            input.name = fieldName
            input.value = value
            form.appendChild(input)
        }
        for (const path of paths) {
            field('paths', path)
        }
        if (name) {
            field('name', name)
        }
        document.body.appendChild(form)
        form.submit()
        form.remove()
    }

    /** Fetches a file for previewing, refusing anything larger than `maxBytes` */
    async fetchBytes(
        path: string,
        maxBytes: number,
        signal?: AbortSignal,
    ): Promise<Uint8Array> {
        const response = await fetch(this.downloadUrl(path, true), {
            credentials: 'same-origin',
            signal,
        })
        if (!response.ok) {
            throw await errorFromResponse(response)
        }
        const declared = Number(response.headers.get('Content-Length'))
        if (declared && declared > maxBytes) {
            await response.body?.cancel()
            throw new SftpError(413, 'File is too large to preview')
        }
        if (!response.body) {
            const buffer = new Uint8Array(await response.arrayBuffer())
            if (buffer.length > maxBytes) {
                throw new SftpError(413, 'File is too large to preview')
            }
            return buffer
        }
        const reader = response.body.getReader()
        const chunks: Uint8Array[] = []
        let total = 0
        for (;;) {
            const { done, value } = await reader.read()
            if (done) {
                break
            }
            total += value.length
            if (total > maxBytes) {
                await reader.cancel()
                throw new SftpError(413, 'File is too large to preview')
            }
            chunks.push(value)
        }
        const out = new Uint8Array(total)
        let offset = 0
        for (const chunk of chunks) {
            out.set(chunk, offset)
            offset += chunk.length
        }
        return out
    }

    /**
     * Uploads a file to `path` (full destination path). Uses XHR so that the
     * body is streamed from disk and upload progress is reported.
     */
    upload(
        path: string,
        file: Blob,
        options: UploadOptions = {},
    ): UploadHandle {
        const xhr = new XMLHttpRequest()
        const done = new Promise<void>((resolve, reject) => {
            xhr.open(
                'POST',
                this.url('upload', {
                    path,
                    overwrite: options.overwrite ? '1' : '0',
                }),
            )
            xhr.withCredentials = true
            xhr.setRequestHeader('Content-Type', 'application/octet-stream')
            xhr.upload.onprogress = e => {
                options.onProgress?.(
                    e.loaded,
                    e.lengthComputable ? e.total : file.size,
                )
            }
            xhr.onload = () => {
                if (xhr.status >= 200 && xhr.status < 300) {
                    resolve()
                } else {
                    reject(
                        new SftpError(
                            xhr.status,
                            messageFromBody(xhr.responseText, xhr),
                        ),
                    )
                }
            }
            xhr.onerror = () => reject(new SftpError(0, 'Network error'))
            xhr.onabort = () => reject(new SftpError(0, 'Cancelled'))
            xhr.send(file)
        })
        return { done, cancel: () => xhr.abort() }
    }
}
