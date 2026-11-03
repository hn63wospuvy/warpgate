/**
 * Memoizes an async per-key loader, so list rows that mount and unmount while
 * scrolling (virtual lists) don't refetch their details. Failures resolve to
 * `fallback` and are not cached.
 */
export function memoAsync<K, V>(
    load: (key: K) => Promise<V>,
    fallback: V,
): (key: K) => Promise<V> {
    const cache = new Map<K, Promise<V>>()
    return key => {
        let promise = cache.get(key)
        if (!promise) {
            promise = load(key).catch(() => {
                cache.delete(key)
                return fallback
            })
            cache.set(key, promise)
        }
        return promise
    }
}
