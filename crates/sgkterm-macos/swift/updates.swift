// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The update engine, Sparkle. It is carried by the applications that update
// themselves and loaded from them when they start, so that nothing of it is
// needed to build or test SGKterm: its classes are known at run time only.
// Everything here is called from the main thread.

import Foundation

/// What Sparkle asks its delegate, and tells it. Its window is closed through
/// the driver of that window.
private final class Engine: NSObject {
    var controller: NSObject?
    /// Whether restarting now would cut something short.
    var held = false
    /// Told that a downloaded version waits for the application to be quit.
    var waits: (@convention(c) () -> Void)?

    var updater: NSObject? { controller?.value(forKey: "updater") as? NSObject }

    /// Sparkle is about to quit the application to replace it: not over running
    /// work. The version is installed once the user quits; what would install it
    /// before is never called.
    @objc(updater:shouldPostponeRelaunchForUpdate:untilInvokingBlock:)
    func postpone(_ updater: AnyObject, item: AnyObject,
                  install: @escaping @convention(block) () -> Void) -> Bool {
        guard held else { return false }
        waits?()
        // Sparkle would leave its window there, with a button that no longer
        // does anything: once it has its answer, the window goes.
        DispatchQueue.main.async { [weak self] in
            let driver = self?.controller?.value(forKey: "userDriver") as? NSObject
            driver?.perform(NSSelectorFromString("dismissUpdateInstallation"))
        }
        return true
    }
}

private let engine = Engine()

/// Starts Sparkle, if the application carries it and names a feed. `waits` is
/// called each time a version is put off.
@_cdecl("sgkterm_updates_start")
public func startUpdates(_ waits: @convention(c) () -> Void) -> Bool {
    if engine.controller != nil { return true }
    guard let feed = Bundle.main.object(forInfoDictionaryKey: "SUFeedURL") as? String,
          !feed.isEmpty,
          let frameworks = Bundle.main.privateFrameworksURL,
          let sparkle = Bundle(url: frameworks.appendingPathComponent("Sparkle.framework")),
          sparkle.load(),
          let type = NSClassFromString("SPUStandardUpdaterController")
    else { return false }
    let selector = NSSelectorFromString("initWithStartingUpdater:updaterDelegate:userDriverDelegate:")
    typealias Initialise =
        @convention(c) (AnyObject, Selector, Bool, AnyObject?, AnyObject?) -> Unmanaged<AnyObject>?
    guard let method = class_getInstanceMethod(type, selector),
          let allocated = (type as AnyObject).perform(NSSelectorFromString("alloc"))
    else { return false }
    let initialise = unsafeBitCast(method_getImplementation(method), to: Initialise.self)
    engine.waits = waits
    // Initialising takes the reference allocating gave, and gives one back.
    let object = allocated.takeUnretainedValue()
    engine.controller = initialise(object, selector, true, engine, nil)?.takeRetainedValue()
        as? NSObject
    guard let updater = engine.updater else { return false }
    // Searched at each start, besides once a day.
    if updater.value(forKey: "automaticallyChecksForUpdates") as? Bool == true {
        updater.perform(NSSelectorFromString("checkForUpdatesInBackground"))
    }
    return true
}

/// Looks for a new version now, and shows what comes of it.
@_cdecl("sgkterm_updates_check")
public func checkForUpdates() {
    engine.controller?.perform(NSSelectorFromString("checkForUpdates:"), with: nil)
}

@_cdecl("sgkterm_updates_automatic")
public func searchesAutomatically() -> Bool {
    engine.updater?.value(forKey: "automaticallyChecksForUpdates") as? Bool ?? false
}

/// Kept by Sparkle with the preferences of the application.
@_cdecl("sgkterm_updates_set_automatic")
public func setSearchesAutomatically(_ on: Bool) {
    engine.updater?.setValue(on, forKey: "automaticallyChecksForUpdates")
}

@_cdecl("sgkterm_updates_hold")
public func holdRestart(_ held: Bool) {
    engine.held = held
}
