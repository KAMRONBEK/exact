// The branch `subscribePush()` takes for each notification authorization
// (`PushModule.step`, which it switches on), and the state
// `pushPermissionState()` reads for it (`PushModule.word`), compiled with
// Push.swift by drive.mjs and run on this Mac: the simulator cannot be put
// into provisional authorization. Only `notDetermined` asks; every
// authorization read as granted registers without asking, so an embedder's
// provisional one never prompts. Then the installation ID the Apple
// subscription carries (`PushModule.installation`), over a Keychain kept in
// memory: unread before the first unlock, created once, then the same.
// Finally, the APNs environment reader (`PushModule.profileEnvironment`) over
// fixture provisioning profiles wrapped in filler bytes.
import ExactPackage
import Foundation
import Security
import UserNotifications

@main struct Word {
    static func main() {
        var failures = 0
        // `.ephemeral` (4), which the macOS SDK does not name.
        let want: [(UNAuthorizationStatus, String, PushModule.Step, String)] = [
            (.notDetermined, "notDetermined", .ask, "prompt"), (.denied, "denied", .refuse, "denied"),
            (.authorized, "authorized", .register, "granted"), (.provisional, "provisional", .register, "granted"),
            (UNAuthorizationStatus(rawValue: 4)!, "ephemeral", .register, "granted"),
        ]
        for (status, name, step, word) in want {
            let (gotStep, gotWord) = (PushModule.step(status), PushModule.word(status))
            let ok = gotStep == step && gotWord == word
            if !ok { failures += 1 }
            print("\(ok ? "PASS" : "FAIL") \(name): subscribePush() takes \(step.rawValue), pushPermissionState() reads \(word)\(ok ? "" : ": got \(gotStep.rawValue), \(gotWord)")")
        }
        // The installation ID (`PushModule.installation`) over a Keychain kept in memory.
        var kept: [String: Data] = [:]
        var readable = errSecSuccess
        var adds = 0
        func key(_ query: CFDictionary) -> String {
            let q = query as NSDictionary
            return "\(q[kSecAttrService] ?? "")/\(q[kSecAttrAccount] ?? "")"
        }
        func dataProtection(_ query: CFDictionary) -> Bool { (query as NSDictionary)[kSecUseDataProtectionKeychain] as? Bool == true }
        let copy: (CFDictionary, UnsafeMutablePointer<CFTypeRef?>?) -> OSStatus = { query, found in
            guard dataProtection(query) else { return errSecMissingEntitlement }
            guard readable == errSecSuccess else { return readable }
            guard let data = kept[key(query)] else { return errSecItemNotFound }
            found?.pointee = data as CFData
            return errSecSuccess
        }
        let add: (CFDictionary) -> OSStatus = { item in
            adds += 1
            let q = item as NSDictionary
            guard dataProtection(item), (q[kSecAttrAccessible] as? String) == (kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String) else { return errSecParam }
            guard kept[key(item)] == nil else { return errSecDuplicateItem }
            kept[key(item)] = q[kSecValueData] as? Data
            return errSecSuccess
        }
        func expect(_ ok: Bool, _ name: String, _ detail: @autoclosure () -> String) {
            if !ok { failures += 1 }
            print("\(ok ? "PASS" : "FAIL") \(name)\(ok ? "" : ": \(detail())")")
        }
        readable = errSecInteractionNotAllowed
        let locked = PushModule.installation(copy: copy, add: add)
        expect(locked == nil && adds == 0, "before the first unlock the installation ID is unread and nothing is written", "\(String(describing: locked)), \(adds) adds")
        readable = errSecSuccess
        let first = PushModule.installation(copy: copy, add: add)
        let uuid = first.flatMap(UUID.init(uuidString:)) != nil && first == first?.lowercased()
        expect(uuid && adds == 1, "the first read keeps a new lowercase UUID on this device only", "\(String(describing: first)), \(adds) adds")
        let again = PushModule.installation(copy: copy, add: add)
        expect(again == first && adds == 1, "a later read, a relaunch's or a rotation's, answers the same ID", "\(String(describing: again)) after \(String(describing: first))")
        // Another process kept one between this read and this add: that one is answered.
        kept = [:]
        var raced = false
        let racing: (CFDictionary, UnsafeMutablePointer<CFTypeRef?>?) -> OSStatus = { query, found in
            if !raced { raced = true; kept[key(query)] = Data("0d9c8b7a-6f5e-4d3c-8b2a-1f0e9d8c7b6a".utf8); return errSecItemNotFound }
            return copy(query, found)
        }
        let other = PushModule.installation(copy: racing, add: add)
        expect(other == "0d9c8b7a-6f5e-4d3c-8b2a-1f0e9d8c7b6a", "an ID another process kept first is the one answered", String(describing: other))

        // The APNs environment reader (`PushModule.profileEnvironment`) over fixture profiles.
        // Run in a scope that ends before `exit` so deferred fixture cleanup executes.
        do {
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("exact-push-profiles-\(UUID().uuidString)", isDirectory: true)
            try! FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: dir) }

            let head = Data([0x30, 0x82, 0x01, 0x00, 0x06, 0x09, 0x2a, 0x86, 0x00, 0xff])
            let tail = Data([0xa0, 0x82, 0x00, 0x42, 0x00, 0xde, 0xad, 0xbe, 0xef])
            func plist(_ body: String) -> Data {
                head + Data("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\(body)</dict></plist>".utf8) + tail
            }
            func write(_ name: String, _ bytes: Data) -> URL {
                let url = dir.appendingPathComponent(name)
                try! bytes.write(to: url)
                return url
            }
            func checkProfile(_ name: String, _ url: URL, want: String?) {
                let got = PushModule.profileEnvironment(at: url)
                expect(got == want, "profile \(name)", "want \(String(describing: want)), got \(String(describing: got))")
            }

            checkProfile("development", write("dev.mobileprovision", plist(
                "<key>ProvisionedDevices</key><array><string>00008130-DEV</string></array><key>Entitlements</key><dict><key>aps-environment</key><string>development</string><key>get-task-allow</key><true/></dict>"
            )), want: "development")
            checkProfile("ad hoc with production, ProvisionedDevices and get-task-allow false", write("adhoc.mobileprovision", plist(
                "<key>ProvisionedDevices</key><array><string>00008130-ADHOC</string></array><key>Entitlements</key><dict><key>aps-environment</key><string>production</string><key>get-task-allow</key><false/></dict>"
            )), want: "production")
            checkProfile("enterprise with production and ProvisionsAllDevices", write("enterprise.mobileprovision", plist(
                "<key>ProvisionsAllDevices</key><true/><key>Entitlements</key><dict><key>aps-environment</key><string>production</string><key>get-task-allow</key><false/></dict>"
            )), want: "production")
            checkProfile("development-looking profile whose aps-environment is production", write("dev-looking-prod.mobileprovision", plist(
                "<key>ProvisionedDevices</key><array><string>00008130-DEV</string></array><key>Entitlements</key><dict><key>aps-environment</key><string>production</string><key>get-task-allow</key><true/></dict>"
            )), want: "production")
            checkProfile("no aps-environment key", write("nokey.mobileprovision", plist(
                "<key>ProvisionedDevices</key><array><string>00008130-DEV</string></array><key>Entitlements</key><dict><key>get-task-allow</key><true/></dict>"
            )), want: nil)
            checkProfile("unknown aps-environment word", write("unknown.mobileprovision", plist(
                "<key>Entitlements</key><dict><key>aps-environment</key><string>sandbox</string></dict>"
            )), want: nil)
            checkProfile("top-level aps-environment outside Entitlements", write("toplevel.mobileprovision", plist(
                "<key>aps-environment</key><string>development</string><key>Entitlements</key><dict/>"
            )), want: nil)
            checkProfile("truncated file without closing plist tag", write("truncated.mobileprovision",
                head + Data("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>Entitlements</key><dict><key>aps-environment</key><string>development".utf8)
            ), want: nil)
            checkProfile("malformed XML between markers", write("malformed.mobileprovision",
                head + Data("<?xml version=\"1.0\"?><plist><dict><unclosed></plist>".utf8) + tail
            ), want: nil)
            checkProfile("closing plist tag before xml header only", write("reversed.mobileprovision",
                head + Data("</plist>".utf8) + Data("<?xml version=\"1.0\"?><plist><dict/>".utf8)
            ), want: nil)
            checkProfile("closing plist tag before xml header with valid plist after", write("reversed-then-valid.mobileprovision",
                head + Data("</plist>".utf8) + plist("<key>Entitlements</key><dict><key>aps-environment</key><string>development</string></dict>")
            ), want: "development")
            let validDev = plist("<key>Entitlements</key><dict><key>aps-environment</key><string>development</string></dict>")
            let exactLimit = validDev + Data(repeating: 0x00, count: 1024 * 1024 - validDev.count)
            checkProfile("exactly 1 MiB", write("exact-1mib.mobileprovision", exactLimit), want: "development")
            checkProfile("over 1 MiB is refused", write("over-1mib.mobileprovision", exactLimit + Data([0x00])), want: nil)
            checkProfile("empty file", write("empty.mobileprovision", Data()), want: nil)
            let dirAsFile = dir.appendingPathComponent("dir.mobileprovision", isDirectory: true)
            try! FileManager.default.createDirectory(at: dirAsFile, withIntermediateDirectories: true)
            checkProfile("directory at profile path is nil, not production", dirAsFile, want: nil)
            let brokenLink = dir.appendingPathComponent("broken-link.mobileprovision")
            try! FileManager.default.createSymbolicLink(atPath: brokenLink.path, withDestinationPath: dir.appendingPathComponent("does-not-exist").path)
            checkProfile("broken symlink at profile path is nil, not production", brokenLink, want: nil)
            let validLink = dir.appendingPathComponent("valid-link.mobileprovision")
            try! FileManager.default.createSymbolicLink(atPath: validLink.path, withDestinationPath: dir.appendingPathComponent("dev.mobileprovision").path)
            checkProfile("symlink to valid development profile", validLink, want: "development")
            if geteuid() != 0 {
                let unreadable = write("unreadable.mobileprovision", validDev)
                try! FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: unreadable.path)
                defer { try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: unreadable.path) }
                checkProfile("unreadable file is nil, not production", unreadable, want: nil)
            }
            checkProfile("no file (App Store or TestFlight)", dir.appendingPathComponent("missing.mobileprovision"), want: "production")
            expect(PushModule.environment() == nil, "unsigned macOS process has no signed aps-environment entitlement", String(describing: PushModule.environment()))
            expect(PushModule.validEnvironment("development") == "development" && PushModule.validEnvironment("production") == "production" && PushModule.validEnvironment("other") == nil && PushModule.validEnvironment(true) == nil, "validEnvironment admits only development and production", "unexpected")
        }
        exit(failures == 0 ? 0 : 1)
    }
}
