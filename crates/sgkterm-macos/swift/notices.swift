// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Notifications under the name of the application, and its icon in the Dock.

import AppKit
import Foundation
import UserNotifications

/// What became of a notification: it was clicked, or the system would not take it.
private let clicked: Int32 = 0
private let impossible: Int32 = 1

public typealias Told = @convention(c) (UInt64, Int32) -> Void

private final class Notices: NSObject, UNUserNotificationCenterDelegate, @unchecked Sendable {
    let told: Told

    init(_ told: Told) {
        self.told = told
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler done: @escaping () -> Void
    ) {
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier,
            let tag = response.notification.request.content.userInfo["tag"] as? NSNumber
        {
            told(tag.uint64Value, clicked)
        }
        done()
    }
}

private nonisolated(unsafe) var notices: Notices?

/// Hears of the notifications from now on. A program outside a bundle has no
/// name to show them under: false.
@_cdecl("sgkterm_notices_start")
public func noticesStart(_ told: Told) -> Bool {
    guard Bundle.main.bundleIdentifier != nil else { return false }
    let delegate = Notices(told)
    notices = delegate
    UNUserNotificationCenter.current().delegate = delegate
    return true
}

/// Shows a notification, asking the first time for the right to.
@_cdecl("sgkterm_notice")
public func notice(_ title: UnsafePointer<CChar>, _ body: UnsafePointer<CChar>, _ tag: UInt64) {
    guard let delegate = notices else { return }
    let content = UNMutableNotificationContent()
    content.title = String(cString: title)
    content.body = String(cString: body)
    content.userInfo = ["tag": NSNumber(value: tag)]
    // One a terminal: a newer one takes the place of the older.
    let request = UNNotificationRequest(
        identifier: "sgkterm-\(tag)", content: content, trigger: nil)
    let told = delegate.told
    let center = UNUserNotificationCenter.current()
    center.requestAuthorization(options: [.alert]) { granted, error in
        if error != nil || !granted {
            told(tag, impossible)
        } else {
            UNUserNotificationCenter.current().add(request) { error in
                if error != nil { told(tag, impossible) }
            }
        }
    }
}

/// Asks for the right to notify, and says when it is not given.
@_cdecl("sgkterm_notices_ask")
public func noticesAsk() {
    guard let delegate = notices else { return }
    let told = delegate.told
    UNUserNotificationCenter.current().requestAuthorization(options: [.alert]) { granted, error in
        if error != nil || !granted { told(0, impossible) }
    }
}

/// Makes the icon in the Dock bounce until the application is come back to.
@_cdecl("sgkterm_attention")
public func attention() {
    DispatchQueue.main.async {
        MainActor.assumeIsolated {
            _ = NSApp?.requestUserAttention(.criticalRequest)
        }
    }
}
