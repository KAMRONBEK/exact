// @ref LLP 1126.001 WP12 — store changes cross sessions as a re-ask.
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif
import ExactCore

final class SharedStoreRefresh {
    var replicate: (() -> Void)?
    /// The widgets family's store observer, kept for the app's lifetime.
    var observer: AnyObject?
    #if os(iOS)
    /// Protected-data unlock observer so unreadable Keychain secrets refresh on first unlock (#2383).
    var protectedDataObserver: NSObjectProtocol?
    #endif
    /// Protected data became available while a boot was in flight or while a refresh could not complete.
    var pendingUnlockRefresh = false
    var observing = false
    private var drawn = false
    private var reloads: [() -> Void] = []
    func firstPixel() { drawn = true; let work = reloads; reloads = []; work.forEach { $0() } }
    func reloadAfterPixel(_ work: @escaping () -> Void) { if drawn { work() } else { reloads.append(work) } }
    /// A launch writes several values within a fraction of a second. Reloading the widgets once the
    /// store has been quiet for `quiet` seconds starts their refresh after the burst, not inside it,
    /// where a later write would refuse its answer.
    var quiet: TimeInterval = 0.5
    private var settling: DispatchWorkItem?
    func reloadWhenQuiet(_ work: @escaping () -> Void) {
        reloadAfterPixel { [self] in
            settling?.cancel()
            let item = DispatchWorkItem(block: work)
            settling = item
            DispatchQueue.main.asyncAfter(deadline: .now() + quiet, execute: item)
        }
    }
}

extension ExactApp {
    /// Installed by a composition that selects companion replication.
    public var replicateStore: (() -> Void)? {
        get { sharedStore.replicate }
        set { sharedStore.replicate = newValue }
    }

    /// The store's observer is asked of the widgets family as the first session is made: an
    /// embedder installs its capabilities before it makes sessions, not before it first reads
    /// `ExactApp.shared`.
    func observeSharedStoreOnce() {
        if !sharedStore.observing { observeSharedStore() }
    }

    func observeSharedStore(root: URL? = nil, appID: String? = nil, kinds: [String]? = nil, reload: (([String]?) -> Void)? = nil) {
        #if canImport(UIKit)
        let foreground = [UIApplication.willEnterForegroundNotification, UIApplication.didBecomeActiveNotification]
        #else
        let foreground = [NSApplication.didBecomeActiveNotification]
        #endif
        sharedStore.observing = true
        #if os(iOS)
        if sharedStore.protectedDataObserver == nil {
            sharedStore.protectedDataObserver = NotificationCenter.default.addObserver(
                forName: UIApplication.protectedDataDidBecomeAvailableNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                self?.protectedDataBecameAvailable()
            }
        }
        #endif
        let writtenKinds = kinds ?? Bundle.main.infoDictionary?["ExactWidgetKinds"] as? [String]
        sharedStore.observer = WidgetLink.publication?.observeStore(root: root, appID: appID, kinds: kinds, foreground: foreground, needsRefresh: { [weak self] in
            guard let self else { return false }
            return self.sharedStore.pendingUnlockRefresh || self.sessions.contains { $0.booted && $0.state != .destroyed && $0.storeRefresh.pending }
        }) { [weak self] retryOnly, finished in
            guard let self else { finished(true); return }
            let hadPendingUnlock = self.sharedStore.pendingUnlockRefresh
            if hadPendingUnlock { self.sharedStore.pendingUnlockRefresh = false }
            let after = { (success: Bool) in
                if hadPendingUnlock && !success { self.sharedStore.pendingUnlockRefresh = true }
                if success {
                    self.sharedStore.reloadWhenQuiet {
                        MainActor.assumeIsolated {
                            if let reload { reload(writtenKinds) } else { WidgetLink.publication?.reloadAfterStoreChange(kinds: writtenKinds) }
                        }
                    }
                }
                finished(success)
            }
            self.refreshStore(retryOnly: retryOnly && !hadPendingUnlock, completion: after)
        }
    }

    private var hasBootingSessions: Bool {
        sessions.contains { $0.bootInFlight && $0.state != .destroyed }
    }

    /// Protected data became available: refresh booted sessions now, or keep
    /// the refresh armed until in-flight boots and store activation complete.
    package func protectedDataBecameAvailable() {
        sharedStore.pendingUnlockRefresh = true
        replayUnlockRefreshIfNeeded()
    }

    private func replayUnlockRefreshIfNeeded() {
        guard sharedStore.pendingUnlockRefresh else { return }
        sharedStore.pendingUnlockRefresh = false
        refreshStore(retryOnly: false) { [weak self] success in
            guard let self else { return }
            if !success { self.sharedStore.pendingUnlockRefresh = true }
        }
    }

    /// Re-check the shared store observer (and any deferred unlock refresh) once
    /// an in-flight boot finishes or store activation clears a pending refresh,
    /// so a widget write or unlock arriving during boot is never lost.
    func sessionBootSettled() {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let replayedUnlock = self.sharedStore.pendingUnlockRefresh
            self.replayUnlockRefreshIfNeeded()
            if replayedUnlock && self.sharedStore.pendingUnlockRefresh { return }
            if let observer = self.sharedStore.observer {
                WidgetLink.publication?.checkStore(observer)
            }
        }
    }

    /// Every live window finishes its refresh before timelines reload. When any
    /// session has an asynchronous boot in flight, booted sessions still refresh
    /// now while `completion(false)` holds the observer's counter until every
    /// in-flight boot settles (`sessionBootSettled`).
    package func refreshStore(retryOnly: Bool = false, completion: @escaping (Bool) -> Void) {
        let active = sessions.filter { $0.booted && $0.state != .destroyed }
        let awaitingBoot = hasBootingSessions
        var remaining = active.count
        var success = !awaitingBoot
        guard remaining > 0 else { completion(success); return }
        for session in active {
            session.refreshSharedStore(retryOnly: retryOnly) { refreshed in
                success = success && refreshed
                remaining -= 1
                if remaining == 0 { completion(success) }
            }
        }
    }
}

/// Only store/activation replies update these flags; unrelated receipts cannot
/// discharge data_ready. The callback also covers a retry at a later foreground.
final class SessionStoreRefresh {
    var pending = false
    var activated: (() -> Void)?
    func record(_ batch: Batch) {
        pending = batch.storeReadPending || batch.storeActivationPending
        if !batch.storeActivationPending && batch.error == nil {
            let finish = activated; activated = nil; finish?()
        }
    }
}

extension Batch {
    var hasStoreEffects: Bool { stored || !announced.isEmpty || windowState != nil }
}

extension ExactSession {
    /// A store write of this session's has landed: the app's other sessions
    /// refresh their persisted slots and the resources that read the store,
    /// as for a widget's write, so a setting changed in one window applies
    /// in all; and they hear the topics its SQLite and file writes announced
    /// (LLP 1030.004 D2).
    func relayStore(_ batch: Batch) {
        // The boot's archive comes whenever the plan keeps window state, empty
        // while every value rests unstored: the window is restorable from then on.
        if let archive = batch.windowState, archive != windowState || !keepsWindowState {
            keepsWindowState = true
            windowState = archive
            windowStateDidChange?()
        }
        guard batch.stored || !batch.announced.isEmpty else { return }
        if batch.stored { app.replicateStore?() }
        for peer in app.sessions where peer !== self && peer.booted && peer.state != .destroyed {
            if batch.stored { peer.refreshSharedStore { _ in } }
            for topic in batch.announced { peer.runtime.peerChanged(topic) }
        }
    }

    /// After a boot or replacement whose plan declares no `persist window`
    /// state (its batch has no `windowState`), the window keeps none and is
    /// not restorable.
    func finishWindowState(_ batch: Batch) {
        guard batch.windowState == nil, keepsWindowState || !windowState.isEmpty else { return }
        keepsWindowState = false
        windowState = [:]
        windowStateDidChange?()
    }

    /// Seed this window before its first frame when the platform restores it.
    public func restoreWindowState(_ archive: [String: String]) {
        guard !booted, state != .destroyed else { return }
        runtime.restoreWindowState(archive)
    }

    func retryStoreActivation(attempts: Int = 3) {
        guard storeRefresh.pending, attempts > 0 else { return }
        DispatchQueue.main.async { [weak self] in
            self?.refreshSharedStore(retryOnly: true) { [weak self] _ in self?.retryStoreActivation(attempts: attempts - 1) }
        }
    }

    func recordStoreRefresh(_ batch: Batch) {
        let wasPending = storeRefresh.pending
        storeRefresh.record(batch)
        if wasPending && !storeRefresh.pending { app.sessionBootSettled() }
    }

    func refreshSharedStore(retryOnly: Bool = false, attempts: Int = 3, completion: @escaping (Bool) -> Void) {
        guard state != .destroyed else { completion(true); return }
        let retry = { [weak self] in
            guard let self, state != .destroyed else { completion(true); return }
            guard attempts > 1 else { completion(false); return }
            DispatchQueue.main.async { [weak self] in
                guard let self else { completion(true); return }
                refreshSharedStore(retryOnly: retryOnly, attempts: attempts - 1, completion: completion)
            }
        }
        whenIdle({ [weak self] in
            guard let self, state != .destroyed else { completion(true); return }
            let batch = runtime.storeChanged(retryOnly: retryOnly)
            if batch.busy { retry(); return }
            // seq belongs to optional work measurement. A timer-only commit
            // still carries scheduling state and must reach apply.
            if !batch.unchanged { apply(batch) }
            let ok = batch.error == nil && !batch.storeActivationPending
            let wasPending = storeRefresh.pending
            storeRefresh.record(batch)
            completion(ok)
            if wasPending && !storeRefresh.pending { app.sessionBootSettled() }
        }, cancelled: retry)
    }
}

/// What a node reports its first draw with (`ExactSession.drawReceipt`):
/// the generation and update it was made in, shared by the nodes made in
/// them, as a closure each was a heap block per node.
final class DrawReceipt {
    private weak var session: ExactSession?
    let generation: Int, token: UInt64
    init(_ session: ExactSession, generation: Int, token: UInt64) {
        self.session = session; self.generation = generation; self.token = token
    }
    func drawn() { session?.firstDrawn(generation: generation, token: token) }
}
