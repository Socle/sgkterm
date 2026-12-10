// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// What SGKterm asks macOS, behind functions that C, and so Rust, can call.

import AppKit
import Carbon.HIToolbox
import CryptoKit
import Foundation
import LocalAuthentication

// Must match `Status` in src/macos.rs.
private let done: Int32 = 0
private let cancelled: Int32 = 1
private let needsUser: Int32 = 2
private let failed: Int32 = 3

// Every key sealed is bound to this text, so it may not change.
private let purpose = Data("com.sgkterm.desktop.vault".utf8)
private let version: UInt8 = 1

private struct Unreadable: LocalizedError {
    var errorDescription: String? { "the sealed key is damaged" }
}

private struct NoRoom: LocalizedError {
    var errorDescription: String? { "the answer is too long" }
}

/// Copies an answer into the buffer of the caller.
private func give(_ data: Data, _ out: UnsafeMutablePointer<UInt8>, _ capacity: Int,
                  _ written: UnsafeMutablePointer<Int>) -> Bool {
    guard data.count <= capacity else { return false }
    data.copyBytes(to: out, count: data.count)
    written.pointee = data.count
    return true
}

/// Says why something failed, in the buffer that would have held the answer.
private func explain(_ error: Error, _ out: UnsafeMutablePointer<UInt8>, _ capacity: Int,
                     _ written: UnsafeMutablePointer<Int>) -> Int32 {
    let detail = error as NSError
    if detail.domain == LAError.errorDomain {
        switch LAError.Code(rawValue: detail.code) {
        case .userCancel, .appCancel, .systemCancel, .userFallback: return cancelled
        case .notInteractive: return needsUser
        default: break
        }
    }
    let reason = "\(detail.localizedDescription) (\(detail.domain) \(detail.code))"
    _ = give(Data(reason.utf8.prefix(capacity)), out, capacity, written)
    return failed
}

private func wrapping(_ shared: SharedSecret) -> SymmetricKey {
    shared.hkdfDerivedSymmetricKey(
        using: SHA256.self, salt: Data(), sharedInfo: purpose, outputByteCount: 32)
}

/// Each part of a sealed key is preceded by its length on two bytes.
private func join(_ parts: [Data]) -> Data {
    var whole = Data([version])
    for part in parts {
        whole.append(UInt8(part.count >> 8))
        whole.append(UInt8(part.count & 0xff))
        whole.append(part)
    }
    return whole
}

private func split(_ whole: Data, into count: Int) throws -> [Data] {
    var rest = whole[...]
    guard rest.popFirst() == version else { throw Unreadable() }
    var parts: [Data] = []
    for _ in 0..<count {
        guard let high = rest.popFirst(), let low = rest.popFirst() else { throw Unreadable() }
        let length = Int(high) << 8 | Int(low)
        guard rest.count >= length else { throw Unreadable() }
        parts.append(Data(rest.prefix(length)))
        rest = rest.dropFirst(length)
    }
    guard rest.isEmpty else { throw Unreadable() }
    return parts
}

@_cdecl("sgkterm_touch_id_available")
public func touchIdAvailable() -> Bool {
    var error: NSError?
    return SecureEnclave.isAvailable
        && LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error)
}

/// Seals a secret for a new Secure Enclave key, which only opens with a finger.
/// Sealing asks for nothing. The key comes back inside the answer, encrypted for
/// this enclave: nothing goes to the keychain.
@_cdecl("sgkterm_seal")
public func seal(_ secret: UnsafePointer<UInt8>, _ length: Int,
                 _ out: UnsafeMutablePointer<UInt8>, _ capacity: Int,
                 _ written: UnsafeMutablePointer<Int>) -> Int32 {
    written.pointee = 0
    do {
        var refusal: Unmanaged<CFError>?
        guard let control = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            [.privateKeyUsage, .biometryCurrentSet], &refusal)
        else { throw refusal!.takeRetainedValue() as Error }
        let key = try SecureEnclave.P256.KeyAgreement.PrivateKey(accessControl: control)
        let once = P256.KeyAgreement.PrivateKey()
        let shared = try once.sharedSecretFromKeyAgreement(with: key.publicKey)
        let box = try AES.GCM.seal(
            UnsafeBufferPointer(start: secret, count: length), using: wrapping(shared))
        let whole = join([key.dataRepresentation, once.publicKey.rawRepresentation, box.combined!])
        guard give(whole, out, capacity, written) else { throw NoRoom() }
        return done
    } catch {
        return explain(error, out, capacity, written)
    }
}

/// Opens a sealed secret. With `interactive`, macOS shows its Touch ID request
/// and this call waits for the answer; without, it fails instead of asking.
@_cdecl("sgkterm_open")
public func open(_ sealed: UnsafePointer<UInt8>, _ length: Int,
                 _ reason: UnsafePointer<CChar>, _ interactive: Bool,
                 _ out: UnsafeMutablePointer<UInt8>, _ capacity: Int,
                 _ written: UnsafeMutablePointer<Int>) -> Int32 {
    written.pointee = 0
    do {
        let parts = try split(Data(bytes: sealed, count: length), into: 3)
        let context = LAContext()
        context.interactionNotAllowed = !interactive
        context.localizedReason = String(cString: reason)
        // No password of the session instead of the finger.
        context.localizedFallbackTitle = ""
        let key = try SecureEnclave.P256.KeyAgreement.PrivateKey(
            dataRepresentation: parts[0], authenticationContext: context)
        let peer = try P256.KeyAgreement.PublicKey(rawRepresentation: parts[1])
        let shared = try key.sharedSecretFromKeyAgreement(with: peer)
        var secret = try AES.GCM.open(
            AES.GCM.SealedBox(combined: parts[2]), using: wrapping(shared))
        defer { secret.resetBytes(in: 0..<secret.count) }
        guard give(secret, out, capacity, written) else { throw NoRoom() }
        return done
    } catch {
        return explain(error, out, capacity, written)
    }
}

/// Calls `callback` each time the computer is about to sleep.
@_cdecl("sgkterm_on_sleep")
public func onSleep(_ callback: @convention(c) () -> Void) {
    // Kept for as long as the application runs.
    _ = NSWorkspace.shared.notificationCenter.addObserver(
        forName: NSWorkspace.willSleepNotification, object: nil, queue: nil
    ) { _ in callback() }
}

/// Posts, inside this process only, what macOS posts before sleeping. For tests.
@_cdecl("sgkterm_pretend_sleep")
public func pretendSleep() {
    NSWorkspace.shared.notificationCenter.post(
        name: NSWorkspace.willSleepNotification, object: nil)
}

/// Makes a key held down repeat, instead of offering the accents of the letter,
/// which a terminal and a text field cannot use. Registered, so that nothing is
/// written to the preferences of the user, and before the interface starts.
@_cdecl("sgkterm_keys_repeat")
public func keysRepeat() {
    UserDefaults.standard.register(defaults: ["ApplePressAndHoldEnabled": false])
}

/// Keeps other programs from reading the keyboard. Calls must be balanced.
@_cdecl("sgkterm_secure_input")
public func secureInput(_ on: Bool) -> Bool {
    (on ? EnableSecureEventInput() : DisableSecureEventInput()) == noErr
}

@_cdecl("sgkterm_secure_input_enabled")
public func secureInputEnabled() -> Bool {
    IsSecureEventInputEnabled()
}
