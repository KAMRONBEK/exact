package android.util;

import java.util.LinkedHashMap;

public class LruCache<K, V> {
    private final LinkedHashMap<K, V> entries = new LinkedHashMap<>(16, 0.75f, true);
    private int maxSize;
    private int size;

    public LruCache(int maxSize) { this.maxSize = maxSize; }
    public synchronized int maxSize() { return maxSize; }
    public synchronized void resize(int limit) {
        maxSize = limit;
        trimToSize(limit);
    }

    protected int sizeOf(K key, V value) { return 1; }
    protected void entryRemoved(boolean evicted, K key, V oldValue, V newValue) {}

    public synchronized int size() { return size; }
    public synchronized V get(K key) { return entries.get(key); }
    public synchronized V remove(K key) {
        V prior = entries.remove(key);
        if (prior != null) {
            size -= sizeOf(key, prior);
            entryRemoved(false, key, prior, null);
        }
        return prior;
    }
    public synchronized V put(K key, V value) {
        size += sizeOf(key, value);
        V prior = entries.put(key, value);
        if (prior != null) {
            size -= sizeOf(key, prior);
            entryRemoved(false, key, prior, value);
        }
        trimToSize(maxSize);
        return prior;
    }
    public synchronized void trimToSize(int limit) {
        while (true) {
            if (size < 0 || entries.isEmpty() && size != 0) {
                throw new IllegalStateException("inconsistent sizeOf: " + size);
            }
            if (size <= limit || entries.isEmpty()) return;
            K key = entries.keySet().iterator().next();
            V prior = entries.remove(key);
            size -= sizeOf(key, prior);
            entryRemoved(true, key, prior, null);
        }
    }
    public void evictAll() { trimToSize(-1); }
}
